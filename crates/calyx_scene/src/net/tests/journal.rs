//! What the log says about a session.

use crate::context::GameContext;
use crate::net::{LinkState, NetEvent};
use crate::test_support::{LogCapture, NetworkTestHarness};
use std::time::Duration;

/// Moves the clock of each of `games` by `seconds`, in steps of a frame.
fn pass(games: &mut [GameContext], seconds: f64) {
    const FRAME: f64 = 0.05;
    for _ in 0..(seconds / FRAME).round() as usize {
        for game in &mut *games {
            game.update_by(FRAME);
        }
        // The packets take a moment.
        std::thread::sleep(Duration::from_micros(200));
    }
}

fn events(game: &mut GameContext) -> Vec<NetEvent> {
    game.resources.network.take_events()
}

/// A host and `guests` that are in its session, with the lines of the log so far.
fn session(guests: usize) -> (NetworkTestHarness, LogCapture, Vec<String>) {
    let log = LogCapture::start();
    let mut session = NetworkTestHarness::new(guests);
    pass(&mut session.contexts, 1.0);
    for game in &mut session.contexts {
        assert!(game.resources.network.local_id().is_some());
        events(game);
    }
    let lines = log.take();
    (session, log, lines)
}

fn find<'a>(lines: &'a [String], text: &str) -> &'a str {
    let line = lines.iter().find(|line| line.contains(text));
    line.unwrap_or_else(|| panic!("nothing says {text:?}: {lines:#?}"))
}

/// No line has the id of a player, which over Steam is its account.
fn assert_no_ids(session: &NetworkTestHarness, lines: &[String]) {
    for game in &session.contexts {
        let id = game.resources.network.local_id().unwrap().to_string();
        let names = lines.iter().find(|line| line.contains(&id));
        assert_eq!(names, None);
    }
}

#[test]
fn both_logs_tell_how_a_guest_came_in() {
    let (session, _, lines) = session(1);
    let number = session.host().resources.network.session().unwrap();
    assert!((1000..10_000).contains(&number));
    assert_eq!(session.client(0).resources.network.session(), Some(number));

    find(&lines, &format!("Hosting session {number} at port "));
    find(&lines, "Joining, 0.00 s: looking for a host");
    find(&lines, "s: the connection to the host is open");
    let host = find(
        &lines,
        &format!("s after its connection: it is in session {number}"),
    );
    assert!(host.starts_with("Player 2, 0."), "{host}");
    let guest = find(&lines, &format!("s: in session {number} as Player 2"));
    // The clock of the host's log, to the millisecond.
    let clock = guest.split_once("clock reads ").unwrap().1;
    let format = "%Y-%m-%d %H:%M:%S%.3f";
    let clock = chrono::NaiveDateTime::parse_from_str(clock, format).unwrap();
    let ago = chrono::Local::now().naive_local() - clock;
    assert!((0..60).contains(&ago.num_seconds()), "{ago}");
    assert_no_ids(&session, &lines);
}

/// What the `lines` say about the last seconds of the connection to `peer`.
fn last_seconds<'a>(lines: &'a [String], peer: &str) -> Vec<&'a String> {
    let start = format!("{peer}, ");
    let is_one = |line: &&String| line.starts_with(&start) && line.contains(" s before: ");
    lines.iter().filter(is_one).collect()
}

