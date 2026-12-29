use super::*;
use crate::input::{ActionMap, InputBinding};
use crate::net::ComponentNetworkObject;
use crate::test_support::{HeadlessSceneRunner, LogCapture, SceneBuilder};
use crate::ui::{PaintCommand, UiInput, UiPoint, UiSize};
use egui::{Key, Modifiers};
use std::time::Duration;

/// Several peers with the view in their scenes: the host, then the clients.
struct Peers(Vec<HeadlessSceneRunner>);

fn player() -> HeadlessSceneRunner {
    let mut builder = SceneBuilder::new(crate::test_support::test_registries());
    let object = builder.spawn("session");
    let remarks = "Agrees".into();
    let view = ComponentNetworkView {
        remarks,
        ..Default::default()
    };
    builder.add_component(object, view);
    let mut player = HeadlessSceneRunner::from_scene(builder.finish());
    let mut actions = ActionMap::new();
    actions.bind_action(SHOWS, InputBinding::Key(Key::F2));
    let marks = InputBinding::key_combo(Key::F2, Modifiers::SHIFT);
    actions.bind_action(MARKS, marks);
    player.resources_mut().input.set_action_map(actions);
    player
}

impl Peers {
    fn new(clients: usize) -> Self {
        let mut host = player();
        let network = &mut host.resources_mut().network;
        network.host("127.0.0.1:0".parse().unwrap()).unwrap();
        let mut peers = Self(vec![host]);
        for _ in 0..clients {
            peers.join();
        }
        peers
    }

    /// One more client, once everybody knows it.
    fn join(&mut self) {
        let address = self.0[0].resources().network.host_addr().unwrap();
        let mut client = player();
        client.resources_mut().network.connect(address).unwrap();
        self.0.push(client);
        let all = self.0.len() - 1;
        self.until("everybody is there", |peers| {
            let mut peers = peers.0.iter();
            peers.all(|peer| peer.resources().network.peers().len() == all)
        });
    }

    fn step(&mut self) {
        for peer in &mut self.0 {
            peer.step();
            peer.update_network();
        }
        std::thread::sleep(Duration::from_millis(1));
    }

    fn play(&mut self, seconds: f32) {
        for _ in 0..(seconds * 60.0).round() as usize {
            self.step();
        }
    }

    fn until(&mut self, what: &str, is_so: impl Fn(&Self) -> bool) {
        for _ in 0..600 {
            if is_so(self) {
                return;
            }
            self.step();
        }
        panic!("it never happens that {what}");
    }

    fn view<R>(&mut self, who: usize, look: impl FnOnce(&mut ComponentNetworkView) -> R) -> R {
        let scene = self.0[who].scene_mut();
        let object = scene.objects_with::<ComponentNetworkView>().next();
        scene.write_component(object.unwrap(), look).unwrap()
    }

    fn id(&self, who: usize) -> ClientId {
        self.0[who].resources().network.local_id().unwrap()
    }

    fn press(&mut self, who: usize, modifiers: Modifiers) {
        self.0[who].set_modifiers(modifiers);
        self.0[who].press_key(Key::F2);
        self.step();
        self.0[who].release_key(Key::F2);
        self.0[who].set_modifiers(Modifiers::NONE);
        self.step();
    }

    /// The same object in every scene, which `owner_id` moves.
    fn object_of(&mut self, owner_id: ClientId) -> Vec<GameObject> {
        let peers = self.0.iter_mut().map(|peer| {
            let scene = peer.scene_mut();
            let object = scene.create(None, None);
            scene.add_component(object, ComponentNetworkObject { id: 7, owner_id });
            scene.add_component(object, ComponentNetworkTransform::default());
            object
        });
        peers.collect()
    }

    /// The rows of the players in the view of `who`.
    fn rows(&mut self, who: usize) -> Vec<Vec<String>> {
        let shown = self.view(who, |view| view.shown());
        let rows = shown.into_iter().skip_while(|row| row[0] != "Player");
        rows.skip(1).collect()
    }

    /// What the player `who` reads, from the top to the bottom.
    fn painted(&self, who: usize, (width, height): (f32, f32)) -> Vec<PaintCommand> {
        let viewport = UiRect::from_min_size(UiPoint::new(0.0, 0.0), UiSize::new(width, height));
        let mut hud = crate::scene::SceneHud::default();
        let frame = hud.frame(self.0[who].scene(), viewport, UiInput::default());
        frame.map_or(Vec::new(), |frame| frame.paint_commands)
    }

