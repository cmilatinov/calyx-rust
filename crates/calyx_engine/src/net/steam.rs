//! Sessions through a Steam lobby: who the host lets in and when a guest tries
//! again, and in `transport` the connections themselves.
//! See `docs/design/net/networking.md#steam-sessions`.

use renet::ClientId;
use std::collections::HashSet;
use std::time::Duration;

#[cfg(feature = "steam")]
mod transport;

#[cfg(feature = "steam")]
pub(super) use transport::{SteamGuest, SteamHost};

/// The accounts that may connect to the host: the lobby's `members` without
/// those already `connected`.
///
/// A player whose game crashed can be back before the host notices the loss.
/// Renet would take the new connection for the old one, under the same id, so
/// the host refuses it until the old one is gone.
fn accounts_to_admit(
    members: impl IntoIterator<Item = ClientId>,
    connected: &[ClientId],
) -> HashSet<ClientId> {
    members
        .into_iter()
        .filter(|member| !connected.contains(member))
        .collect()
}

/// When a guest in the lobby connects to its host.
///
/// The host refuses a guest it does not yet see in the lobby, and one whose
/// earlier connection it still holds, so a failed attempt is repeated.
#[derive(Default)]
struct JoinAttempts {
    waited: Duration,
    next_attempt: Duration,
    joined: bool,
}

impl JoinAttempts {
    /// How long failed attempts are repeated. Steam takes 10 seconds to notice
    /// a lost connection.
    const PATIENCE: Duration = Duration::from_secs(15);
    const PAUSE: Duration = Duration::from_secs(1);

    fn wait(&mut self, duration: Duration) {
        self.waited += duration;
    }

    /// Whether to connect now, given that no attempt is under way.
    fn is_due(&self) -> bool {
        self.waited >= self.next_attempt
    }

    fn succeeded(&mut self) {
        self.joined = true;
    }

    /// Whether to try again after a pause, now that the connection failed or
    /// was lost.
    fn try_again(&mut self) -> bool {
        self.next_attempt = self.waited + Self::PAUSE;
        !self.joined && self.waited < Self::PATIENCE
    }
}

#[cfg(test)]
mod tests;
