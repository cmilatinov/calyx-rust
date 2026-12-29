use super::*;
use crate::component;
use crate::component::HookTarget;
use crate::component::{ComponentCamera, ComponentHud, ComponentReadContext};
use crate::component::{ComponentEventContext, ComponentID, ComponentUpdate};
use crate::context::GameContext;
use crate::input::{release_buttons_without_focus, Input};
use crate::profiler;
use crate::profiler::CAPTURE;
use crate::resource::Resources;
use crate::runtime::player::game::PlayerGame;
use crate::runtime::player::headless::HeadlessPlayer;
use crate::runtime::player::overlay::{ProfilerOverlay, RenderFacts};
use crate::runtime::player::switches::ViewEffect;
use crate::test_support::{test_game_context, TestAssets};
use crate::ui::{button, Element, StylePatch, UiColor, UiContext, UiLength, UiRect};
use calyx_project::package::PackageManifest;
use calyx_remote_protocol::{DiscoveryInfo, ResponseEnvelope, ResponsePayload};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::{LockResult, MutexGuard};
use std::time::{Duration, Instant};

/// Counts its updates, and the ones in which W was down.
#[component(uuid = "5f0c2a52-6f0e-4c55-9a35-0d7c1f0c6f11", hooks(Update))]
#[derive(Default)]
pub(in crate::runtime::player) struct UpdateCounter {
    pub updates: u32,
    pub updates_with_w: u32,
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

fn shown_text(shape: &egui::epaint::ClippedShape) -> Option<(String, egui::Pos2)> {
    match &shape.shape {
        egui::Shape::Text(text) if !text.galley.is_empty() => {
            Some((text.galley.text().to_owned(), text.pos))
        }
        _ => None,
    }
}

/// What runs a player's frames.
enum Host {
    /// Runs one after another, as the window does.
    Window {
        game: PlayerGame,
        ctx: Context,
    },
    Headless(HeadlessPlayer),
}

/// A player running a scene with a "Counter" object, without a window, and a
/// client connected to its server.
pub(in crate::runtime::player) struct Player {
    host: Host,
    /// What a window shows over its game.
    overlay: Option<ProfilerOverlay>,
    pub directory: PathBuf,
    stream: TcpStream,
    responses: BufReader<TcpStream>,
    next_id: u64,
    pub closed: bool,
    /// The mouse cursor the last frame of a window shows.
    pub cursor: egui::CursorIcon,
    /// The texts the last frame of a window shows, and where each starts.
    pub texts: Vec<(String, egui::Pos2)>,
    /// The size of the window, in points.
    pub window: egui::Vec2,
    /// The effects that the scene of a window has active, by id and name.
    pub effects: Vec<(uuid::Uuid, &'static str)>,
    /// Input for the next frame of a window, besides what clients sent.
    pub events: Vec<egui::Event>,
    /// Held by a player whose frames the profiler counts.
    profiled: Option<LockResult<MutexGuard<'static, ()>>>,
}

impl Player {
    pub fn new() -> Self {
        Self::with_game(test_game_context())
    }

    /// A player in a window whose frames the profiler counts. No other test
    /// uses the profiler while it runs.
    fn profiled() -> Self {
        Self::new().with_profiler()
    }

    /// Lets the profiler count the frames, while no other test uses it.
    pub fn with_profiler(mut self) -> Self {
        self.profiled = Some(CAPTURE.lock());
        self
    }

    /// Shows the view of a player that runs from `package` over the game.
    pub fn with_overlay(mut self, package: Option<BuildKind>) -> Self {
        self.overlay = ProfilerOverlay::for_package(package);
        self
    }

    pub fn with_game(game: GameContext) -> Self {
        Self::hosted(game, |game, remote| Host::Window {
            game: PlayerGame::new(game, Some(remote(false))),
            ctx: Context::default(),
        })
    }

    /// A headless player whose view is `size` pixels.
    pub fn headless(game: GameContext, size: (u32, u32)) -> Self {
        Self::hosted(game, |game, remote| {
            let game = PlayerGame::new(game, Some(remote(true)));
            Host::Headless(HeadlessPlayer::new(game, size))
        })
    }

