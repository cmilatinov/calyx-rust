use super::*;
use crate::component;
use crate::component::HookTarget;
use crate::component::{ComponentEventContext, ComponentID, ComponentUpdate};
use crate::input::Input;
use crate::resource::Resources;
use crate::runtime::player::game::PlayerGame;
use crate::test_support::test_game_context;
use calyx_project::package::PackageManifest;
use calyx_remote_protocol::{DiscoveryInfo, ResponseEnvelope, ResponsePayload};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// Counts its updates, and the ones in which W was down.
#[component(uuid = "5f0c2a52-6f0e-4c55-9a35-0d7c1f0c6f11", hooks(Update))]
#[derive(Default)]
struct UpdateCounter {
    updates: u32,
    updates_with_w: u32,
}

impl ComponentUpdate for UpdateCounter {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        _resources: &mut Resources,
        input: &Input,
    ) {
        let w = input.action("w").pressed();
        let _ = this.write(ctx.scene, |counter| {
            counter.updates += 1;
            counter.updates_with_w += u32::from(w);
        });
    }
}

/// A player running a scene with a "Counter" object, without a window, and a
/// client connected to its server.
struct Player {
    game: PlayerGame,
    ctx: Context,
    directory: PathBuf,
    stream: TcpStream,
    responses: BufReader<TcpStream>,
    next_id: u64,
    closed: bool,
}

impl Player {
    fn new() -> Self {
        let mut game = test_game_context();
        let mut actions = crate::input::ActionMap::new();
        actions.bind_action("w", crate::input::InputBinding::Key(egui::Key::W));
        game.resources.input.set_action_map(actions);
        let scene = game.scenes.current_scene_mut();
        let id = ComponentID {
            name: "Counter".into(),
            ..Default::default()
        };
        let counter = scene.create(Some(id), None);
        scene.add_component(counter, UpdateCounter::default());
        scene.start();

        let directory =
            std::env::temp_dir().join(format!("calyx-player-remote-{}", uuid::Uuid::new_v4()));
        let config = RemoteConfig {
            port: 0,
            discovery_path: RemoteHost::Player.discovery_path(&directory),
        };
        let remote = PlayerRemote::start(config, directory.clone()).expect("the server starts");
        let discovery = std::fs::read_to_string(RemoteHost::Player.discovery_path(&directory));
        let discovery: DiscoveryInfo = serde_json::from_str(&discovery.unwrap()).unwrap();
        let stream = TcpStream::connect(("127.0.0.1", discovery.port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_millis(5)))
            .unwrap();
        Self {
            game: PlayerGame::new(game, Some(remote)),
            ctx: Context::default(),
            directory,
            responses: BufReader::new(stream.try_clone().unwrap()),
            stream,
            next_id: 1,
            closed: false,
        }
    }