    fn read(&self, who: usize) -> Vec<String> {
        let painted = self.painted(who, (1280.0, 720.0)).into_iter();
        let texts = painted.filter_map(|command| match command {
            PaintCommand::Text(text) => Some(text.text),
            _ => None,
        });
        texts.collect()
    }
}

#[test]
fn the_key_opens_and_closes_it() {
    let mut peers = Peers::new(1);
    assert!(peers.read(0).is_empty(), "it is closed at first");
    peers.press(0, Modifiers::NONE);
    let session = peers.0[0].resources().network.session().unwrap();
    let read = peers.read(0);
    assert_eq!(read[0], format!("Host at an address, session {session}"));
    let titles = [
        "Player", "Ping", "Loss", "In / out", "Heard", "Behind", "Agrees",
    ];
    assert_eq!(read[1..8], titles);
    assert_eq!(read[8], "Player 2");
    assert!(read[9].ends_with(" ms"), "{read:?}");
    peers.press(0, Modifiers::NONE);
    assert!(peers.read(0).is_empty());
}

#[test]
fn a_player_without_a_session_reads_that() {
    let mut peers = Peers(vec![player()]);
    peers.press(0, Modifiers::NONE);
    assert_eq!(peers.read(0), ["No session"]);
}

#[test]
fn a_host_without_guests_reads_that() {
    let mut peers = Peers::new(0);
    peers.press(0, Modifiers::NONE);
    assert_eq!(peers.read(0).last().unwrap(), "Nobody else is here");
}

#[test]
fn what_the_game_says_is_in_its_own_column() {
    let mut peers = Peers::new(1);
    let guest = peers.id(1);
    let remark = Remark {
        text: "2 enemies".into(),
        is_bad: true,
    };
    let object = peers.0[0].scene_mut().create(None, None);
    peers.view(0, |view| {
        view.introduce(guest, "Violet", object);
        view.remark(guest, remark);
        view.show(true);
    });
    peers.play(0.6);
    let row = peers.rows(0).remove(0);
    assert_eq!((&*row[0], &*row[6]), ("Violet", "2 enemies !"));
    // Without a name for the column there is none.
    peers.view(0, |view| view.remarks.clear());
    peers.step();
    assert_eq!(peers.rows(0)[0].len(), 6);
}

#[test]
fn a_guest_that_opens_it_learns_from_the_host_how_the_others_are() {
    let mut peers = Peers::new(2);
    let ids = [peers.id(0), peers.id(1), peers.id(2)];
    let watched = |peers: &mut Peers| {
        let clients = [ids[1], ids[2]];
        peers.view(0, |view| clients.map(|client| view.is_watched_by(client)))
    };
    peers.view(0, |view| {
        let text = "3 enemies".into();
        view.remark(ids[2], Remark { text, is_bad: true });
    });
    peers.play(1.5);
    assert_eq!(watched(&mut peers), [false; 2], "nobody looks");

    peers.view(1, |view| view.show(true));
    peers.play(1.0);
    assert_eq!(watched(&mut peers), [true, false]);
    let rows = peers.rows(1);
    assert_eq!((&*rows[0][0], &*rows[1][0]), ("Player 1", "Player 3"));
    assert!(rows[1][1].contains(" ms"), "{rows:?}");
    assert_eq!(rows[1][6], "3 enemies !");
    assert_eq!(rows[0][6], "-", "the guest itself said nothing");

    // The host sends no more, and what it said before does not stay.
    peers.view(1, |view| view.show(false));
    peers.play(0.5);
    assert_eq!(watched(&mut peers), [false; 2]);
    let is_known = |view: &mut ComponentNetworkView| !view.state.reports.is_empty();
    peers.play(REPORT_COUNTS + 0.1);
    assert!(!peers.view(1, is_known));
}

#[test]
fn a_guest_that_comes_back_still_watches() {
    let mut peers = Peers::new(2);
    let address = peers.0[0].resources().network.host_addr().unwrap();
    peers.view(1, |view| view.show(true));
    peers.play(1.0);
    let network = &mut peers.0[1].resources_mut().network;
    network.leave();
    network.connect(address).unwrap();
    peers.until("it is back", |peers| {
        peers.0[1].resources().network.peers().len() == 2
    });
    peers.play(1.0);
    let rows = peers.rows(1);
    assert!(rows[1][1].contains(" ms"), "{rows:?}");
}

