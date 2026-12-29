//! What the log says about a session, and what the game is told of its end.

use crate::context::GameContext;
use crate::net::{Departure, LinkState, NetEvent};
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

#[test]
fn a_guest_that_goes_has_left_and_one_that_falls_silent_is_lost() {
    let (mut session, log, _) = session(3);
    let id = |session: &NetworkTestHarness, guest: usize| {
        let network = &session.client(guest).resources.network;
        network.local_id().unwrap()
    };
    let (goes, falls_silent) = (id(&session, 1), id(&session, 2));

    // The second drops the session, as when its player leaves or closes the game.
    session.client_mut(1).resources.network = Default::default();
    pass(&mut session.contexts[..2], 0.5);
    let left = NetEvent::PeerDisconnected {
        peer: goes,
        why: Departure::Left,
    };
    assert_eq!(events(session.host_mut()), [left]);
    assert_eq!(events(session.client_mut(0)), [left], "the first hears it");
    let lines = log.take();
    find(&lines, "Player 3 left: it said goodbye (Transport), after ");
    find(&lines, "The host says: Player 3 left");

    // The third does nothing any more, as when its cable is pulled.
    pass(&mut session.contexts[..2], 14.0);
    assert_eq!(events(session.host_mut()), []);
    pass(&mut session.contexts[..2], 2.0);
    let lost = NetEvent::PeerDisconnected {
        peer: falls_silent,
        why: Departure::Lost,
    };
    assert_eq!(events(session.host_mut()), [lost]);
    assert_eq!(events(session.client_mut(0)), [lost]);
    let lines = log.take();
    find(&lines, "Player 4 lost: nothing heard for 15.");
    find(&lines, "The host says: Player 4 lost");
    // It was news as soon as it was silent, and the seconds before are there.
    let silent = find(&lines, "Player 4 is silent: ping");
    assert!(silent.contains("heard 2.0"), "{silent}");
    let before = |line: &&String| line.starts_with("Player 4, ") && line.contains(" s before: ");
    let before: Vec<_> = lines.iter().filter(before).collect();
    assert!(before.len() >= 15, "{before:#?}");
    assert!(before.last().unwrap().contains(", 1 s before: "));
    session.contexts.truncate(2);
    assert_no_ids(&session, &lines);
    for id in [goes, falls_silent] {
        assert!(!lines.iter().any(|line| line.contains(&id.to_string())));
    }
}

#[test]
fn a_guest_knows_whether_its_host_left_or_is_lost() {
    for (leaves, why, says) in [
        (true, Departure::Left, "The host left: it said that"),
        (false, Departure::Lost, "The host lost: nothing heard for 1"),
    ] {
        let (mut session, log, _) = session(1);
        if leaves {
            session.host_mut().resources.network = Default::default();
        }
        pass(&mut session.contexts[1..], 17.0);
        let guest = session.client_mut(0);
        assert_eq!(events(guest), [NetEvent::Disconnected { why }]);
        let lines = log.take();
        find(&lines, says);
        assert_eq!(!leaves, lines.iter().any(|l| l.contains(" s before: ")));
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
    let why = Departure::Lost;
    assert_eq!(events(&mut guest[0]), [NetEvent::Disconnected { why }]);
    let lines = log.take();
    find(&lines, "The host lost: it did not answer (");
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
    assert!(to_guest.silent < LinkState::SILENT, "{to_guest:?}");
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
