//! How the connection to a peer is, and when the log has to tell of it.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fmt;

/// How the connection to a peer is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct LinkState {
    /// How long a packet takes there and back, in seconds.
    pub ping: f32,
    /// The share of this peer's packets that did not arrive, from 0 to 1.
    pub loss: f32,
    /// Bytes per second from the peer.
    pub received: f32,
    /// Bytes per second to the peer.
    pub sent: f32,
    /// Seconds since anything came from the peer.
    pub silent: f32,
    /// How Steam rates the connection from 0 to 1, at this end and at the other.
    /// `None` for a peer at an address, and while Steam does not know.
    pub quality: Option<(f32, f32)>,
}

impl fmt::Display for LinkState {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "ping {:.0} ms, loss {:.0} %, in {:.1} kB/s, out {:.1} kB/s, heard {:.2} s ago",
            self.ping * 1000.0,
            self.loss * 100.0,
            self.received / 1000.0,
            self.sent / 1000.0,
            self.silent
        )?;
        if let Some((here, there)) = self.quality {
            let [here, there] = [here, there].map(|quality| quality * 100.0);
            write!(f, ", quality {here:.0} % here and {there:.0} % there")?;
        }
        Ok(())
    }
}

/// What is wrong with a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkTrouble {
    /// Nothing comes from the peer.
    Silent,
    /// Packets get lost.
    Lossy,
    /// Packets take long.
    Slow,
}

impl fmt::Display for LinkTrouble {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Silent => "silent",
            Self::Lossy => "losing packets",
            Self::Slow => "slow",
        })
    }
}

impl LinkState {
    /// Seconds without anything from a peer that are too many.
    pub const SILENT: f32 = 2.0;
    /// The share of lost packets that is too much.
    pub const LOSSY: f32 = 0.05;
    /// The ping in seconds that is too much.
    pub const SLOW: f32 = 0.25;

    /// Whether the connection has `trouble`.
    pub fn has(&self, trouble: LinkTrouble) -> bool {
        self.exceeds(trouble, 1.0)
    }

    /// Whether the connection is past `part` of the limit for `trouble`.
    fn exceeds(&self, trouble: LinkTrouble, part: f32) -> bool {
        match trouble {
            LinkTrouble::Silent => self.silent > Self::SILENT * part,
            LinkTrouble::Lossy => self.loss > Self::LOSSY * part,
            LinkTrouble::Slow => self.ping > Self::SLOW * part,
        }
    }
}

impl LinkTrouble {
    pub const ALL: [Self; 3] = [Self::Silent, Self::Lossy, Self::Slow];
}

/// A line for the log about a connection.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LinkLine {
    /// What is newly wrong, or `None` in a line that is only due.
    pub(crate) trouble: Option<LinkTrouble>,
    pub(crate) state: LinkState,
}

impl LinkLine {
    /// Writes the line about `peer` into the log.
    pub(crate) fn log(&self, peer: &str) {
        let Self { trouble, state } = self;
        match trouble {
            Some(trouble) => log::warn!("{peer} is {trouble}: {state}"),
            None => log::info!("{peer}: {state}"),
        }
    }
}

/// Watches one connection: it says when the log needs a line about it, and keeps
/// what it was like of late for when it breaks.
#[derive(Debug, Default)]
pub(crate) struct LinkWatch {
    state: LinkState,
    /// How it was at the end of each of the last seconds, the oldest first.
    seconds: VecDeque<LinkState>,
    since_second: f32,
    since_line: f32,
    /// What the log knows to be wrong.
    told: Vec<LinkTrouble>,
    /// The ping of the last line.
    told_ping: Option<f32>,
}

impl LinkWatch {
    /// Seconds between two lines while nothing happens.
    const EVERY: f32 = 10.0;
    /// Seconds between two lines at least.
    const APART: f32 = 1.0;
    /// How many seconds it keeps.
    const KEPT: usize = 30;
    /// How far below a limit the connection has to be until being past it is news
    /// again.
    const WELL_AGAIN: f32 = 0.8;
    /// How much a ping has to grow in seconds until that it doubled is news.
    const NOTICEABLE: f32 = 0.05;

    /// How the connection was when it was last looked at.
    pub(crate) fn state(&self) -> LinkState {
        self.state
    }

    /// Takes in how the connection is, `passed` seconds after the last time.
    /// Returns a line if the log needs one now.
    pub(crate) fn update(&mut self, passed: f32, state: LinkState) -> Option<LinkLine> {
        self.state = state;
        self.since_second += passed;
        self.since_line += passed;
        if self.since_second >= 1.0 {
            self.since_second %= 1.0;
            if self.seconds.len() == Self::KEPT {
                self.seconds.pop_front();
            }
            self.seconds.push_back(state);
        }
        self.told
            .retain(|&trouble| state.exceeds(trouble, Self::WELL_AGAIN));
        let mut news = LinkTrouble::ALL
            .into_iter()
            .find(|trouble| state.has(*trouble) && !self.told.contains(trouble));
        let doubled = |before: f32| state.ping > (before * 2.0).max(before + Self::NOTICEABLE);
        if news.is_none() && self.told_ping.is_some_and(doubled) {
            news = Some(LinkTrouble::Slow);
        }
        let wait = if news.is_some() {
            Self::APART
        } else {
            Self::EVERY
        };
        if self.since_line < wait {
            return None;
        }
        self.since_line = 0.0;
        self.told_ping = Some(state.ping);
        self.told = LinkTrouble::ALL
            .into_iter()
            .filter(|trouble| state.exceeds(*trouble, Self::WELL_AGAIN))
            .filter(|trouble| state.has(*trouble) || self.told.contains(trouble))
            .collect();
        Some(LinkLine {
            trouble: news,
            state,
        })
    }

