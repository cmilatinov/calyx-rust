use super::{JoinedLobbies, LobbyMembership};
use crate::steam::LobbyId;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

const LOBBY: LobbyId = LobbyId(7);

/// A membership whose departures arrive at the receiver.
fn membership() -> (Arc<LobbyMembership>, Receiver<LobbyId>) {
    let (left, departures) = channel();
    (leaving_through(&left), departures)
}

fn leaving_through(left: &Sender<LobbyId>) -> Arc<LobbyMembership> {
    let left = left.clone();
    LobbyMembership::new(move |lobby| left.send(lobby).unwrap())
}

#[test]
fn ending_a_session_leaves_its_lobby() {
    let (session, departures) = membership();
    let callback = session.clone();
    assert_eq!(session.lobby(), None);

    callback.set_answer(Some(LOBBY));
    drop(callback);
    assert_eq!(session.lobby(), Some(LOBBY));
    assert!(departures.try_recv().is_err());

    drop(session);
    assert_eq!(departures.try_recv(), Ok(LOBBY));
}

#[test]
fn a_lobby_entered_after_the_session_ended_is_left() {
    let (session, departures) = membership();
    let callback = session.clone();
    drop(session);
    assert!(departures.try_recv().is_err());

    callback.set_answer(Some(LOBBY));
    drop(callback);
    assert_eq!(departures.try_recv(), Ok(LOBBY));
}

#[test]
fn a_lobby_never_entered_is_not_left() {
    let (session, departures) = membership();
    session.set_answer(None);
    assert!(session.has_failed());
    assert_eq!(session.lobby(), None);

    drop(session);
    assert!(departures.try_recv().is_err());
}

#[test]
fn joining_a_lobby_again_while_entering_it_keeps_the_player_in_it() {
    let (left, departures) = channel();
    let mut joined = JoinedLobbies::default();
    let first = joined.join(LOBBY, || leaving_through(&left));
    let callback = first.clone();
    drop(first);
    let second = joined.join(LOBBY, || panic!("already entering"));

    callback.set_answer(Some(LOBBY));
    drop(callback);
    assert_eq!(second.lobby(), Some(LOBBY));
    assert!(departures.try_recv().is_err());

    drop(second);
    assert_eq!(departures.try_recv(), Ok(LOBBY));
}

#[test]
fn a_failed_or_left_lobby_can_be_joined_again() {
    let (left, _departures) = channel();
    let mut joined = JoinedLobbies::default();
    let failed = joined.join(LOBBY, || leaving_through(&left));
    failed.set_answer(None);

    let again = joined.join(LOBBY, || leaving_through(&left));
    assert!(!Arc::ptr_eq(&failed, &again));
    again.set_answer(Some(LOBBY));
    drop(again);

    let after_leaving = joined.join(LOBBY, || leaving_through(&left));
    assert_eq!(after_leaving.lobby(), None);
}
