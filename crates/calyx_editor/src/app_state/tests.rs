use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant};

use calyx_engine::assets::AssetRef;
use calyx_engine::component::{ComponentCamera, ComponentID};
use calyx_engine::test_support::{test_registries_with_assets, test_scene, TestAssets};
use calyx_project::Project;
use serde_json::{json, Value};

use super::*;
use crate::remote::test_remote;
use crate::scene_file::write_scene_file;

/// The editor on the project in `directory`, whose assets are in `asset_roots`
/// and whose assembly counts as loaded.
pub(crate) fn test_state(
    directory: &Path,
    asset_roots: Vec<PathBuf>,
    headless: bool,
) -> Box<EditorAppState> {
    let game = GameContext::new(test_registries_with_assets(asset_roots));
    assert!(game.registries.render_context().is_headless());
    let background = Background::new();
    let project = Project::from_manifest(
        directory,
        "name = \"editor-state-test\"\ncreation_date = \"2026-01-01T00:00:00Z\"",
    )
    .unwrap();
    let project =
        ProjectManager::loaded_for_tests(game.registries.clone(), project, background.clone());
    EditorAppState::new(
        game,
        (64, 48),
        directory.to_path_buf(),
        project,
        background,
        Some(test_remote()),
        headless,
    )
    .unwrap()
}

/// Sends `request` to the editor's remote control at `port` and calls `turn`,
/// which runs that editor, until it answers.
pub(crate) fn answer(port: u16, request: &Value, mut turn: impl FnMut()) -> Value {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_millis(5)))
        .unwrap();
    writeln!(stream, "{request}").unwrap();
    let mut responses = BufReader::new(stream);
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut line = String::new();
    while !line.ends_with('\n') {
        assert!(Instant::now() < deadline, "no answer to {request}");
        turn();
        // A read that times out keeps what it has read in `line`.
        let _ = responses.read_line(&mut line);
    }
    serde_json::from_str(&line).unwrap()
}

/// Runs one editor frame, without a window or panels.
fn run_frame(state: &mut EditorAppState, ctx: &egui::Context) {
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        state.begin_frame(ctx);
        let simulated = state.update_game(ctx);
        state.end_frame(simulated);
    });
}

/// Sends `request` to the editor's remote control and runs frames until it
/// answers.
fn run(state: &mut EditorAppState, ctx: &egui::Context, request: Value) -> Value {
    let remote = state.remote.as_ref().expect("remote control is on");
    let port = remote.runtime.server.bound_port();
    let response = answer(port, &request, || run_frame(state, ctx));
    assert_eq!(response["status"], "ok", "{request} answered {response}");
    response["data"].clone()
}

#[test]
fn a_scene_loads_plays_and_renders_without_a_window() {
    let assets = TestAssets::engine().copied();
    let assets_root = dunce::canonicalize(assets.engine_root()).unwrap();
    let directory = assets_root.parent().unwrap().to_path_buf();
    let scene_file = assets_root.join("small.cxscene");
    let mut scene = test_scene();
    let id = ComponentID {
        name: "Camera".into(),
        ..Default::default()
    };
    let camera = scene.create(Some(id), None);
    let green = ComponentCamera {
        clear_color: calyx_engine::math::Color::from_rgb(0, 200, 0),
        ..Default::default()
    };
    scene.add_component(camera, green);
    write_scene_file(&scene_file, &scene).unwrap();

    let mut state = test_state(&directory, vec![assets_root], false);
    state.view.game_size = egui::vec2(80.0, 60.0);
    let ctx = egui::Context::default();
    // The scene open before the load has no camera, so the game view is cleared.
    run_frame(&mut state, &ctx);

    let load = json!({"id": 1, "cmd": "load_scene", "path": scene_file});
    let loaded = run(&mut state, &ctx, load);
    assert_eq!(loaded["object_count"], scene.objects().count());

    run(
        &mut state,
        &ctx,
        json!({"id": 2, "cmd": "step_frames", "frames": 2}),
    );
    assert!(state.session.game.scenes.has_simulation_scene());
    assert!(!state.session.game.scenes.is_simulating());

    for (target, size) in [("viewport", (64, 48)), ("game", (80, 60))] {
        let path = directory.join(format!("{target}.png"));
        let shot = json!({"id": 3, "cmd": "screenshot", "target": target, "path": path});
        run(&mut state, &ctx, shot);
        let shot = image::open(&path).unwrap().to_rgba8();
        assert_eq!(shot.dimensions(), size, "{target}");
        if target == "game" {
            let [r, g, b, _] = shot.get_pixel(40, 30).0;
            assert!(g > 100 && r < 100 && b < 100, "not green: {r} {g} {b}");
        }
    }
}