    /// What the connection to `peer` was like in the last seconds, the oldest first,
    /// for the log.
    pub(crate) fn history(&self, peer: &str) -> Vec<String> {
        let seconds = self.seconds.iter().enumerate();
        seconds
            .map(|(index, state)| {
                format!("{peer}, {} s before: {state}", self.seconds.len() - index)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 0.05;

    fn good() -> LinkState {
        LinkState {
            ping: 0.048,
            loss: 0.0,
            received: 6000.0,
            sent: 11_200.0,
            silent: 0.03,
            quality: None,
        }
    }

    /// The lines that `watch` writes in `seconds` of `state`, with their times.
    fn lines(watch: &mut LinkWatch, seconds: f32, state: LinkState) -> Vec<(f32, String)> {
        let mut lines = Vec::new();
        for frame in 1..=(seconds / FRAME).round() as usize {
            if let Some(LinkLine { trouble, state }) = watch.update(FRAME, state) {
                let trouble = trouble.map_or("fine".into(), |trouble| trouble.to_string());
                lines.push((frame as f32 * FRAME, format!("{trouble}: {state}")));
            }
        }
        lines
    }

    #[test]
    fn a_line_says_what_the_connection_is_like() {
        assert_eq!(
            good().to_string(),
            "ping 48 ms, loss 0 %, in 6.0 kB/s, out 11.2 kB/s, heard 0.03 s ago"
        );
        let over_steam = LinkState {
            quality: Some((0.99, 0.875)),
            ..good()
        };
        let line = over_steam.to_string();
        assert!(
            line.ends_with(", quality 99 % here and 88 % there"),
            "{line}"
        );
    }

    #[test]
    fn a_good_connection_has_a_line_every_ten_seconds() {
        let lines = lines(&mut LinkWatch::default(), 35.0, good());
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines.iter().all(|(_, line)| line.starts_with("fine")));
        assert!((lines[1].0 - lines[0].0 - 10.0).abs() < 0.1);
    }

    #[test]
    fn trouble_has_a_line_at_once_and_only_one() {
        let bad = [
            (
                "slow",
                LinkState {
                    ping: 0.3,
                    ..good()
                },
            ),
            (
                "losing packets",
                LinkState {
                    loss: 0.07,
                    ..good()
                },
            ),
            (
                "silent",
                LinkState {
                    silent: 2.1,
                    ..good()
                },
            ),
            // It doubled, and is still far from the limit.
            (
                "slow",
                LinkState {
                    ping: 0.11,
                    ..good()
                },
            ),
        ];
        for (trouble, state) in bad {
            let mut watch = LinkWatch::default();
            lines(&mut watch, 12.0, good());
            let told = lines(&mut watch, 8.0, state);
            assert_eq!(told.len(), 1, "{told:?}");
            assert!(told[0].0 <= 2.0 * FRAME, "{told:?}");
            assert!(told[0].1.starts_with(trouble), "{told:?}");
            // Once it was well, it is news again.
            lines(&mut watch, 11.0, good());
            assert_eq!(lines(&mut watch, 5.0, state).len(), 1);
        }
    }

    #[test]
    fn a_ping_that_doubles_in_the_same_house_is_no_news() {
        let mut watch = LinkWatch::default();
        let near = |ping| LinkState { ping, ..good() };
        lines(&mut watch, 11.0, near(0.002));
        assert_eq!(lines(&mut watch, 8.0, near(0.009)), []);
    }

    #[test]
    fn lines_come_at_most_once_a_second() {
        let mut watch = LinkWatch::default();
        lines(&mut watch, 11.0, good());
        let mut times = Vec::new();
        for frame in 0..400 {
            // Another trouble every frame, and well again every tenth.
            let state = match frame % 10 {
                0..=2 => LinkState {
                    ping: 0.4,
                    ..good()
                },
                3..=5 => LinkState {
                    loss: 0.5,
                    ..good()
                },
                6..=8 => LinkState {
                    silent: 9.0,
                    ..good()
                },
                _ => good(),
            };
            if watch.update(FRAME, state).is_some() {
                times.push(frame as f32 * FRAME);
            }
        }
        assert!(times.len() > 10, "{times:?}");
        let apart = times.windows(2).map(|pair| pair[1] - pair[0]);
        assert!(apart.fold(f32::MAX, f32::min) > 0.99, "{times:?}");
    }

    #[test]
    fn it_remembers_the_last_thirty_seconds() {
        let mut watch = LinkWatch::default();
        lines(&mut watch, 40.0, good());
        let gone = LinkState {
            silent: 5.0,
            ..good()
        };
        lines(&mut watch, 5.0, gone);
        let history = watch.history("Player 2");
        assert_eq!(history.len(), 30);
        assert!(history[0].starts_with("Player 2, 30 s before: ping 48 ms"));
        assert!(history[24].ends_with("heard 0.03 s ago"), "{history:?}");
        assert!(history[29].starts_with("Player 2, 1 s before: "));
        assert!(history[29].ends_with("heard 5.00 s ago"), "{history:?}");
    }
}