#[test]
fn who_left_is_gone_for_a_while() {
    let mut peers = Peers::new(2);
    peers.view(0, |view| view.show(true));
    peers.play(0.6);
    peers.0.remove(1);
    peers.until("the host knows", |peers| {
        peers.0[0].resources().network.peers().len() == 1
    });
    peers.play(0.6);
    let rows = peers.rows(0);
    assert_eq!((&*rows[0][0], &*rows[1][0]), ("Player 3", "Player 2"));
    assert_eq!(rows[1][1], "gone !");
    peers.play(GONE_SHOWS);
    assert_eq!(peers.rows(0).len(), 1);
}

/// The game gives the names, and two peers may have the same.
#[test]
fn who_left_is_gone_although_another_has_its_name() {
    let mut peers = Peers::new(2);
    let object = peers.object_of(peers.id(0))[0];
    let introduce = |peers: &mut Peers| {
        for guest in peers.0[0].resources().network.peers() {
            peers.view(0, |view| view.introduce(guest, "Violet", object));
        }
    };
    introduce(&mut peers);
    peers.view(0, |view| view.show(true));
    peers.play(0.6);
    peers.0.remove(1);
    peers.until("the host knows", |peers| {
        peers.0[0].resources().network.peers().len() == 1
    });
    peers.play(0.6);
    let gone = |peers: &mut Peers| {
        let rows = peers.rows(0).into_iter();
        rows.map(|row| (row[0].clone(), row[1] == "gone !"))
            .collect::<Vec<_>>()
    };
    let violet = |is_gone| ("Violet".to_string(), is_gone);
    assert_eq!(gone(&mut peers), [violet(false), violet(true)]);

    peers.join();
    introduce(&mut peers);
    peers.play(0.6);
    assert_eq!(
        gone(&mut peers),
        [violet(false), violet(false)],
        "it is back"
    );
}

/// The game may leave the session only later, and that is when a player marks the moment.
#[test]
fn a_mark_says_that_the_connection_is_over() {
    let log = LogCapture::start();
    let mut peers = Peers::new(1);
    peers.play(0.5);
    peers.0[0].resources_mut().network.leave();
    peers.until("the guest knows", |peers| {
        !peers.0[1].resources().network.is_connected()
    });
    log.take();
    peers.press(1, Modifiers::SHIFT);
    let lines = log.take();
    let has = |end: &str| lines.iter().any(|line| line.ends_with(end));
    assert!(has(", connection over"), "{lines:#?}");
    assert!(has("Player 1: the connection to it is over"), "{lines:#?}");
}

#[test]
fn it_shows_how_late_a_peer_is_seen() {
    let mut peers = Peers::new(1);
    let (host, guest) = (peers.id(0), peers.id(1));
    let objects = peers.object_of(host);
    peers.view(0, |view| view.introduce(guest, "Violet", objects[0]));
    peers.view(1, |view| view.introduce(host, "Ember", objects[1]));
    for who in 0..2 {
        peers.view(who, |view| view.show(true));
    }
    peers.play(1.5);
    let behind = |peers: &mut Peers, who| {
        let state = peers.view(who, |view| view.state.numbers.peers[0].clone());
        (state.behind, state.link.unwrap().ping)
    };
    let (seen, ping) = behind(&mut peers, 1);
    let expected = 0.1 + ping / 2.0;
    assert!((seen.unwrap() - expected).abs() < 0.03, "{seen:?} {ping}");
    assert_eq!(behind(&mut peers, 0).0, None, "that object is its own");
}

/// What a guest sends takes the way to the host and the one from there.
#[test]
fn another_guest_is_seen_over_the_host() {
    let log = LogCapture::start();
    let mut peers = Peers::new(2);
    let other = peers.id(2);
    let object = peers.object_of(other)[1];
    peers.play(1.5);
    let link = LinkState {
        ping: 0.8,
        ..terrible().link.unwrap()
    };
    // The host is not asked, so nothing else takes the place of that.
    peers.view(1, |view| {
        view.introduce(other, "Azure", object);
        let remark = None;
        view.state.reports.insert(other, Report { link, remark });
        view.state.reports_count = REPORT_COUNTS;
    });
    log.take();
    peers.press(1, Modifiers::SHIFT);
    let numbers = peers.view(1, |view| view.state.numbers.peers.clone());
    let own = numbers[0].link.unwrap().ping;
    let expected = 0.1 + (own + 0.8) / 2.0;
    let behind = numbers[1].behind.unwrap();
    assert!((behind - expected).abs() < 0.03, "{behind} {own}");
    let lines = log.take();
    let has = |text: &str| lines.iter().any(|line| line.starts_with(text));
    assert!(has("Player 1: ping "), "{lines:#?}");
    assert!(has("Player 3 for the host: ping 800 ms, "), "{lines:#?}");
}

