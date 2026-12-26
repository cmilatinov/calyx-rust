use crate as calyx_engine;
use crate::utils::TypeUuid;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// Floating-point time representation used across the engine.
pub type TimeType = f32;

/// Double-precision representation for absolute time and tick indices, which
/// must stay accurate over long sessions.
pub type AbsoluteTime = f64;

/// Distance from a whole tick within which a tick count counts as reaching
/// it, so the last-bit rounding of a step or conversion never leaves a tick
/// behind. Tick counts this close to a boundary are indistinguishable in f64.
const TICK_SNAP: AbsoluteTime = 1e-9;

/// Rounds `ticks` down to a whole tick, snapping to the nearest tick when it
/// is within rounding error of it.
fn whole_ticks(ticks: AbsoluteTime) -> AbsoluteTime {
    let nearest = ticks.round();
    let tolerance = TICK_SNAP.max(ticks.abs() * 8.0 * AbsoluteTime::EPSILON);
    if (ticks - nearest).abs() <= tolerance {
        nearest
    } else {
        ticks.floor()
    }
}

/// Elapsed time counted in whole ticks plus a fraction of a tick, so a step
/// of one tick period adds exactly one tick however its seconds round.
#[derive(Clone, Copy, Default)]
struct TickClock {
    ticks: u64,
    fraction: AbsoluteTime,
}

impl TickClock {
    fn from_ticks(ticks: AbsoluteTime) -> Self {
        let ticks = ticks.max(0.0);
        let whole = whole_ticks(ticks);
        Self {
            ticks: whole as u64,
            fraction: (ticks - whole).max(0.0),
        }
    }

    fn advance(&mut self, ticks: AbsoluteTime) {
        let total = self.fraction + ticks.max(0.0);
        let whole = whole_ticks(total);
        self.ticks = self.ticks.saturating_add(whole as u64);
        self.fraction = (total - whole).max(0.0);
    }

    fn total(&self) -> AbsoluteTime {
        self.ticks as AbsoluteTime + self.fraction
    }

    /// Saturates at `u32::MAX`, like the float cast it replaces, so tick
    /// indices never wrap back to zero.
    fn index(&self) -> u32 {
        u32::try_from(self.ticks).unwrap_or(u32::MAX)
    }
}

/// How many frames [`EvenSteps`] takes the mean of.
const EVEN_FRAMES: usize = 30;

/// A frame this many times as long as the longest recent one is a hitch.
const HITCH: AbsoluteTime = 1.5;

/// The least that counts as the longest recent frame, in seconds. The first
/// frames have no others to be measured against.
const SHORTEST_FRAME: AbsoluteTime = 0.001;

/// Turns the times between frames into even steps.
///
/// With vertical sync a program can prepare several frames right after each
/// other and then wait, while the display shows them at even times. The gaps
/// between the frames then swing around the display's interval, so each step
/// is the mean of the recent ones.
///
/// No time is lost: what a step leaves out stays in `owed` for the next ones.
/// The steps are never ahead of the real time, and behind it by at most the
/// difference between the longest recent gap and the mean. That is as far as
/// the gaps around an even interval can stray from it.
#[derive(Default)]
struct EvenSteps {
    /// The last [`EVEN_FRAMES`] gaps in seconds, with hitches cut short.
    gaps: VecDeque<AbsoluteTime>,
    /// Real time in seconds that no step has counted yet.
    owed: AbsoluteTime,
}

impl EvenSteps {
    fn longest_gap(&self) -> AbsoluteTime {
        self.gaps.iter().copied().fold(SHORTEST_FRAME, f64::max)
    }

    /// The step of a frame that comes `gap` seconds after the last one.
    fn next(&mut self, gap: AbsoluteTime) -> AbsoluteTime {
        self.owed += gap;
        let hitch = self.longest_gap() * HITCH;
        if self.gaps.len() == EVEN_FRAMES {
            self.gaps.pop_front();
        }
        // Cut short, a hitch hardly moves the mean. When the frame rate drops
        // for good, the limit grows with each frame until it fits the new one.
        self.gaps.push_back(gap.min(hitch));
        let step = if gap > hitch {
            self.owed
        } else {
            let mean = self.gaps.iter().sum::<AbsoluteTime>() / self.gaps.len() as AbsoluteTime;
            let most_behind = self.longest_gap() - mean;
            mean.max(self.owed - most_behind).min(self.owed)
        };
        self.owed -= step;
        step
    }
}

