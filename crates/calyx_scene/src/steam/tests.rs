use super::{LobbyId, Steam};

#[test]
fn steam_is_unavailable_until_the_player_starts_it() {
    let mut steam = Steam::start(None);

    assert!(!steam.is_available());
    assert_eq!(steam.player_name(), None);
    assert_eq!(steam.take_join_request(), None);
    assert_eq!(steam.name_of(1), None);
    assert_eq!(steam.online_friends(), []);
    assert!(!steam.invite(1, LobbyId(1)));
}

/// Steam refuses app ID 0 whether or not its client runs, so this test never
/// signs in to an account.
#[test]
fn a_game_runs_on_when_steam_does_not_start() {
    let steam = Steam::start(Some(0));

    steam.run_callbacks();
    assert!(!steam.is_available());
    assert_eq!(steam.player_name(), None);
}
