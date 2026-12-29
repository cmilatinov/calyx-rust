//! Plays back a value that another peer sends, evenly and a little late.

use crate::core::AbsoluteTime;
use crate::net::outgoing_syncs::REMINDS;
use lerp::Lerp;
use std::collections::VecDeque;

/// How far the measured lag may be off, in seconds, before it is measured anew:
/// one of the two games was paused, or the route between them changed.
const LOST: AbsoluteTime = 0.25;

/// How many samples in a row have to take longer by the same time until that is how
/// long they take now. A single one is only late.
const IN_A_ROW: usize = 3;

/// How long the fastest sample counts for, in seconds, and up to twice as long.
/// When every sample since took longer, so does the route now.
const WINDOW: AbsoluteTime = 1.0;

/// How much faster or slower than the clock the playback runs to get to where the
/// lag has it, as a share of the time.
const CATCH_UP: AbsoluteTime = 0.1;

/// The values another peer sent, on that peer's own clock.
///
/// The clocks of two peers are never compared. What counts is how far a sample's
/// time stamp is behind this peer's clock when it arrives, its lag. Playback stays
/// behind the smallest lag of late, so neither the latency nor the clocks matter:
/// only how much longer than the fastest sample others take, which the delay
/// covers.
#[derive(Clone)]
pub(crate) struct Playback<T> {
    /// Samples by the time stamp of the peer that sent them.
    samples: VecDeque<(AbsoluteTime, T)>,
    /// `None` until a sample arrives.
    lag: Option<Lag>,
    /// What this peer's clock read when the value was last shown, and the lag it
    /// was shown at.
    shown: Option<(AbsoluteTime, AbsoluteTime)>,
    /// The last samples whose lag was too far off, in the order they came, with that
    /// lag.
    strays: Vec<(AbsoluteTime, AbsoluteTime, T)>,
    /// How often it was measured anew.
    restarts: u32,
    /// See [`Self::behind`].
    behind: Option<AbsoluteTime>,
}

/// Seconds from a time stamp to this peer's clock, for the samples of late that
/// arrive the soonest.
#[derive(Clone, Copy)]
struct Lag {
    /// The least of the current window, and of the one before.
    least: [AbsoluteTime; 2],
    /// When the current window began.
    since: AbsoluteTime,
}

impl Lag {
    fn new(took: AbsoluteTime, now: AbsoluteTime) -> Self {
        Self {
            least: [took; 2],
            since: now,
        }
    }

    fn take_in(&mut self, took: AbsoluteTime, now: AbsoluteTime) {
        let [current, _] = self.least;
        if now - self.since >= WINDOW {
            self.least = [took, current];
            self.since = now;
        } else {
            self.least[0] = current.min(took);
        }
    }

    fn seconds(&self) -> AbsoluteTime {
        let [current, before] = self.least;
        current.min(before)
    }
}

impl<T> Default for Playback<T> {
    fn default() -> Self {
        Self {
            samples: VecDeque::new(),
            lag: None,
            shown: None,
            strays: Vec::new(),
            restarts: 0,
            behind: None,
        }
    }
}

impl<T: Clone + Lerp<f32>> Playback<T> {
    /// Takes in `value`, which a join snapshot holds, unless a live one came
    /// first. It shows until one comes.
    pub(crate) fn seed(&mut self, value: T) {
        if self.lag.is_none() {
            self.samples = VecDeque::from([(0.0, value)]);
        }
    }

    /// Takes in `value`, which the other peer had when its clock read `sent`.
    /// This peer's clock reads `now`.
    pub(crate) fn receive(&mut self, sent: AbsoluteTime, now: AbsoluteTime, value: T) {
        let took = now - sent;
        match &mut self.lag {
            Some(lag) if took > lag.seconds() + LOST => {
                self.stray(sent, now, value);
                return;
            }
            Some(lag) if took >= lag.seconds() - LOST => {
                self.strays.clear();
                lag.take_in(took, now);
            }
            // Nothing arrives sooner than the route takes, so the route is another one.
            lag => {
                self.restarts += u32::from(lag.is_some());
                *lag = Some(Lag::new(took, now));
                self.samples.clear();
                self.strays.clear();
                self.shown = None;
            }
        }
        self.insert(sent, value);
    }