/// The lines of a mark in a log, without what comes after them.
fn marks(lines: &[String]) -> Vec<&str> {
    let is_mark = |line: &&str| line.starts_with("Marked by");
    lines.iter().map(String::as_str).filter(is_mark).collect()
}

#[test]
fn a_mark_is_only_in_the_log_of_who_made_it() {
    let log = LogCapture::start();
    let mut peers = Peers::new(2);
    peers.play(0.5);
    // The guests know only their own connection, and the host those of both.
    for (who, connections) in [(1, 1), (0, 2)] {
        log.take();
        peers.press(who, Modifiers::SHIFT);
        peers.play(0.5);
        // They all write into the log of this test.
        let lines = log.take();
        assert_eq!(marks(&lines), ["Marked by the player"]);
        let numbers = lines.iter().filter(|line| line.contains(": ping "));
        assert_eq!(numbers.count(), connections, "{lines:#?}");
        let read: Vec<_> = (0..3).map(|who| peers.read(who)).collect();
        let mut expected = vec![vec![]; 3];
        expected[who] = vec!["Marked".to_string()];
        assert_eq!(read, expected);
        peers.play(MARKED_SHOWS);
        assert!(peers.read(who).is_empty());
    }
    let count: Vec<_> = (0..3)
        .map(|who| peers.view(who, |view| view.marks()))
        .collect();
    assert_eq!(count, [1, 1, 0]);
    assert!((0..3).all(|who| !peers.view(who, |view| view.is_open())));
}

#[test]
fn a_key_that_is_hit_again_and_again_marks_once() {
    let log = LogCapture::start();
    let mut peers = Peers(vec![player()]);
    for _ in 0..5 {
        peers.press(0, Modifiers::SHIFT);
    }
    assert_eq!(marks(&log.take()), ["Marked by the player"]);
    peers.play(MARKS_APART);
    peers.press(0, Modifiers::SHIFT);
    assert_eq!(log.take(), ["Marked by the player", "No session"]);
}

/// A connection than which hardly any is worse, so that every text is long.
fn terrible() -> PeerNumbers {
    PeerNumbers {
        number: 4,
        name: "Mustard".into(),
        link: Some(LinkState {
            ping: 1.234,
            loss: 1.0,
            received: 999_000.0,
            sent: 999_000.0,
            silent: 14.99,
            quality: None,
        }),
        is_from_host: true,
        behind: Some(14.9),
        remark: Some(Remark {
            text: "12 enemies".into(),
            is_bad: true,
        }),
        is_host: false,
        is_gone: false,
    }
}

#[test]
fn every_text_fits_into_its_column() {
    let ui = crate::ui::standalone_ui_context();
    let own = ("Agrees", REMARK_WIDTH);
    let columns = COLUMNS.into_iter().chain([own]);
    for ((title, width), cell) in columns.zip(terrible().cells()) {
        for text in [title, &cell.shown()] {
            let takes = ui.measure_text(UiFont::Regular, 20.0, text).width;
            assert!(takes <= width * 20.0, "{text}: {}", takes / 20.0);
        }
    }
}

#[test]
fn it_fits_into_every_window() {
    let mut peers = Peers::new(1);
    peers.view(0, |view| {
        view.show(true);
        view.state.numbers.peers = vec![terrible()];
        view.state.waits = 1000.0;
    });
    for size in [
        (320.0, 240.0),
        (640.0, 360.0),
        (1280.0, 720.0),
        (3440.0, 1440.0),
    ] {
        let painted = peers.painted(0, size);
        assert!(!painted.is_empty());
        for command in painted {
            if let PaintCommand::FillRect { rect, .. } = command {
                assert!(
                    rect.max.x <= size.0 && rect.max.y <= size.1,
                    "{rect:?} {size:?}"
                );
            }
        }
    }
}
