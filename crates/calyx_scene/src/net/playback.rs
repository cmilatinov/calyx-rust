//! Plays back a value that another peer sends, evenly and a little late.

use crate::core::AbsoluteTime;
use lerp::Lerp;
use std::collections::VecDeque;

/// How far the measured lag may be off, in seconds, before it is measured anew:
/// one of the two games was paused, or the route between them changed.
const LOST: AbsoluteTime = 0.25;

/// How much of the way the lag follows a sample that took longer.
const FOLLOW: AbsoluteTime = 0.001;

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
    /// Seconds from a time stamp to this peer's clock, for the samples that
    /// arrive the soonest. `None` until one does.
    lag: Option<AbsoluteTime>,
    /// What this peer's clock read when the value was last shown, and the lag it
    /// was shown at.
    shown: Option<(AbsoluteTime, AbsoluteTime)>,
}

impl<T> Default for Playback<T> {
    fn default() -> Self {
        Self {
            samples: VecDeque::new(),
            lag: None,
            shown: None,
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
        self.lag = Some(match self.lag {
            Some(lag) if (took - lag).abs() <= LOST => {
                if took < lag {
                    took
                } else {
                    lag + (took - lag) * FOLLOW
                }
            }
            _ => {
                self.samples.clear();
                self.shown = None;
                took
            }
        });
        // Samples may arrive in another order, or twice.
        let at = self.samples.partition_point(|(time, _)| *time < sent);
        match self.samples.get_mut(at) {
            Some((time, sample)) if *time == sent => *sample = value,
            _ => self.samples.insert(at, (sent, value)),
        }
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
    /// so that nothing jumps when a sample is faster than all before.
    fn shown_lag(&mut self, now: AbsoluteTime) -> AbsoluteTime {
        let lag = self.lag.unwrap_or_default();
        let shown = self.shown.map_or(lag, |(before, shown)| {
            let step = (now - before).max(0.0) * CATCH_UP;
            shown + (lag - shown).clamp(-step, step)
        });
        self.shown = self.lag.map(|_| (now, shown));
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::Playback;

    const FRAME: f64 = 1.0 / 144.0;
    const TICK: f64 = 1.0 / 30.0;
    const DELAY: f64 = 3.0 * TICK;

    /// Shows a peer that moves at 1 m/s and sends its place every frame, in a
    /// packet per tick that takes `latency` and up to `jitter` seconds longer.
    /// Its clock is `ahead` of this one. Returns what each frame after the
    /// first second shows, less what the peer's place is then.
    fn shown(latency: f64, jitter: f64, ahead: f64) -> Vec<f64> {
        let mut playback = Playback::default();
        let mut packets = Vec::new();
        for tick in 0..300 {
            let sent = f64::from(tick) * TICK;
            let late = jitter * f64::from(tick * 7 % 10) / 10.0;
            let places = (0..5).map(|frame| sent - f64::from(frame) * FRAME);
            packets.push((sent + latency + late, places.collect::<Vec<_>>()));
        }
        let mut packets = packets.into_iter().peekable();
        let mut behind = Vec::new();
        for frame in 0..1200 {
            // This peer reads its packets once a tick too.
            let now = f64::from(frame) * FRAME;
            let read = (now / TICK).floor() * TICK;
            while let Some((_, places)) = packets.next_if(|(arrives, _)| *arrives <= read) {
                for place in places {
                    playback.receive(place + ahead, now, place as f32);
                }
            }
            let place = playback.value(now, DELAY, true);
            if frame >= 144 {
                behind.push(now - f64::from(place.unwrap()));
            }
        }
        behind
    }

    #[test]
    fn it_shows_an_even_motion_at_any_latency() {
        for (latency, jitter, ahead) in [(0.0, 0.0, 0.0), (0.04, 0.02, 300.0), (0.15, 0.03, -300.0)]
        {
            let behind = shown(latency, jitter, ahead);
            // How far apart two frames show it, against how far it went.
            let uneven = behind
                .windows(2)
                .map(|pair| (pair[1] - pair[0]).abs() / FRAME);
            let uneven = uneven.fold(0.0, f64::max);
            assert!(uneven < 0.11, "{uneven} of a frame at {latency} s");
            let most = behind.iter().copied().fold(0.0, f64::max);
            let limit = latency + jitter + DELAY + TICK;
            assert!(most < limit, "{most} s behind at {latency} s");
        }
    }

    #[test]
    fn a_seed_shows_until_the_first_sample() {
        let mut playback = Playback::default();
        assert_eq!(playback.value(9.0, DELAY, true), None);
        playback.seed(1.0f32);
        assert_eq!(playback.value(9.0, DELAY, true), Some(1.0));
        playback.receive(700.0, 9.0, 2.0);
        playback.seed(1.0);
        assert_eq!(playback.value(9.0, DELAY, true), Some(2.0));
    }

    #[test]
    fn samples_play_in_the_order_they_were_sent() {
        let mut playback = Playback::default();
        for (sent, value) in [(0.0, 0.0f32), (0.2, 2.0), (0.1, 1.0), (0.2, 2.0)] {
            playback.receive(sent, 0.2, value);
        }
        // The fastest of them took no time.
        playback.shown = Some((0.0, 0.0));
        let mut at = |now| playback.value(now, 0.0, true).unwrap();
        for (now, value) in [(0.05, 0.5), (0.15, 1.5), (0.2, 2.0), (0.5, 2.0)] {
            assert!((at(now) - value).abs() < 0.02, "{} at {now}", at(now));
        }
    }

    #[test]
    fn it_finds_the_peer_again_after_a_pause() {
        let mut playback = Playback::default();
        playback.receive(5.0, 5.0, 0.0f32);
        // The peer's clock stood still for ten seconds, then went on.
        for frame in 1..60 {
            let time = 5.0 + f64::from(frame) * FRAME;
            playback.receive(time, time + 10.0, frame as f32);
        }
        let now = 15.0 + 59.0 * FRAME;
        let shown = playback.value(now, 10.0 * FRAME, true).unwrap();
        assert!((shown - 49.0).abs() < 0.5, "{shown}");
    }
}