    /// Connects to the player `host` makes of the game and of the remote
    /// control its second argument starts, headless or not.
    fn hosted(
        mut game: GameContext,
        host: impl FnOnce(GameContext, &dyn Fn(bool) -> PlayerRemote) -> Host,
    ) -> Self {
        let mut actions = crate::input::ActionMap::new();
        actions.bind_action("w", crate::input::InputBinding::Key(egui::Key::W));
        let primary = egui::PointerButton::Primary;
        actions.bind_action("fire", crate::input::InputBinding::PointerButton(primary));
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
        let config = std::cell::Cell::new(Some(config));
        let host = host(game, &|headless| {
            let config = config.take().expect("one remote control per player");
            PlayerRemote::start(config, directory.clone(), headless).expect("the server starts")
        });
        let discovery = std::fs::read_to_string(RemoteHost::Player.discovery_path(&directory));
        let discovery: DiscoveryInfo = serde_json::from_str(&discovery.unwrap()).unwrap();
        let stream = TcpStream::connect(("127.0.0.1", discovery.port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_millis(5)))
            .unwrap();
        Self {
            host,
            directory,
            responses: BufReader::new(stream.try_clone().unwrap()),
            stream,
            next_id: 1,
            closed: false,
            cursor: egui::CursorIcon::Default,
            overlay: None,
            texts: Vec::new(),
            window: egui::vec2(800.0, 600.0),
            effects: Vec::new(),
            events: Vec::new(),
            profiled: None,
        }
    }

    pub fn overlay(&self) -> &ProfilerOverlay {
        self.overlay.as_ref().expect("the player has a view")
    }

    pub fn game(&self) -> &GameContext {
        match &self.host {
            Host::Window { game, .. } => game.context(),
            Host::Headless(player) => player.game.context(),
        }
    }

    /// Runs one frame, or a headless player's turn, which may run none.
    pub fn frame(&mut self) {
        let (game, ctx) = match &mut self.host {
            Host::Window { game, ctx } => (game, ctx),
            Host::Headless(player) => {
                self.closed |= !player.turn();
                return;
            }
        };
        if self.profiled.is_some() {
            profiler::new_frame();
        }
        let mut raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, self.window)),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        game.inject_input(&mut raw);
        let overlay = &mut self.overlay;
        if let Some(overlay) = overlay {
            overlay.take_pointer(&mut raw);
        }
        release_buttons_without_focus(ctx, &mut raw);
        let output = ctx.clone().run(raw, |ctx| {
            let is_covered = overlay.as_ref().is_some_and(|it| it.has_pointer(ctx));
            game.run_commands(ctx);
            game.update(ctx, egui::TextureId::default(), is_covered);
            if let Some(overlay) = overlay {
                let effects = self.effects.iter().map(|(id, name)| ViewEffect {
                    id: *id,
                    name: (*name).to_owned(),
                });
                let facts = RenderFacts {
                    size: (self.window.x as u32, self.window.y as u32),
                    vertical_sync: true,
                    effects: effects.collect(),
                };
                overlay.show(ctx, &facts);
            }
        });
        self.cursor = output.platform_output.cursor_icon;
        self.texts = output.shapes.iter().filter_map(shown_text).collect();
        self.closed |= game.quit_requested();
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
        let deadline = Instant::now() + Duration::from_secs(60);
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

    pub fn ok(&mut self, request: Value) -> Value {
        match self.request(request.clone()) {
            ResponsePayload::Ok { data } => data,
            error => panic!("{request} failed: {error:?}"),
        }
    }

    pub fn error(&mut self, request: Value) -> (ErrorKind, String) {
        match self.request(request.clone()) {
            ResponsePayload::Error { kind, message } => (kind, message),
            ok => panic!("{request} should fail: {ok:?}"),
        }
    }