#[test]
fn each_play_starts_with_the_projects_volumes() {
    let assets = TestAssets::engine().copied();
    let root = assets.engine_root().to_path_buf();
    let mut state = test_state(root.parent().unwrap(), vec![root.clone()], true);
    let ctx = egui::Context::default();
    let project = state.session.project.current_project().clone();
    project.write().volume_mut().music = 40;
    state.start_simulation().unwrap();
    let music = |state: &EditorAppState| state.session.game.resources.audio.volumes.music;
    assert_eq!(music(&state), 0.4);

    let audio = &mut state.session.game.resources.audio;
    audio.volumes.music = 0.9;
    audio.play_music(&AssetRef::from_id(uuid::Uuid::new_v4()), 0.0);
    state.session.game.scenes.pause_simulation();
    state.start_simulation().unwrap();
    assert_eq!(music(&state), 0.9, "a resumed play keeps the game's volume");
    // No frame runs between the two plays, as between two remote commands.
    state.session.game.scenes.stop_simulation();
    state.start_simulation().unwrap();
    assert_eq!(music(&state), 0.4);
    assert_eq!(state.session.game.resources.audio.music(), None);
    run_frame(&mut state, &ctx);
}

#[test]
fn only_presses_outside_the_inspector_end_its_edits() {
    let inspector = egui::Rect::from_min_max(egui::pos2(1000.0, 0.0), egui::pos2(1300.0, 800.0));
    assert!(!press_ends_inspector_edits(
        Some(egui::pos2(1100.0, 200.0)),
        Some(inspector)
    ));
    assert!(press_ends_inspector_edits(
        Some(egui::pos2(100.0, 200.0)),
        Some(inspector)
    ));
    assert!(press_ends_inspector_edits(
        Some(egui::pos2(1100.0, 200.0)),
        None
    ));
    assert!(press_ends_inspector_edits(None, Some(inspector)));
}

#[test]
fn zero_sized_game_viewport_is_not_renderable() {
    assert!(!EditorAppState::has_renderable_size(0, 720));
    assert!(!EditorAppState::has_renderable_size(1280, 0));
    assert!(EditorAppState::has_renderable_size(1280, 720));
}

#[test]
fn resuming_and_stepping_a_play_copy_keep_the_selected_game_aspect() {
    let mut game = calyx_engine::test_support::test_game_context();
    let project_size = Some((1920, 1080));
    assert_eq!(
        game_aspect_for_start(&game.scenes, None, project_size),
        project_size
    );
    game.scenes.start_simulation();

    for selected in [None, Some((4, 3)), Some((21, 9))] {
        game.scenes.pause_simulation();
        assert!(!game.scenes.is_simulating());
        assert_eq!(
            game_aspect_for_start(&game.scenes, selected, project_size),
            selected
        );
        game.scenes.start_simulation();
        assert!(game.scenes.is_simulating());
        assert_eq!(
            game_aspect_for_start(&game.scenes, selected, project_size),
            selected
        );
    }

    game.scenes.stop_simulation();
    assert_eq!(
        game_aspect_for_start(&game.scenes, Some((4, 3)), project_size),
        project_size
    );
    assert_eq!(
        game_aspect_for_start(&game.scenes, Some((4, 3)), None),
        Some((4, 3))
    );
}
