use super::super::build::{
    assembly_artifact_path, assembly_build_target_dir, assembly_profile, build_assembly,
    cargo_build_args, snapshot_built_assembly, AssemblyBuildOutcome,
};
use super::super::ProjectManager;
use crate::app_state::EditorAppState;
use crate::background::Background;
use crate::headless::tests::Client;
use crate::remote::test_remote;
use crate::scene_document::SceneDocument;
use crate::scene_edit::SceneEdit;
use crate::selection::{Selection, SelectionType};
use calyx_engine::context::GameContext;
use calyx_engine::input::Input;
use calyx_engine::scene::Scene;
use calyx_engine::test_support::TestAssets;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// The sandbox's tank controller, a project component with an update hook.
const TANK_CONTROLLER: &str = "21b467c0-9409-4a7f-b750-418809609eb1";

/// Held by each test that loads a sandbox assembly, since a load removes the
/// older shadow copies, one another test is about to load among them.
static ASSEMBLY_LOADS: Mutex<()> = Mutex::new(());

/// Builds the sandbox assembly the way the editor does, with the test
/// build's engine features, and returns its library.
fn build_sandbox_assembly() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sandbox");
    let target_dir = assembly_build_target_dir();
    let profile = assembly_profile();
    let source = assembly_artifact_path(&target_dir, profile, "sandbox");
    let mut args = cargo_build_args(profile, &target_dir);
    // This test binary links engine with the `test-support` feature its
    // dev-dependency enables, so the assembly needs the same engine build.
    args.extend([
        "--features".to_string(),
        "calyx_engine/test-support".to_string(),
    ]);
    match build_assembly(&root, profile, &args, source) {
        AssemblyBuildOutcome::Built(source) => source,
        AssemblyBuildOutcome::Failed(source) => {
            panic!(
                "the sandbox assembly failed to build at {}",
                source.display()
            )
        }
    }
}

#[test]
fn a_reloaded_assembly_leaves_open_scenes_usable_and_keeps_the_history_and_selection() {
    let _loads = ASSEMBLY_LOADS
        .lock()
        .unwrap_or_else(|lock| lock.into_inner());
    let source = build_sandbox_assembly();
    let mut game = calyx_engine::test_support::test_game_context();
    let mut project = ProjectManager::new(
        game.registries.clone(),
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sandbox"),
        crate::background::Background::new(),
    )
    .unwrap();
    assert!(project.load_assembly(&source, &mut game.scenes));

    // The tank is added as an undo step and selected, as the hierarchy does.
    let tank_controller = Uuid::parse_str(TANK_CONTROLLER).unwrap();
    let mut document = SceneDocument::new(Path::new("assembly-reload-test-project"));
    let mut edit = SceneEdit::begin("Add tank");
    let scene = edit.scene_mut(&mut game);
    let tank = scene.create(None, None);
    scene.bind_component_dyn(tank, tank_controller);
    let tank = scene.uuid(tank);
    edit.commit(&mut document, &game);
    let selection = Selection::from_id(SelectionType::GameObject, tank);
    let cached = game.scenes.current_scene().clone();
    let cached = game
        .registries
        .assets()
        .create("reloaded_scene".into(), cached)
        .unwrap();
    game.scenes.start_simulation();

    // A fresh shadow copy is another library, so loading it unloads the
    // one that created the scenes' project components, as a rebuild does.
    assert!(project.load_assembly(&source, &mut game.scenes));

    // Save, play and close the scene.
    let holds_tank = |scene: &Scene| {
        let saved = serde_json::to_value(scene.snapshot()).unwrap();
        saved["components"][tank.to_string()]
            .get(TANK_CONTROLLER)
            .is_some()
    };
    assert!(holds_tank(game.scenes.current_scene()));
    assert!(holds_tank(&cached.read()));
    assert!(!game.scenes.has_simulation_scene());

    // The undo history and the selection outlive the reload: the selected
    // object is still there, and undo and redo still take the tank out and
    // put it back with its project component.
    let selected = selection.first(SelectionType::GameObject).unwrap();
    assert!(game.scenes.current_scene().find(selected).is_some());
    assert!(document.can_undo(&game));
    document.undo(&mut game);
    assert!(game.scenes.current_scene().find(tank).is_none());
    document.redo(&mut game);
    assert!(holds_tank(game.scenes.current_scene()));

    game.scenes.start_simulation();
    let input_context = egui::Context::default();
    let input = Input::from_ctx(&input_context, None, &mut game.resources.input, false);
    let assets = game.registries.clone();
    game.scenes.prepare();
    game.scenes.update(&assets, &mut game.resources, &input);
    game.scenes.stop_simulation();
    game.scenes.load_empty_scene();

    // The cached scene still holds project components, so it must go
    // before the project manager unloads the assembly.
    drop((assets, cached, document, game));
}

#[test]
fn a_finished_build_loads_in_a_headless_editor_while_no_frame_runs() {
    let _loads = ASSEMBLY_LOADS
        .lock()
        .unwrap_or_else(|lock| lock.into_inner());
    let build = snapshot_built_assembly(build_sandbox_assembly(), "sandbox");
    let assets = TestAssets::engine();
    let game = GameContext::new(assets.registries());
    let sandbox = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sandbox");
    let background = Background::new();
    let project =
        ProjectManager::new(game.registries.clone(), &sandbox, background.clone()).unwrap();
    let builds = project.builds.reporter();
    let remote = Some(test_remote());
    let state =
        EditorAppState::new(game, (64, 48), sandbox, project, background, remote, true).unwrap();
    let mut client = Client::new(state);
    let start = client.info();
    assert!(!start.assemblies_loaded);

    builds.send(build).unwrap();

    let deadline = Instant::now() + Duration::from_secs(60);
    while !client.info().assemblies_loaded {
        assert!(Instant::now() < deadline, "the assembly did not load");
    }
    assert_eq!(client.info().frame_index, start.frame_index);
    client.ok(json!({"cmd": "create_object", "name": "Tank"}));
    client.ok(json!({
        "cmd": "add_component", "object": "Tank", "component": TANK_CONTROLLER,
    }));
}