/// Frame timer and fixed-tick conversion utility.
#[derive(TypeUuid)]
#[uuid = "b0a01abf-afee-4107-94e8-6e2fbab21f72"]
pub struct Time {
    timers: RefCell<HashMap<&'static str, Instant>>,
    last_time: Instant,
    even_steps: EvenSteps,
    tick_rate: TimeType,
    /// Scaled elapsed runtime in ticks.
    time: TickClock,
    /// Unscaled elapsed runtime in ticks.
    static_time: TickClock,
    /// Scaled frame delta in seconds.
    pub delta_time: TimeType,
    /// Unscaled frame delta in seconds.
    pub static_delta_time: TimeType,
    /// Multiplier applied to scaled time accumulation.
    pub time_scale: TimeType,
}

macro_rules! time_member_getter {
    ($member:ident: $ty:ty) => {
        #[doc = concat!("Returns `self.", stringify!($member), "`.")]
        pub fn $member(&self) -> $ty {
            self.$member
        }
    };
}

impl Default for Time {
    fn default() -> Self {
        Self::new(Self::DEFAULT_TICK_RATE_HZ)
    }
}

impl Time {
    const DEFAULT_TICK_RATE_HZ: TimeType = 120.0;

    /// Creates a timer with the given fixed tick rate.
    pub fn new(tick_rate: TimeType) -> Self {
        Self {
            timers: RefCell::new(HashMap::new()),
            last_time: Instant::now(),
            even_steps: EvenSteps::default(),
            tick_rate,
            time: TickClock::default(),
            static_time: TickClock::default(),
            delta_time: 0.0,
            static_delta_time: 0.0,
            time_scale: 1.0,
        }
    }

    fn rate(&self) -> AbsoluteTime {
        AbsoluteTime::from(self.tick_rate)
    }

    /// Advances the timer by the wall-clock time since the last update, in
    /// even steps: with vertical sync the frames show at even times, however
    /// uneven the times between the updates are. A frame much longer than the
    /// ones before it counts in full, and the timer is never more than one
    /// frame behind the wall clock.
    pub fn update_time(&mut self) {
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.last_time);
        self.last_time = now;
        let step = self.even_steps.next(elapsed.as_secs_f64());
        self.advance_by(step);
    }

    /// Holds the timer still for a frame: the runtime does not advance, the
    /// deltas are zero, and the next [`Self::update_time`] measures from now.
    pub fn hold(&mut self) {
        self.last_time = Instant::now();
        self.delta_time = 0.0;
        self.static_delta_time = 0.0;
    }

    /// Leaves `duration`, which has passed since the last update, out of the
    /// next [`Self::update_time`].
    pub fn exclude(&mut self, duration: Duration) {
        self.last_time += duration;
    }

    /// Advances the timer by an explicit `delta` in seconds.
    pub fn advance_by(&mut self, delta: AbsoluteTime) {
        let scaled = delta * AbsoluteTime::from(self.time_scale);
        self.static_delta_time = delta as TimeType;
        self.delta_time = scaled as TimeType;
        self.static_time.advance(delta * self.rate());
        self.time.advance(scaled * self.rate());
    }

    /// Sets the scaled elapsed runtime, for example to follow a server clock.
    pub fn set_time(&mut self, time: AbsoluteTime) {
        self.time = TickClock::from_ticks(time * self.rate());
    }

    /// Returns the scaled elapsed runtime in seconds.
    pub fn time(&self) -> AbsoluteTime {
        self.time.total() / self.rate()
    }

    /// Returns the unscaled elapsed runtime in seconds.
    pub fn static_time(&self) -> AbsoluteTime {
        self.static_time.total() / self.rate()
    }

    /// Returns the elapsed time since the named timer was first observed or
    /// last reset.
    pub fn timer(&self, name: &'static str) -> TimeType {
        let mut timers = self.timers.borrow_mut();
        let instant = timers.entry(name).or_insert(Instant::now());
        instant.elapsed().as_secs_f32()
    }

    /// Resets the named timer to the current instant.
    pub fn reset_timer(&self, name: &'static str) {
        self.timers.borrow_mut().insert(name, Instant::now());
    }

    /// Returns the unscaled frame delta as a [`Duration`].
    pub fn static_duration(&self) -> Duration {
        Duration::from_secs_f32(self.static_delta_time)
    }

    /// Returns the configured fixed tick rate in hertz.
    pub fn tick_rate(&self) -> TimeType {
        self.tick_rate
    }

    /// Returns the current fixed-tick index for scaled time.
    pub fn current_tick(&self) -> u32 {
        self.time.index()
    }

    /// Converts `time` in seconds into a fixed-tick index.
    pub fn time_to_tick(&self, time: AbsoluteTime) -> u32 {
        TickClock::from_ticks(time * self.rate()).index()
    }

    time_member_getter!(delta_time: TimeType);
    time_member_getter!(static_delta_time: TimeType);
    time_member_getter!(time_scale: TimeType);
}

#[cfg(test)]
mod tests;