    /// Takes in a sample that took much longer than those before. It still says where
    /// the value was, and if more like it follow, this is how long they take now.
    fn stray(&mut self, sent: AbsoluteTime, now: AbsoluteTime, value: T) {
        let took = now - sent;
        self.strays
            .retain(|(_, before, _)| (took - before).abs() <= LOST);
        self.strays.push((sent, took, value.clone()));
        let newest = self.samples.back().map_or(sent, |(time, _)| *time);
        if sent >= newest {
            // What is shown ends with it until then.
            self.insert(sent, value);
        }
        if self.strays.len() < IN_A_ROW {
            return;
        }
        let strays = std::mem::take(&mut self.strays);
        let soonest = strays.iter().map(|(_, took, _)| *took);
        let soonest = soonest.fold(AbsoluteTime::INFINITY, AbsoluteTime::min);
        self.lag = Some(Lag::new(soonest, now));
        self.shown = None;
        self.restarts += 1;
        // The clock may have been set back too, and then none of them was taken in.
        let sent = strays.iter().map(|(sent, ..)| *sent);
        let latest = sent.fold(AbsoluteTime::NEG_INFINITY, AbsoluteTime::max);
        if self.samples.back().is_some_and(|(time, _)| *time > latest) {
            self.samples.clear();
            for (sent, _, value) in strays {
                self.insert(sent, value);
            }
        }
    }

    /// Puts a sample where it belongs. They may arrive in another order, or twice.
    fn insert(&mut self, sent: AbsoluteTime, value: T) {
        let at = self.samples.partition_point(|(time, _)| *time < sent);
        match self.samples.get_mut(at) {
            Some((time, sample)) if *time == sent => *sample = value,
            _ => self.samples.insert(at, (sent, value)),
        }
    }

    /// Forgets everything, as if nothing had come yet.
    pub(crate) fn start_anew(&mut self) {
        *self = Self {
            restarts: self.restarts + 1,
            ..Self::default()
        };
    }

    /// How often it was measured anew.
    pub(crate) fn restarts(&self) -> u32 {
        self.restarts
    }

    /// How old the value was when it was last shown, in seconds, without the time that
    /// the fastest samples take to get here. `None` until the other peer sent one.
    pub(crate) fn behind(&self) -> Option<AbsoluteTime> {
        self.behind
    }

    /// The value to show when this peer's clock reads `now`: what the other
    /// peer had `delay` seconds before its latest samples, or its oldest one
    /// while none is that old. Forgets the samples before it.
    pub(crate) fn value(
        &mut self,
        now: AbsoluteTime,
        delay: AbsoluteTime,
        interpolate: bool,
    ) -> Option<T> {
        let shown = now - self.shown_lag(now) - delay;
        self.behind = self.lag.map(|lag| {
            let newest = self.samples.back().map_or(shown, |(time, _)| *time);
            // Until the next reminder nobody can tell a value that stays the same from one
            // whose samples are lost.
            let is_overdue = shown - newest > REMINDS;
            now - lag.seconds() - if is_overdue { newest } else { shown }
        });
        let next = self.samples.partition_point(|(time, _)| *time <= shown);
        self.samples.drain(..next.saturating_sub(1));
        let (time, value) = self.samples.front()?;
        match self.samples.get(1) {
            Some((next_time, next)) if interpolate && *time <= shown => {
                let part = (shown - time) / (next_time - time);
                Some(value.clone().lerp(next.clone(), part as f32))
            }
            _ => Some(value.clone()),
        }
    }

    /// The lag to show the value at. It nears the measured one little by little,
    /// so that nothing jumps when samples get faster or slower.
    fn shown_lag(&mut self, now: AbsoluteTime) -> AbsoluteTime {
        let lag = self.lag.map_or(0.0, |lag| lag.seconds());
        let shown = self.shown.map_or(lag, |(before, shown)| {
            let step = (now - before).max(0.0) * CATCH_UP;
            shown + (lag - shown).clamp(-step, step)
        });
        self.shown = self.lag.map(|_| (now, shown));
        shown
    }
}

#[cfg(test)]
mod tests;