    /// Runs one frame, as the window does.
    fn frame(&mut self) {
        let mut raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        };
        self.game.inject_input(&mut raw);
        let output = self.ctx.clone().run(raw, |ctx| {
            self.game.update(ctx, egui::TextureId::default());
        });
        let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
        self.closed |= commands.contains(&egui::ViewportCommand::Close);
    }

    fn send(&mut self, mut request: Value) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        request["id"] = id.into();
        writeln!(self.stream, "{request}").unwrap();
        id
    }

    /// Runs frames until the next response arrives.
    fn response(&mut self) -> ResponseEnvelope {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut line = String::new();
        while !line.ends_with('\n') {
            assert!(Instant::now() < deadline, "no response arrived");
            self.frame();
            // A read that times out keeps what it has read in `line`.
            let _ = self.responses.read_line(&mut line);
        }
        serde_json::from_str(&line).unwrap()
    }

    fn request(&mut self, request: Value) -> ResponsePayload {
        let id = self.send(request);
        let response = self.response();
        assert_eq!(response.id, id);
        response.payload
    }

    fn ok(&mut self, request: Value) -> Value {
        match self.request(request.clone()) {
            ResponsePayload::Ok { data } => data,
            error => panic!("{request} failed: {error:?}"),
        }
    }

    fn error(&mut self, request: Value) -> (ErrorKind, String) {
        match self.request(request.clone()) {
            ResponsePayload::Error { kind, message } => (kind, message),
            ok => panic!("{request} should fail: {ok:?}"),
        }
    }

    /// The counter's state, read through the protocol.
    fn counter(&mut self) -> UpdateCounter {
        let get =
            json!({"cmd": "get_component", "object": "Counter", "component": "UpdateCounter"});
        serde_json::from_value(self.ok(get)).unwrap()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

#[test]
fn the_player_reports_its_game() {
    let mut player = Player::new();

    assert_eq!(player.ok(json!({"cmd": "ping"})), Value::Null);
    let info: InfoResponse = serde_json::from_value(player.ok(json!({"cmd": "info"}))).unwrap();
    assert!(info.is_simulating && info.assemblies_loaded);
    assert_eq!(info.project_path, player.directory.display().to_string());
    assert!(!RemoteHost::Editor
        .discovery_path(&player.directory)
        .exists());

    let objects = player.ok(json!({"cmd": "list_objects"}));
    let objects = objects["objects"].as_array().unwrap();
    let listed = objects.iter().find(|object| object["name"] == "Counter");
    let counter = player.ok(json!({"cmd": "get_object", "object": "Counter"}));
    assert_eq!(listed.unwrap()["id"], counter["id"]);
    let components = counter["components"].as_array().unwrap();
    let is_counter = |name: &Value| name.as_str().unwrap().ends_with("::UpdateCounter");
    assert!(components.iter().any(is_counter), "{components:?}");

    let (kind, _) = player.error(json!({"cmd": "get_object", "object": "Nowhere"}));
    assert_eq!(kind, ErrorKind::NotFound);
}

#[test]
fn a_paused_player_holds_still_until_it_plays_or_steps() {
    let mut player = Player::new();
    player.ok(json!({"cmd": "wait_frames", "frames": 3}));
    assert!(
        player.counter().updates >= 3,
        "it runs without being asked to"
    );

    player.ok(json!({"cmd": "pause"}));
    let paused = player.counter().updates;
    let time = player.game.context().resources.time.time();
    player.ok(json!({"cmd": "wait_frames", "frames": 5}));
    assert_eq!(player.counter().updates, paused);
    assert_eq!(player.game.context().resources.time.time(), time);
    assert_eq!(player.ok(json!({"cmd": "info"}))["is_simulating"], false);

    player.ok(json!({"cmd": "step_frames", "frames": 4}));
    assert_eq!(player.counter().updates, paused + 4);
    player.ok(json!({"cmd": "step_frames", "frames": 1}));
    assert_eq!(player.counter().updates, paused + 5);

    player.ok(json!({"cmd": "play"}));
    player.ok(json!({"cmd": "wait_frames", "frames": 3}));
    assert!(player.counter().updates > paused + 5);
}

#[test]
fn a_running_player_pauses_after_a_step() {
    let mut player = Player::new();
    player.ok(json!({"cmd": "step_frames", "frames": 2}));
    let stepped = player.counter().updates;
    player.ok(json!({"cmd": "wait_frames", "frames": 3}));
    assert_eq!(player.counter().updates, stepped);

    let (kind, _) = player.error(json!({"cmd": "step_frames", "frames": 0}));
    assert_eq!(kind, ErrorKind::BadRequest);
}

#[test]
fn a_pause_cancels_a_step_and_a_lost_client_pauses_it() {
    let mut player = Player::new();
    let step = player.send(json!({"cmd": "step_frames", "frames": 100_000}));
    let pause = player.send(json!({"cmd": "pause"}));
    let cancelled = player.response();
    assert_eq!(cancelled.id, step);
    let ResponsePayload::Error { kind, .. } = cancelled.payload else {
        panic!("the step was cancelled: {cancelled:?}");
    };
    assert_eq!(kind, ErrorKind::Cancelled);
    assert_eq!(player.response().id, pause);

    // Another client steps and leaves before the step ends.
    let port = player.stream.peer_addr().unwrap().port();
    let mut other = TcpStream::connect(("127.0.0.1", port)).unwrap();
    writeln!(other, r#"{{"id":1,"cmd":"step_frames","frames":100000}}"#).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while player.ok(json!({"cmd": "info"}))["is_simulating"] == false {
        assert!(Instant::now() < deadline, "the other client's step started");
    }
    drop(other);
    while player.ok(json!({"cmd": "info"}))["is_simulating"] == true {
        assert!(Instant::now() < deadline, "the lost client's step paused");
    }
}

#[test]
fn scripted_input_reaches_the_game() {
    let mut player = Player::new();
    let press = json!([{"type": "key_press", "key": "W", "hold_frames": 7}]);
    player.ok(json!({"cmd": "inject_input", "events": press}));
    assert_eq!(player.counter().updates_with_w, 7);

    let center = json!([{"type": "pointer_move", "x": 0.5, "y": 0.5, "space": "game"}]);
    player.ok(json!({"cmd": "inject_input", "events": center}));
    let info = player.ok(json!({"cmd": "info"}));
    assert_eq!(info["input_debug"]["pointer_pos"], json!([400.0, 300.0]));

    let viewport = json!([{"type": "pointer_move", "x": 0.5, "y": 0.5, "space": "viewport"}]);
    let (kind, _) = player.error(json!({"cmd": "inject_input", "events": viewport}));
    assert_eq!(kind, ErrorKind::Unsupported);
}

#[test]
fn a_shutdown_closes_the_window() {
    let mut player = Player::new();
    player.ok(json!({"cmd": "ping"}));
    assert!(!player.closed);
    player.ok(json!({"cmd": "shutdown"}));
    assert!(player.closed);
}

#[test]
fn editor_commands_are_refused_by_name() {
    let mut player = Player::new();
    let before = player.ok(json!({"cmd": "list_objects"}));
    for request in [
        json!({"cmd": "stop"}),
        json!({"cmd": "load_scene", "path": "a.cxscene"}),
        json!({"cmd": "create_object", "name": "New"}),
        json!({"cmd": "delete_object", "object": "Counter"}),
        json!({"cmd": "set_component", "object": "Counter", "component": "UpdateCounter", "value": {}}),
        json!({"cmd": "focus_game", "grab": true}),
        json!({"cmd": "screenshot", "target": "game", "path": "a.png"}),
    ] {
        let (kind, message) = player.error(request.clone());
        assert_eq!(kind, ErrorKind::Unsupported, "{request}");
        let name = request["cmd"].as_str().unwrap();
        let expected = format!("the player does not support {name}");
        assert!(message.starts_with(&expected), "{message}");
    }
    assert_eq!(player.ok(json!({"cmd": "list_objects"})), before);

    let (kind, message) = player.error(json!({"cmd": "play", "scene": "a.cxscene"}));
    assert_eq!(kind, ErrorKind::Unsupported);
    assert!(message.contains("CALYX_SCENE"), "{message}");
}

#[test]
fn only_a_release_package_refuses_remote_control() {
    let directory =
        std::env::temp_dir().join(format!("calyx-player-package-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&directory).unwrap();
    for (build, allowed) in [(BuildKind::Release, false), (BuildKind::Debug, true)] {
        PackageManifest { build }.save(&directory).unwrap();
        let manifest = PackageManifest::load(&directory).unwrap();
        assert_eq!(allows_remote_control(Some(manifest.build)), allowed);
    }
    assert!(allows_remote_control(None), "a player outside a package");
    std::fs::remove_dir_all(directory).unwrap();
}
