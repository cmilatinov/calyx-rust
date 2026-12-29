//! Why a connection ended, for the game and in words for the log.

use renet::DisconnectReason;
use renet_netcode::NetcodeDisconnectReason;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::time::Duration;

/// How a peer's part in a session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Departure {
    /// It said goodbye: its player left, or its game closed.
    Left,
    /// It was not heard any more, or something broke the connection.
    Lost,
    /// It was not let in.
    Refused,
}

impl fmt::Display for Departure {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Left => "left",
            Self::Lost => "lost",
            Self::Refused => "refused",
        })
    }
}

/// Why a connection ended: what it means, that in words, and what the library
/// that noticed it calls it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ending {
    pub(crate) departure: Departure,
    words: String,
    library: String,
}

impl fmt::Display for Ending {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}: {} ({})", self.departure, self.words, self.library)
    }
}

/// How long netcode waits for a silent peer. See `ClientAuthentication::Unsecure`.
const PATIENCE: Duration = Duration::from_secs(15);

/// How much earlier than after [`PATIENCE`] a silent peer may be given up, as the
/// time is counted in ticks.
const ALMOST: Duration = Duration::from_secs(1);

/// The codes Steam has for a game that ended the connection by itself in good order.
#[cfg(any(feature = "steam", test))]
const STEAM_SAID_GOODBYE: std::ops::RangeInclusive<i32> = 1000..=1999;

impl Ending {
    pub(crate) fn new(
        departure: Departure,
        words: impl Into<String>,
        library: impl fmt::Debug,
    ) -> Self {
        Self {
            departure,
            words: words.into(),
            library: format!("{library:?}"),
        }
    }

    fn silent(silent: Duration, library: impl fmt::Debug) -> Self {
        let words = format!("nothing heard for {:.1} s", silent.as_secs_f32());
        Self::new(Departure::Lost, words, library)
    }

    /// Why a client at an address is gone, which had been `silent` for so long.
    /// Netcode has one reason for one that said goodbye and one it gave up.
    pub(crate) fn of_client(reason: DisconnectReason, silent: Duration) -> Self {
        if reason != DisconnectReason::Transport {
            Self::broken(reason)
        } else if silent >= PATIENCE - ALMOST {
            Self::silent(silent, reason)
        } else {
            Self::new(Departure::Left, "it said goodbye", reason)
        }
    }

    /// Renet itself gave up a connection, for `reason`.
    pub(crate) fn broken(reason: DisconnectReason) -> Self {
        Self::new(Departure::Lost, reason.to_string(), reason)
    }

    /// Why the host at an address is gone, which had been `silent` for so long.
    pub(crate) fn of_host(reason: NetcodeDisconnectReason, silent: Duration) -> Self {
        use NetcodeDisconnectReason::*;
        match reason {
            ConnectionTimedOut => Self::silent(silent, reason),
            DisconnectedByServer => {
                Self::new(Departure::Left, "it said that the session is over", reason)
            }
            DisconnectedByClient => {
                Self::new(Departure::Left, "this game ended the connection", reason)
            }
            ConnectionDenied => {
                Self::new(Departure::Refused, "it did not let this player in", reason)
            }
            ConnectTokenExpired | ConnectionResponseTimedOut | ConnectionRequestTimedOut => {
                Self::new(Departure::Lost, "it did not answer", reason)
            }
        }
    }

    /// Why a connection over Steam ended, whose other side had been `silent` for so
    /// long. `end` is Steam's code and its name. Whoever `was_in` left with the same
    /// code that somebody gets who is not let in.
    #[cfg(any(feature = "steam", test))]
    pub(crate) fn over_steam(end: Option<(i32, String)>, was_in: bool, silent: Duration) -> Self {
        // The name is not a text, but a name to look up.
        struct Name(String);
        impl fmt::Debug for Name {
            fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
        let (code, name) = end.unwrap_or((0, "Steam gave no reason".into()));
        let name = Name(name);
        match (STEAM_SAID_GOODBYE.contains(&code), was_in) {
            (true, true) => Self::new(Departure::Left, "it said goodbye", name),
            (true, false) => Self::new(Departure::Refused, "it did not let this player in", name),
            (false, true) => Self::silent(silent, name),
            (false, false) => Self::new(Departure::Lost, "it did not answer", name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Duration = Duration::from_millis(40);
    const LONG: Duration = Duration::from_millis(14_980);

    #[test]
    fn a_client_that_was_silent_for_long_is_lost_and_another_left() {
        let ending = |silent| Ending::of_client(DisconnectReason::Transport, silent).to_string();
        assert_eq!(ending(SHORT), "left: it said goodbye (Transport)");
        assert_eq!(ending(LONG), "lost: nothing heard for 15.0 s (Transport)");
        let full = DisconnectReason::ReceivedInvalidChannelId(9);
        let broken = Ending::of_client(full, SHORT);
        assert_eq!(broken.departure, Departure::Lost);
        assert!(broken.to_string().contains("invalid channel 9"));
    }

    #[test]
    fn a_guest_knows_why_its_host_is_gone() {
        use NetcodeDisconnectReason::*;
        for (reason, departure) in [
            (ConnectionTimedOut, Departure::Lost),
            (ConnectionRequestTimedOut, Departure::Lost),
            (DisconnectedByServer, Departure::Left),
            (ConnectionDenied, Departure::Refused),
        ] {
            assert_eq!(Ending::of_host(reason, LONG).departure, departure);
        }
        assert_eq!(
            Ending::of_host(ConnectionTimedOut, LONG).to_string(),
            "lost: nothing heard for 15.0 s (ConnectionTimedOut)"
        );
    }

    #[test]
    fn over_steam_only_the_codes_of_a_goodbye_mean_that_somebody_left() {
        let ending = |code: i32, was_in| {
            let end = Some((code, format!("Code{code}")));
            Ending::over_steam(end, was_in, Duration::from_secs(10))
        };
        assert_eq!(ending(1000, true).departure, Departure::Left);
        assert_eq!(ending(1000, false).departure, Departure::Refused);
        assert_eq!(
            ending(5003, true).to_string(),
            "lost: nothing heard for 10.0 s (Code5003)"
        );
        assert_eq!(ending(2000, true).departure, Departure::Lost);
        assert_eq!(ending(5003, false).departure, Departure::Lost);
        let unknown = Ending::over_steam(None, true, SHORT);
        assert_eq!(unknown.departure, Departure::Lost);
        assert!(unknown.to_string().ends_with("(Steam gave no reason)"));
    }
}