    /// The counter's state, read through the protocol.
    pub fn counter(&mut self) -> UpdateCounter {
        let get =
            json!({"cmd": "get_component", "object": "Counter", "component": "UpdateCounter"});
        serde_json::from_value(self.ok(get)).unwrap()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
        // Leaves the next test a profiler that does not record.
        if self.profiled.is_some() {
            self.overlay = None;
            profiler::new_frame();
        }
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
    let time = player.game().resources.time.time();
    player.ok(json!({"cmd": "wait_frames", "frames": 5}));
    assert_eq!(player.counter().updates, paused);
    assert_eq!(player.game().resources.time.time(), time);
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

/// How many frames a `read_profile` of `frames` reports.
fn frames_read(player: &mut Player, frames: u32) -> Value {
    player.ok(json!({"cmd": "read_profile", "frames": frames}))["frames"].clone()
}

#[test]
fn a_profile_read_reports_the_next_frames_and_ends_its_capture() {
    let mut player = Player::profiled();
    assert_eq!(frames_read(&mut player, 5), 5);
    assert!(!profiler::capture_requested());

    player.ok(json!({"cmd": "pause"}));
    assert_eq!(frames_read(&mut player, 5), 5, "a paused player draws");

    let (kind, message) = player.error(json!({"cmd": "read_profile", "frames": 601}));
    assert_eq!(kind, ErrorKind::BadRequest);
    assert!(message.contains("600"), "{message}");
}

#[test]
fn starting_and_stopping_turns_capture_on_and_off() {
    let mut player = Player::profiled();
    let capture = |enabled: bool| json!({"cmd": "set_profiler_capture", "enabled": enabled});
    assert_eq!(player.ok(capture(true))["capturing"], true);
    player.ok(json!({"cmd": "wait_frames", "frames": 2}));
    assert!(profiler::is_capturing());
    assert_eq!(frames_read(&mut player, 3), 3);
    assert!(profiler::capture_requested(), "the start outlasts a read");

    assert_eq!(player.ok(capture(false))["capturing"], false);
    player.ok(json!({"cmd": "wait_frames", "frames": 2}));
    assert!(!profiler::is_capturing());
}

#[test]
fn a_stop_leaves_the_capture_that_something_else_needs() {
    let mut player = Player::profiled();
    let stop = json!({"cmd": "set_profiler_capture", "enabled": false});
    let read = player.send(json!({"cmd": "read_profile", "frames": 20}));
    let stopped = player.send(stop.clone());
    let response = player.response();
    assert_eq!(response.id, stopped);
    let ResponsePayload::Ok { data } = response.payload else {
        panic!("the stop failed: {response:?}");
    };
    assert_eq!(data["capturing"], true, "the read still captures");
    let response = player.response();
    assert_eq!(response.id, read);
    let ResponsePayload::Ok { data } = response.payload else {
        panic!("the read failed: {response:?}");
    };
    assert_eq!(data["frames"], 20);
    assert!(!profiler::capture_requested());

    // CALYX_PROFILE holds a request from the player's start to its end.
    let environment = profiler::request_capture();
    assert_eq!(frames_read(&mut player, 3), 3);
    assert_eq!(player.ok(stop)["capturing"], true);
    drop(environment);
    assert!(!profiler::capture_requested());
}

#[test]
fn a_profile_read_whose_client_left_ends_its_capture() {
    let mut player = Player::profiled();
    let port = player.stream.peer_addr().unwrap().port();
    let mut other = TcpStream::connect(("127.0.0.1", port)).unwrap();
    writeln!(other, r#"{{"id":1,"cmd":"read_profile","frames":600}}"#).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !profiler::capture_requested() {
        assert!(Instant::now() < deadline, "the other client's read started");
        player.frame();
    }
    drop(other);
    while profiler::capture_requested() {
        assert!(Instant::now() < deadline, "the lost client's read ended");
        player.frame();
    }
}

#[test]
fn a_player_without_a_window_refuses_to_profile() {
    let mut player = Player::headless(test_game_context(), (64, 64));
    for request in [
        json!({"cmd": "read_profile", "frames": 5}),
        json!({"cmd": "set_profiler_capture", "enabled": true}),
        json!({"cmd": "set_profiler_capture", "enabled": false}),
    ] {
        let (kind, message) = player.error(request);
        assert_eq!(kind, ErrorKind::Unsupported);
        assert!(message.contains("draws no frames"), "{message}");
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
        json!({"cmd": "query_panels"}),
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

const IDLE: UiColor = UiColor::rgba(200, 0, 0, 255);
const PRESSED: UiColor = UiColor::rgba(0, 0, 200, 255);

/// A button over the left half of the view, whose clicks its update counts.
#[component(uuid = "0b9a4c1e-3b0e-4a43-8f57-5d1c1f6f2b72", hooks(Update, Hud))]
#[derive(Default)]
pub(in crate::runtime::player) struct HalfViewButton {
    pub clicks: u32,
}

impl ComponentUpdate for HalfViewButton {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        _resources: &mut Resources,
        input: &Input,
    ) {
        let clicked = input.hud_clicked("half");
        let _ = this.write(ctx.scene, |button| button.clicks += u32::from(clicked));
    }
}

impl ComponentHud for HalfViewButton {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        _ui: &UiContext,
        viewport: UiRect,
    ) -> Option<Element> {
        this.read(ctx.scene, |_| ())?;
        let style = |color| StylePatch::default().background(color);
        Some(
            button("")
                .id("half")
                .width(UiLength::Px(viewport.width() / 2.0))
                .height(UiLength::Px(viewport.height()))
                .style(style(IDLE))
                .hover_style(style(PRESSED))
                .pressed_style(style(PRESSED)),
        )
    }
}

/// A player whose scene has a [`HalfViewButton`] and, when asked for, a
/// camera that sees nothing but its green clear color.
fn player_with_a_hud(assets: &TestAssets, camera: bool) -> Player {
    let mut game = GameContext::new(assets.registries());
    let scene = game.scenes.current_scene_mut();
    let named = |name: &str| ComponentID {
        name: name.into(),
        ..Default::default()
    };
    let hud = scene.create(Some(named("Hud")), None);
    scene.add_component(hud, HalfViewButton::default());
    if camera {
        let object = scene.create(Some(named("Camera")), None);
        let camera = ComponentCamera {
            clear_color: crate::math::Color::from_rgb(0, 200, 0),
            ..Default::default()
        };
        scene.add_component(object, camera);
    }
    Player::with_game(game)
}

#[test]
fn a_screenshot_has_the_requested_size_and_the_hud_laid_out_for_it() {
    let assets = TestAssets::engine();
    let mut player = player_with_a_hud(&assets, true);
    player.ok(json!({"cmd": "pause"}));
    let before = player.counter().updates;

    // The window is 800x600.
    for (size, (width, height)) in [
        (json!([640, 360]), (640, 360)),
        (json!([300, 500]), (300, 500)),
        (Value::Null, (800, 600)),
    ] {
        let path = player.directory.join("shots").join("shot.png");
        let shot = json!({"cmd": "screenshot", "target": "game", "path": path, "size": size});
        let shot = player.ok(shot);
        assert_eq!(
            (&shot["width"], &shot["height"]),
            (&json!(width), &json!(height))
        );

        let image = image::open(&path).unwrap().to_rgba8();
        assert_eq!(image.dimensions(), (width, height));
        for y in [2, height - 3] {
            assert_eq!(image.get_pixel(2, y).0, [200, 0, 0, 255]);
            assert_eq!(image.get_pixel(width / 2 - 3, y).0, [200, 0, 0, 255]);
            // Tonemapping shifts the clear color a little.
            let [red, green, blue, _] = image.get_pixel(width / 2 + 3, y).0;
            assert!(
                green > 150 && red < 100 && blue < 100,
                "the game view shows green, not {red} {green} {blue}"
            );
        }
    }
    assert_eq!(player.counter().updates, before);
    assert_eq!(player.ok(json!({"cmd": "info"}))["is_simulating"], false);
}

#[test]
fn a_screenshot_during_a_click_leaves_the_hud_pressed() {
    let assets = TestAssets::engine();
    let mut player = player_with_a_hud(&assets, true);
    player.ok(json!({"cmd": "wait_frames", "frames": 1}));
    let pointer = |kind| json!([{"type": kind, "x": 0.25, "y": 0.5, "space": "game"}]);
    player.ok(json!({"cmd": "inject_input", "events": pointer("pointer_down")}));

    let path = player.directory.join("shot.png");
    player.ok(json!({"cmd": "screenshot", "target": "game", "path": path, "size": [200, 100]}));

    player.ok(json!({"cmd": "inject_input", "events": pointer("pointer_up")}));
    player.ok(json!({"cmd": "wait_frames", "frames": 2}));
    let get = json!({"cmd": "get_component", "object": "Hud", "component": "HalfViewButton"});
    assert_eq!(player.ok(get)["clicks"], 1);
}

#[test]
fn the_player_shows_the_cursor_of_its_hud() {
    let assets = TestAssets::engine();
    let mut player = player_with_a_hud(&assets, false);
    player.ok(json!({"cmd": "wait_frames", "frames": 1}));
    // The button covers the left half, and nothing the right one.
    for (x, cursor) in [
        (0.25, egui::CursorIcon::PointingHand),
        (0.75, egui::CursorIcon::Default),
    ] {
        let events = json!([{"type": "pointer_move", "x": x, "y": 0.5, "space": "game"}]);
        player.ok(json!({"cmd": "inject_input", "events": events}));
        player.ok(json!({"cmd": "wait_frames", "frames": 2}));
        assert_eq!(player.cursor, cursor);
    }
}

#[test]
fn a_screenshot_that_cannot_be_taken_says_why() {
    let assets = TestAssets::engine();
    let mut player = player_with_a_hud(&assets, false);
    let shot = |target, size: Value| json!({"cmd": "screenshot", "target": target, "path": "never.png", "size": size});
    for (request, kind, reason) in [
        (
            shot("game", json!([640, 360])),
            ErrorKind::BadRequest,
            "no enabled camera",
        ),
        (
            shot("game", json!([100_000, 360])),
            ErrorKind::BadRequest,
            "2 to 8192 pixels",
        ),
        (
            shot("window", json!([640, 360])),
            ErrorKind::BadRequest,
            "--target game",
        ),
        (
            shot("viewport", Value::Null),
            ErrorKind::Unsupported,
            "no viewport",
        ),
    ] {
        let (actual, message) = player.error(request.clone());
        assert_eq!(actual, kind, "{request}");
        assert!(message.contains(reason), "{message}");
    }
}
