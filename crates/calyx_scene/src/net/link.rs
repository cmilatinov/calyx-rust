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
}

impl fmt::Display for LinkState {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "ping {:.0} ms, loss {:.0} %, in {:.1} kB/s, out {:.1} kB/s",
            self.ping * 1000.0,
            self.loss * 100.0,
            self.received / 1000.0,
            self.sent / 1000.0
        )
    }
}

/// What is wrong with a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkTrouble {
    /// Packets get lost, all of them if the peer is gone.
    Lossy,
    /// Packets take long.
    Slow,
}

impl fmt::Display for LinkTrouble {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Lossy => "losing packets",
            Self::Slow => "slow",
        })
    }
}

impl LinkState {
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
            LinkTrouble::Lossy => self.loss > Self::LOSSY * part,
            LinkTrouble::Slow => self.ping > Self::SLOW * part,
        }
    }
}

impl LinkTrouble {
    pub const ALL: [Self; 2] = [Self::Lossy, Self::Slow];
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
mod tests;
