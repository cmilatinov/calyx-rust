use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant};

use calyx_engine::assets::AssetRef;
use calyx_engine::component::{ComponentCamera, ComponentID};
use calyx_engine::profiler;
use calyx_engine::test_support::{test_scene, TestAssets};
use calyx_project::Project;
use serde_json::{json, Value};

use super::*;
use crate::asset_open::tests::AssetRoot;
use crate::remote::{test_remote, CAPTURE};
use crate::scene_file::write_scene_file;

/// The editor on the project in `directory`, which holds the project's assets,
/// beside the engine's. Its assembly counts as loaded.
pub(crate) fn test_state(directory: &Path, headless: bool) -> Box<EditorAppState> {
    let game = GameContext::new(TestAssets::engine().registries_for_project(directory));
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
    let root = AssetRoot::empty();
    let scene_file = root.file("small.cxscene");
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

    let mut state = test_state(&root.0, false);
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
        let path = root.file(&format!("{target}.png"));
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
fn each_play_starts_with_the_projects_volumes_on_the_default_device() {
    let root = AssetRoot::empty();
    let mut state = test_state(&root.0, true);
    let ctx = egui::Context::default();
    let project = state.session.project.current_project().clone();
    project.write().volume_mut().music = 40;
    state.start_simulation().unwrap();
    let music = |state: &EditorAppState| state.session.game.resources.audio.volumes.music;
    assert_eq!(music(&state), 0.4);

    let audio = &mut state.session.game.resources.audio;
    audio.volumes.music = 0.9;
    audio.device = Some("headset".into());
    audio.play_music(&AssetRef::from_id(uuid::Uuid::new_v4()), 0.0);
    state.session.game.scenes.pause_simulation();
    state.start_simulation().unwrap();
    assert_eq!(music(&state), 0.9, "a resumed play keeps the game's volume");
    // No frame runs between the two plays, as between two remote commands.
    state.session.game.scenes.stop_simulation();
    state.start_simulation().unwrap();
    assert_eq!(music(&state), 0.4);
    assert_eq!(state.session.game.resources.audio.music(), None);
    assert_eq!(state.session.game.resources.audio.device, None);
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

/// The window can be a few points wide for a frame, while it gets minimised or
/// dragged, and the panels then stay wider than it.
#[test]
fn the_scene_view_keeps_the_size_of_its_image_when_the_window_changes() {
    let root = AssetRoot::empty();
    let mut state = test_state(&root.0, false);
    let mut panel = crate::panel::PanelViewport::default();
    let ctx = egui::Context::default();
    // The width of the window, and of the panel in it.
    for (window, panel_width) in [(1600.0, 900.0), (32.0, 350.0), (2700.0, 1900.0)] {
        let shown = state.view.scene_renderer.scene_texture_size();
        let image = state.view.viewport_size;
        let window = egui::vec2(window, 700.0);
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, window);
        let place = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(panel_width, 500.0));
        let mut input = egui::RawInput {
            screen_rect: Some(window),
            ..Default::default()
        };
        let viewport = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        viewport.inner_rect = Some(window);
        let _ = ctx.run(input, |ctx| {
            state.begin_frame(ctx);
            let rendered = state.view.scene_renderer.scene_texture_size();
            if image == egui::Vec2::ZERO {
                assert_eq!(rendered, shown);
            } else {
                let image = image.round();
                assert_eq!(rendered, (image.x as u32, image.y as u32));
            }
            let builder = egui::UiBuilder::new().max_rect(place);
            let mut ui = egui::Ui::new(ctx.clone(), "panel".into(), builder);
            crate::panel::Panel::show_view(&mut panel, &mut ui, &mut state);
            let simulated = state.update_game(ctx);
            state.end_frame(simulated);
        });
        assert!(state.view.viewport_size.x >= panel_width);
    }
}

#[test]
fn a_profile_counts_the_draws_of_the_game_view_and_of_no_other_view() {
    let _capture = CAPTURE.lock();
    let root = AssetRoot::empty();
    let mut state = test_state(&root.0, false);
    let scene = state.session.game.scenes.current_scene_mut();
    let camera = scene.create(None, None);
    scene.add_component(camera, ComponentCamera::default());
    let ctx = egui::Context::default();
    let mut counted = |game_size| {
        state.view.game_size = game_size;
        let request = profiler::request_capture();
        profiler::new_frame();
        run_frame(&mut state, &ctx);
        profiler::new_frame();
        drop(request);
        profiler::new_frame();
        let report = profiler::report(2);
        let names = report.counters.iter().map(|counter| counter.name);
        names.collect::<Vec<_>>()
    };
    // The Scene view renders in both.
    let without = counted(egui::Vec2::ZERO);
    assert!(without.contains(&"Objects") && !without.contains(&"Draw calls"));
    assert!(counted(egui::vec2(80.0, 60.0)).contains(&"Draw calls"));
}
