use super::{accounts_to_admit, JoinAttempts, LobbyLeavers};
use crate::net::Network;
use crate::steam::{LobbyId, Steam};

#[test]
fn the_host_admits_lobby_members_that_are_not_connected() {
    assert_eq!(accounts_to_admit([1, 2, 3], &[2, 9]), [1, 3].into());
}

#[test]
fn a_player_who_is_connected_and_left_the_lobby_is_news_once() {
    let mut leavers = LobbyLeavers::default();
    leavers.look(&[1, 2, 3], &[2, 3]);
    assert!(leavers.take().is_empty());
    leavers.look(&[1, 3], &[2, 3]);
    leavers.look(&[1, 3], &[2, 3]);
    assert_eq!(leavers.take(), [2]);
    leavers.look(&[1, 3], &[3]);
    assert!(leavers.take().is_empty());
    // It is back, and leaves again.
    leavers.look(&[1, 3], &[2, 3]);
    assert_eq!(leavers.take(), [2]);
}

#[test]
fn a_refused_guest_tries_again_until_its_patience_ends() {
    let mut attempts = JoinAttempts::default();
    assert!(attempts.is_due(), "the first attempt starts at once");

    assert!(attempts.try_again());
    assert!(!attempts.is_due());
    attempts.wait(JoinAttempts::PAUSE);
    assert!(attempts.is_due());

    attempts.wait(JoinAttempts::PATIENCE);
    assert!(!attempts.try_again());
}

#[test]
fn a_guest_that_joined_does_not_reconnect() {
    let mut attempts = JoinAttempts::default();
    attempts.succeeded();
    assert!(!attempts.try_again());
}

#[test]
fn without_steam_a_steam_session_fails_and_ends_the_earlier_one() {
    let mut steam = Steam::default();
    let mut network = Network::default();
    network.host("127.0.0.1:0".parse().unwrap()).unwrap();
    assert!(network.host_steam(&steam, 4).is_err());
    assert!(!network.is_host());
    assert_eq!(network.local_id(), None);

    network.host("127.0.0.1:0".parse().unwrap()).unwrap();
    assert!(network.join_steam(&mut steam, LobbyId(7)).is_err());
    assert!(!network.is_host());
    assert_eq!(network.lobby(), None);
}
