use super::*;

fn good() -> PeerNumbers {
    PeerNumbers {
        number: 2,
        name: "Violet".into(),
        link: Some(LinkState {
            ping: 0.048,
            loss: 0.0,
            received: 6000.0,
            sent: 11_200.0,
            silent: 0.03,
            quality: None,
        }),
        is_host: false,
        is_from_host: false,
        behind: Some(0.12),
        remark: Some(Remark {
            text: "yes".into(),
            is_bad: false,
        }),
        is_gone: false,
    }
}

fn session() -> Option<SessionNumbers> {
    Some(SessionNumbers {
        is_host: true,
        is_over_steam: true,
        number: Some(4711),
        is_over: false,
    })
}

fn shown(peer: &PeerNumbers) -> [String; 7] {
    peer.cells().map(|cell| cell.shown())
}

#[test]
fn a_good_connection_has_no_sign() {
    let peer = good();
    assert_eq!(
        shown(&peer),
        [
            "Violet",
            "48 ms",
            "0 %",
            "6 / 11 kB/s",
            "0.03 s ago",
            "0.1 s",
            "yes"
        ]
    );
    assert!(peer.cells().iter().all(|cell| !cell.is_bad));
}

#[test]
fn what_is_past_a_limit_of_the_log_has_a_sign() {
    let peer = PeerNumbers {
        link: Some(LinkState {
            ping: 0.31,
            loss: 0.07,
            silent: 2.4,
            ..good().link.unwrap()
        }),
        behind: Some(0.44),
        remark: Some(Remark {
            text: "2 enemies".into(),
            is_bad: true,
        }),
        ..good()
    };
    assert_eq!(
        shown(&peer),
        [
            "Violet",
            "310 ms !",
            "7 % !",
            "6 / 11 kB/s",
            "2.40 s ago !",
            "0.4 s",
            "2 enemies !"
        ]
    );
    // Right at the limits it is still as the log has it.
    let limits = LinkState {
        ping: LinkState::SLOW,
        loss: LinkState::LOSSY,
        silent: LinkState::SILENT,
        ..good().link.unwrap()
    };
    let link = Some(limits);
    let peer = PeerNumbers { link, ..good() };
    assert!(peer.cells().iter().all(|cell| !cell.is_bad));
}

#[test]
fn what_nobody_knows_is_not_made_up() {
    let peer = PeerNumbers {
        link: None,
        behind: None,
        remark: None,
        ..good()
    };
    assert_eq!(shown(&peer), ["Violet", "-", "-", "-", "-", "-", "-"]);
}

#[test]
fn a_peer_that_left_is_gone() {
    let peer = PeerNumbers {
        is_gone: true,
        ..good()
    };
    assert_eq!(shown(&peer), ["Violet", "gone !", "", "", "", "", ""]);
}

#[test]
fn the_title_says_which_session_it_is() {
    let title = |session| {
        let peers = vec![good()];
        Numbers { session, peers }.title()
    };
    assert_eq!(title(session()), "Host over Steam, session 4711");
    let guest = SessionNumbers {
        is_host: false,
        is_over_steam: false,
        number: None,
        is_over: false,
    };
    assert_eq!(title(Some(guest)), "Guest at an address");
    let lost = SessionNumbers {
        number: Some(4711),
        is_over: true,
        ..guest
    };
    let expected = "Guest at an address, session 4711, connection over";
    assert_eq!(title(Some(lost)), expected);
    assert_eq!(title(None), "No session");
}

#[test]
fn only_a_session_without_others_says_that_nobody_is_there() {
    let instead = |session, peers| Numbers { session, peers }.instead();
    assert_eq!(instead(session(), vec![]), Some("Nobody else is here"));
    assert_eq!(instead(session(), vec![good()]), None);
    assert_eq!(instead(None, vec![]), None);
}

/// The log is sent around, so it has no names.
#[test]
fn the_log_gets_all_numbers_and_no_names() {
    let unknown = PeerNumbers {
        number: 3,
        link: None,
        behind: None,
        remark: None,
        ..good()
    };
    let gone = PeerNumbers {
        number: 4,
        is_gone: true,
        ..good()
    };
    let from_host = PeerNumbers {
        number: 5,
        is_from_host: true,
        behind: None,
        remark: None,
        ..good()
    };
    let numbers = Numbers {
        session: session(),
        peers: vec![good(), unknown, gone, from_host],
    };
    assert_eq!(
        numbers.lines("Agrees"),
        [
            "Host over Steam, session 4711",
            "Player 2: ping 48 ms, loss 0 %, in 6.0 kB/s, out 11.2 kB/s, heard 0.03 s ago, \
             shown 0.12 s behind, agrees: yes",
            "Player 3: only the host knows how it is",
            "Player 4: gone",
            "Player 5 for the host: ping 48 ms, loss 0 %, in 6.0 kB/s, out 11.2 kB/s, heard \
             0.03 s ago",
        ]
    );
    let without = &numbers.lines("")[1];
    assert!(without.ends_with(", shown 0.12 s behind"), "{without}");
    assert_eq!(Numbers::default().lines("Agrees"), ["No session"]);
}