#[test]
fn the_log_shows_whether_a_guest_that_is_gone_lost_packets_before() {
    let (mut session, log, _) = session(3);
    let id = |session: &NetworkTestHarness, guest: usize| {
        let network = &session.client(guest).resources.network;
        network.local_id().unwrap()
    };
    let (goes, falls_silent) = (id(&session, 1), id(&session, 2));
    pass(&mut session.contexts, 2.0);

    // The second drops the session, as when its player leaves or closes the game.
    session.client_mut(1).resources.network = Default::default();
    pass(&mut session.contexts[..2], 0.5);
    let left = NetEvent::PeerDisconnected { peer: goes };
    assert_eq!(events(session.host_mut()), [left]);
    assert_eq!(events(session.client_mut(0)), [left], "the first hears it");
    let lines = log.take();
    find(&lines, "Player 3 is gone after ");
    find(&lines, "Player 3 is no longer in the session");
    let before = last_seconds(&lines, "Player 3");
    assert!(before.last().unwrap().contains("loss 0 %"), "{before:#?}");

    // The third does nothing any more, as when its cable is pulled.
    pass(&mut session.contexts[..2], 14.0);
    assert_eq!(events(session.host_mut()), []);
    pass(&mut session.contexts[..2], 2.0);
    let lost = NetEvent::PeerDisconnected { peer: falls_silent };
    assert_eq!(events(session.host_mut()), [lost]);
    assert_eq!(events(session.client_mut(0)), [lost]);
    let lines = log.take();
    find(&lines, "Player 4 is losing packets: ping");
    find(&lines, "Player 4 is gone after ");
    find(&lines, "Player 4 is no longer in the session");
    let before = last_seconds(&lines, "Player 4");
    assert!(before.len() >= 15, "{before:#?}");
    let last = before.last().unwrap();
    assert!(last.starts_with("Player 4, 1 s before: "), "{last}");
    assert!(last.contains("loss 100 %"), "{last}");
    session.contexts.truncate(2);
    assert_no_ids(&session, &lines);
    for id in [goes, falls_silent] {
        assert!(!lines.iter().any(|line| line.contains(&id.to_string())));
    }
}

#[test]
fn a_guest_logs_once_that_its_host_is_gone() {
    for (leaves, says) in [(true, "terminated by server"), (false, "timed out")] {
        let (mut session, log, _) = session(1);
        pass(&mut session.contexts, 2.0);
        if leaves {
            session.host_mut().resources.network = Default::default();
        }
        pass(&mut session.contexts[1..], 17.0);
        assert_eq!(events(session.client_mut(0)), [NetEvent::Disconnected]);
        let lines = log.take();
        let over = find(&lines, "The connection to the host is over: ");
        assert!(over.ends_with(says), "{over}");
        assert!(!last_seconds(&lines, "The host").is_empty());
        // It goes on without filling the log.
        pass(&mut session.contexts[1..], 5.0);
        assert_eq!(log.take(), [""; 0]);
    }
}

#[test]
fn a_guest_that_finds_no_host_is_told_so() {
    let free = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let nobody = free.local_addr().unwrap();
    let (mut session, log, _) = session(1);
    let guest = &mut session.contexts[1..];
    guest[0].resources.network.leave();
    guest[0].resources.network.connect(nobody).unwrap();
    pass(guest, 17.0);
    assert_eq!(events(&mut guest[0]), [NetEvent::Disconnected]);
    let lines = log.take();
    find(&lines, "The connection to the host is over: ");
    let before = last_seconds(&lines, "The host");
    assert!(before.is_empty(), "it was never there: {before:?}");
}

#[test]
fn the_log_tells_how_the_connections_are() {
    let (mut session, log, _) = session(2);
    pass(&mut session.contexts, 10.0);
    let lines = log.take();
    for peer in ["Player 2", "Player 3", "The host"] {
        find(&lines, &format!("{peer}: ping "));
    }
    let host = &session.host().resources.network;
    let guest = &session.client(0).resources.network;
    let to_guest = host.link(guest.local_id().unwrap()).unwrap();
    assert!(to_guest.loss < LinkState::LOSSY, "{to_guest:?}");
    assert!(guest.link(host.local_id().unwrap()).is_some());
    let other = session.client(1).resources.network.local_id().unwrap();
    assert_eq!(guest.link(other), None, "guests are not connected");
    assert_eq!(guest.number_of(other), Some(3));
    assert_eq!(guest.number_of(host.local_id().unwrap()), Some(1));

    // A game that hangs looks like a bad connection to the others.
    session.client_mut(0).update_by(0.4);
    find(&log.take(), "This game stood still for 0.40 s");
    session.client_mut(0).resources.network.leave();
    session.client_mut(0).update_by(0.4);
    assert_eq!(log.take(), [""; 0], "alone it is nobody's business");
}
