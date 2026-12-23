//! Membership of Steam lobbies, without the calls to Steam.

use super::LobbyId;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock, Weak};

/// A lobby this player is in or asked to enter. Dropping the last reference
/// leaves the lobby.
///
/// The session holds one reference and the callback that Steam answers
/// through holds another. If the session ends before the answer, the callback
/// drops the last one, which leaves the lobby just entered.
pub(crate) struct LobbyMembership {
    answer: OnceLock<Option<LobbyId>>,
    leave: Box<dyn Fn(LobbyId) + Send + Sync>,
}

impl LobbyMembership {
    pub(crate) fn new(leave: impl Fn(LobbyId) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            answer: OnceLock::new(),
            leave: Box::new(leave),
        })
    }

    /// Keeps Steam's answer, which comes once: the lobby entered, or `None`
    /// if this player did not get in.
    pub(crate) fn set_answer(&self, answer: Option<LobbyId>) {
        let _ = self.answer.set(answer);
    }

    /// The lobby, once this player is in it.
    pub(crate) fn lobby(&self) -> Option<LobbyId> {
        self.answer.get().copied().flatten()
    }

    /// Whether Steam answered that this player did not get in.
    pub(crate) fn has_failed(&self) -> bool {
        self.answer.get() == Some(&None)
    }
}

impl Drop for LobbyMembership {
    fn drop(&mut self) {
        if let Some(lobby) = self.lobby() {
            (self.leave)(lobby);
        }
    }
}

/// The lobbies this player joined and has not left.
///
/// A second join of the same lobby shares the first one's membership. With
/// one each, dropping the first would leave the lobby under the second.
#[derive(Default)]
pub(crate) struct JoinedLobbies(HashMap<LobbyId, Weak<LobbyMembership>>);

impl JoinedLobbies {
    /// The membership of `lobby`, from `enter` unless there is one already.
    pub(crate) fn join(
        &mut self,
        lobby: LobbyId,
        enter: impl FnOnce() -> Arc<LobbyMembership>,
    ) -> Arc<LobbyMembership> {
        self.0.retain(|_, membership| membership.strong_count() > 0);
        let current = self.0.get(&lobby).and_then(Weak::upgrade);
        if let Some(membership) = current.filter(|membership| !membership.has_failed()) {
            return membership;
        }
        let membership = enter();
        self.0.insert(lobby, Arc::downgrade(&membership));
        membership
    }
}

#[cfg(test)]
mod tests;
