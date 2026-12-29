//! What the network view says, as text.

use crate::net::{LinkState, LinkTrouble, NetworkIdRange};
use serde::{Deserialize, Serialize};
use std::fmt;

/// What a game says about a peer in its own column of the network view.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remark {
    pub text: String,
    /// Whether the view marks it as something that is wrong.
    pub is_bad: bool,
}

/// How a peer is.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct PeerNumbers {
    /// What the log calls it.
    pub number: NetworkIdRange,
    /// What the player calls it.
    pub name: String,
    /// `None` while this peer does not know, as for everything here.
    pub link: Option<LinkState>,
    /// Whether it is the host, which a client is connected to itself.
    pub is_host: bool,
    /// Whether that is the host's connection to it, as the host said.
    pub is_from_host: bool,
    /// How many seconds late the peer is shown.
    pub behind: Option<f32>,
    pub remark: Option<Remark>,
    /// Whether it has left the session.
    pub is_gone: bool,
}

/// The session this peer is in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SessionNumbers {
    pub is_host: bool,
    pub is_over_steam: bool,
    pub number: Option<u32>,
    /// Whether the connection to the host is over, and the game has not left yet.
    pub is_over: bool,
}

impl fmt::Display for SessionNumbers {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if self.is_host { "Host" } else { "Guest" })?;
        // The address itself says where somebody lives, and the log is sent around.
        f.write_str(if self.is_over_steam {
            " over Steam"
        } else {
            " at an address"
        })?;
        if let Some(number) = self.number {
            write!(f, ", session {number}")?;
        }
        f.write_str(if self.is_over {
            ", connection over"
        } else {
            ""
        })
    }
}

/// Everything that the view shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Numbers {
    pub session: Option<SessionNumbers>,
    pub peers: Vec<PeerNumbers>,
}

/// A text in the table.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Cell {
    pub text: String,
    /// Whether what it says is past a limit.
    pub is_bad: bool,
}

impl Cell {
    fn new(text: String, is_bad: bool) -> Self {
        Self { text, is_bad }
    }

    /// As the player reads it. Not everybody sees a color, so what is bad has a sign too.
    pub fn shown(&self) -> String {
        let Self { text, is_bad } = self;
        match is_bad {
            true => format!("{text} !"),
            false => text.clone(),
        }
    }
}

/// What the columns are called, and how wide they are for a font size of 1. The game's own
/// comes after them.
pub(super) const COLUMNS: [(&str, f32); 6] = [
    ("Player", 5.0),
    ("Ping", 4.2),
    ("Loss", 3.2),
    ("In / out", 6.2),
    ("Heard", 5.4),
    ("Behind", 3.3),
];

/// What a cell says that nobody knows.
const UNKNOWN: &str = "-";

impl PeerNumbers {
    pub fn cells(&self) -> [Cell; COLUMNS.len() + 1] {
        let name = Cell::new(self.name.clone(), false);
        if self.is_gone {
            let mut cells = <[Cell; COLUMNS.len() + 1]>::default();
            cells[0] = name;
            cells[1] = Cell::new("gone".into(), true);
            return cells;
        }
        let of_link = |text: &dyn Fn(&LinkState) -> String, trouble: Option<LinkTrouble>| {
            let is_bad = |link: &LinkState| trouble.is_some_and(|trouble| link.has(trouble));
            self.link
                .as_ref()
                .map(|link| Cell::new(text(link), is_bad(link)))
        };
        let kilobytes = |bytes: f32| bytes / 1000.0;
        let cells = [
            Some(name),
            of_link(
                &|link| format!("{:.0} ms", link.ping * 1000.0),
                Some(LinkTrouble::Slow),
            ),
            of_link(
                &|link| format!("{:.0} %", link.loss * 100.0),
                Some(LinkTrouble::Lossy),
            ),
            of_link(
                &|link| {
                    let [received, sent] = [link.received, link.sent].map(kilobytes);
                    format!("{received:.0} / {sent:.0} kB/s")
                },
                None,
            ),
            of_link(
                &|link| format!("{:.2} s ago", link.silent),
                Some(LinkTrouble::Silent),
            ),
            self.behind
                .map(|behind| Cell::new(format!("{behind:.1} s"), false)),
            self.remark
                .as_ref()
                .map(|remark| Cell::new(remark.text.clone(), remark.is_bad)),
        ];
        cells.map(|cell| cell.unwrap_or_else(|| Cell::new(UNKNOWN.into(), false)))
    }

    /// The line of the log about it. `remarks` is what the game's own column is called.
    fn line(&self, remarks: &str) -> String {
        let mut line = format!("Player {}", self.number);
        if self.is_gone {
            return line + ": gone";
        }
        line += match self.is_from_host {
            true => " for the host: ",
            false => ": ",
        };
        match &self.link {
            Some(link) => line += &link.to_string(),
            None if self.is_host => line += "the connection to it is over",
            None => line += "only the host knows how it is",
        }
        if let Some(behind) = self.behind {
            line += &format!(", shown {behind:.2} s behind");
        }
        // Without a name the game has no such column.
        if let Some(remark) = self.remark.as_ref().filter(|_| !remarks.is_empty()) {
            line += &format!(", {}: {}", remarks.to_lowercase(), remark.text);
        }
        line
    }
}

impl Numbers {
    /// What stands above the table.
    pub fn title(&self) -> String {
        match &self.session {
            Some(session) => session.to_string(),
            None => "No session".into(),
        }
    }

    /// What stands in place of the table while nobody would be in it.
    pub fn instead(&self) -> Option<&'static str> {
        (self.session.is_some() && self.peers.is_empty()).then_some("Nobody else is here")
    }

    /// All of it for the log.
    pub fn lines(&self, remarks: &str) -> Vec<String> {
        let peers = self.peers.iter().map(|peer| peer.line(remarks));
        let instead = self.instead().map(String::from);
        [self.title()]
            .into_iter()
            .chain(peers)
            .chain(instead)
            .collect()
    }
}

#[cfg(test)]
mod tests;
