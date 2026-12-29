use super::{
    test_registries, test_registries_with_assets, test_render_context, HeadlessSceneRunner,
    SceneBuilder, TestAssets,
};
use crate as calyx_engine;
use crate::assets::material::Material;
use crate::component::{component, ComponentEventContext, ComponentUpdate, HookTarget};
use crate::context::GameContext;
use crate::input::{
    ActionMap, ActionState, GamepadAxisBinding, GamepadButton, GamepadState, GamepadStickAxis,
    InputBinding, PROJECT_ACTION_MAP_NAME,
};
use crate::input::{Input, InputState};
use crate::render::Shader;
use crate::resource::{Resource, Resources};
use crate::scene::Prefab;
use crate::utils::TypeUuid;
use egui::{Key, PointerButton, Pos2, RawInput};
use egui_wgpu::wgpu;
use nalgebra_glm::Vec2;

#[derive(Default, Resource, TypeUuid)]
#[uuid = "c5fa8823-a151-4543-8559-5307172cd255"]
struct InputProbe {
    shoot_presses: usize,
    shoot: ActionState,
    forward_axis: f32,
    cursor_delta: Vec2,
}

#[component(uuid = "8336b78b-5e57-474a-95ce-904bd42b5135", hooks(Update))]
#[derive(Default)]
struct TestInputComponent;

impl ComponentUpdate for TestInputComponent {
    fn update(
        _this: HookTarget<Self>,
        _ctx: ComponentEventContext,
        resources: &mut Resources,
        input: &Input,
    ) {
        // A scene without the probe resource is another test's scene.
        let Some(probe) = resources.extensions.resource_mut::<InputProbe>() else {
            return;
        };
        probe.shoot = input.action("shoot");
        if probe.shoot.just_pressed() {
            probe.shoot_presses += 1;
        }
        probe.forward_axis = input.axis("move_forward");
        probe.cursor_delta = input.cursor_delta();
    }
}

#[test]
fn headless_runner_applies_queued_input_events() {
    let mut builder = SceneBuilder::new(test_registries());
    let game_object = builder.spawn("input-probe");
    builder.add_component(game_object, TestInputComponent);

    let mut runner = HeadlessSceneRunner::from_scene(builder.finish());
    runner
        .resources_mut()
        .extensions
        .insert(InputProbe::default());
    let mut map = ActionMap::new();
    map.bind_action("shoot", InputBinding::Key(Key::Space));
    map.bind_axis(
        "move_forward",
        InputBinding::Key(Key::W),
        InputBinding::Key(Key::S),
    );
    runner.resources_mut().input.set_action_map(map);

    runner.press_key(Key::W);
    runner.press_key(Key::Space);
    runner.step();

    let probe = runner
        .resources()
        .extensions
        .resource::<InputProbe>()
        .unwrap();
    assert_eq!(probe.shoot_presses, 1);
    assert_eq!(probe.forward_axis, 1.0);

    runner.release_key(Key::Space);
    runner.release_key(Key::W);
    runner.step();

    let probe = runner
        .resources()
        .extensions
        .resource::<InputProbe>()
        .unwrap();
    assert_eq!(probe.forward_axis, 0.0);
}

/// Lists every file under `root` with its size and modification time.
fn snapshot(root: &std::path::Path) -> Vec<(std::path::PathBuf, u64, std::time::SystemTime)> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let metadata = entry.metadata().unwrap();
            if metadata.is_dir() {
                pending.push(entry.path());
            } else {
                files.push((entry.path(), metadata.len(), metadata.modified().unwrap()));
            }
        }
    }
    files.sort();
    files
}

#[test]
fn loading_test_assets_does_not_modify_source_asset_directory() {
    let source =
        dunce::canonicalize(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"))
            .unwrap();
    let before = snapshot(&source);

    let assets = TestAssets::engine();
    let registries = assets.registries();
    assert!(registries.assets().asset_id("engine/meshes/cube").is_some());
    drop(registries);

    assert_eq!(assets.engine_root(), source);
    drop(assets);
    assert_eq!(before, snapshot(&source));
}

/// Loading a model lists its sub-assets in its `.meta` when the file can
/// change, and here the fixture has none yet.
#[test]
fn a_model_loads_from_the_tracked_assets_without_a_meta_file_being_written() {
    let assets = TestAssets::models();
    let before = snapshot(assets.fixtures_root());
    let registries = assets.registries();
    let path = assets.fixtures_root().join("gltf/Materials.gltf");
    registries.assets().load_by_path::<Prefab>(&path).unwrap();
    assert_eq!(before, snapshot(assets.fixtures_root()));
}

#[test]
fn changes_to_copied_test_assets_stay_in_the_copy() {
    let tracked = TestAssets::engine();
    let first = TestAssets::engine().copied();
    let second = TestAssets::engine().copied();
    let name = "engine/meshes/cube.obj";
    let original = std::fs::read(tracked.engine_root().join(name)).unwrap();

    std::fs::write(first.engine_root().join(name), "changed").unwrap();

    for assets in [&tracked, &second] {
        let content = std::fs::read(assets.engine_root().join(name)).unwrap();
        assert_eq!(content, original);
    }
    let copy = first.engine_root().to_path_buf();
    assert!(copy.starts_with(std::env::temp_dir()));
    drop(first);
    assert!(!copy.exists(), "the copy is removed on drop");
    assert!(tracked.engine_root().exists());
}

fn input_probe_runner() -> HeadlessSceneRunner {
    let mut builder = SceneBuilder::new(test_registries());
    let game_object = builder.spawn("input-probe");
    builder.add_component(game_object, TestInputComponent);
    let mut runner = HeadlessSceneRunner::from_scene(builder.finish());
    runner
        .resources_mut()
        .extensions
        .insert(InputProbe::default());
    runner
}

fn shoot_presses(runner: &HeadlessSceneRunner) -> usize {
    runner
        .resources()
        .extensions
        .resource::<InputProbe>()
        .unwrap()
        .shoot_presses
}

fn probe(runner: &HeadlessSceneRunner) -> &InputProbe {
    runner
        .resources()
        .extensions
        .resource::<InputProbe>()
        .unwrap()
}

/// A probe scene with "shoot" on a key and South, and "move_forward" on two
/// keys, the left stick with a dead zone of a quarter, and the D-pad.
fn gamepad_runner() -> HeadlessSceneRunner {
    let mut map = ActionMap::new();
    map.bind_action("shoot", InputBinding::Key(Key::Space));
    map.bind_action("shoot", InputBinding::GamepadButton(GamepadButton::South));
    map.bind_axis(
        "move_forward",
        InputBinding::Key(Key::W),
        InputBinding::Key(Key::S),
    );
    map.bind_gamepad_axis(
        "move_forward",
        GamepadAxisBinding::Stick {
            axis: GamepadStickAxis::LeftY,
            dead_zone: 0.25,
        },
    );
    map.bind_gamepad_axis(
        "move_forward",
        GamepadAxisBinding::Buttons {
            positive: GamepadButton::DPadUp,
            negative: GamepadButton::DPadDown,
        },
    );
    let mut runner = input_probe_runner();
    runner.resources_mut().input.set_action_map(map);
    runner
}

const PRESSED: ActionState = ActionState {
    pressed: true,
    just_pressed: true,
    just_released: false,
};
const HELD: ActionState = ActionState {
    pressed: true,
    just_pressed: false,
    just_released: false,
};
const RELEASED: ActionState = ActionState {
    pressed: false,
    just_pressed: false,
    just_released: true,
};
const UP: ActionState = ActionState {
    pressed: false,
    just_pressed: false,
    just_released: false,
};

/// Steps once and returns what "shoot" reported.
fn step_shoot(runner: &mut HeadlessSceneRunner) -> ActionState {
    runner.step();
    probe(runner).shoot
}

/// Steps once and returns what "move_forward" reported.
fn step_forward(runner: &mut HeadlessSceneRunner) -> f32 {
    runner.step();
    probe(runner).forward_axis
}

#[test]
fn a_gamepad_button_drives_an_action() {
    let mut runner = gamepad_runner();
    assert_eq!(step_shoot(&mut runner), UP);
    runner.gamepad_mut().set_button(GamepadButton::East, true);
    assert_eq!(step_shoot(&mut runner), UP);

    runner.gamepad_mut().set_button(GamepadButton::South, true);
    assert_eq!(step_shoot(&mut runner), PRESSED);
    assert_eq!(step_shoot(&mut runner), HELD);
    runner.gamepad_mut().set_button(GamepadButton::South, false);
    assert_eq!(step_shoot(&mut runner), RELEASED);
    assert_eq!(step_shoot(&mut runner), UP);
}

#[test]
fn a_stick_moves_an_axis_past_its_dead_zone() {
    let mut runner = gamepad_runner();
    for (stick, axis) in [
        (0.0, 0.0),
        (0.25, 0.0),
        (-0.25, 0.0),
        (0.625, 0.5),
        (-0.625, -0.5),
        (1.0, 1.0),
        (-1.0, -1.0),
    ] {
        runner
            .gamepad_mut()
            .set_stick(GamepadStickAxis::LeftY, stick);
        assert_eq!(step_forward(&mut runner), axis, "stick at {stick}");
    }
}

#[test]
fn gamepad_buttons_move_an_axis_beside_its_keys() {
    let mut runner = gamepad_runner();
    runner
        .gamepad_mut()
        .set_button(GamepadButton::DPadDown, true);
    assert_eq!(step_forward(&mut runner), -1.0);
    // The sum of the sources stays in range.
    runner.press_key(Key::S);
    assert_eq!(step_forward(&mut runner), -1.0);
    runner.gamepad_mut().set_stick(GamepadStickAxis::LeftY, 1.0);
    assert_eq!(step_forward(&mut runner), -1.0);
    *runner.gamepad_mut() = GamepadState::default();
    runner.release_key(Key::S);
    runner.press_key(Key::W);
    assert_eq!(step_forward(&mut runner), 1.0);
}

#[test]
fn a_disconnected_gamepad_releases_what_it_held() {
    let mut runner = gamepad_runner();
    runner.gamepad_mut().set_button(GamepadButton::South, true);
    runner.gamepad_mut().set_stick(GamepadStickAxis::LeftY, 1.0);
    assert_eq!(step_shoot(&mut runner), PRESSED);
    assert_eq!(probe(&runner).forward_axis, 1.0);

    *runner.gamepad_mut() = GamepadState::default();
    assert_eq!(step_shoot(&mut runner), RELEASED);
    assert_eq!(probe(&runner).forward_axis, 0.0);
    assert_eq!(step_shoot(&mut runner), UP);
}

#[test]
fn gamepad_input_is_ignored_without_input_focus() {
    let mut runner = gamepad_runner();
    runner.gamepad_mut().set_button(GamepadButton::South, true);
    runner.gamepad_mut().set_stick(GamepadStickAxis::LeftY, 1.0);
    assert_eq!(step_shoot(&mut runner), PRESSED);

    runner.set_input_active(false);
    assert_eq!(step_shoot(&mut runner), UP);
    assert_eq!(probe(&runner).forward_axis, 0.0);

    // Still held when focus returns: down, with no second press.
    runner.set_input_active(true);
    assert_eq!(step_shoot(&mut runner), HELD);
    assert_eq!(probe(&runner).forward_axis, 1.0);
    assert_eq!(shoot_presses(&runner), 1);
}

#[test]
fn rebound_action_fires_on_the_new_binding() {
    let mut runner = input_probe_runner();
    let mut map = ActionMap::new();
    map.bind_action("shoot", InputBinding::Key(Key::Enter));
    runner.resources_mut().input.set_action_map(map);

    runner.press_key(Key::Space);
    runner.step();
    assert_eq!(shoot_presses(&runner), 0);

    runner.release_key(Key::Space);
    runner.press_key(Key::Enter);
    runner.step();
    assert_eq!(shoot_presses(&runner), 1);
}

#[test]
fn project_action_map_asset_drives_the_scene() {
    let dir = std::env::temp_dir().join(format!("calyx-input-asset-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut map = ActionMap::new();
    map.bind_action(
        "shoot",
        InputBinding::PointerButton(PointerButton::Secondary),
    );
    let asset_path = dir.join(format!("{PROJECT_ACTION_MAP_NAME}.cxinput"));
    serde_json::to_writer_pretty(std::fs::File::create(&asset_path).unwrap(), &map).unwrap();

    let assets = test_registries_with_assets(vec![dir.clone()]);
    let game = GameContext::new(assets.clone());
    let mut builder = SceneBuilder::new(assets.clone());
    let game_object = builder.spawn("input-probe");
    builder.add_component(game_object, TestInputComponent);
    let mut runner = HeadlessSceneRunner::from_scene(builder.finish());
    runner
        .resources_mut()
        .extensions
        .insert(InputProbe::default());
    runner.resources_mut().input = game.resources.input.clone();

    runner.press_key(Key::Space);
    runner.step();
    assert_eq!(shoot_presses(&runner), 0);

    runner.release_key(Key::Space);
    runner.press_pointer_button(Pos2::new(10.0, 10.0), PointerButton::Secondary);
    runner.step();
    assert_eq!(shoot_presses(&runner), 1);

    // A hot reload updates the asset handle in place; the running input follows it.
    let mut reloaded = ActionMap::new();
    reloaded.bind_action("shoot", InputBinding::Key(Key::Enter));
    let handle = assets
        .assets()
        .load::<ActionMap>(PROJECT_ACTION_MAP_NAME)
        .unwrap();
    *handle.write() = reloaded;
    runner.release_pointer_button(Pos2::new(10.0, 10.0), PointerButton::Secondary);
    runner.press_pointer_button(Pos2::new(10.0, 10.0), PointerButton::Secondary);
    runner.step();
    assert_eq!(shoot_presses(&runner), 1);
    runner.press_key(Key::Enter);
    runner.step();
    assert_eq!(shoot_presses(&runner), 2);

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cursor_delta_reports_movement_since_the_previous_frame() {
    let mut runner = input_probe_runner();
    let delta = |runner: &HeadlessSceneRunner| {
        runner
            .resources()
            .extensions
            .resource::<InputProbe>()
            .unwrap()
            .cursor_delta
    };

    runner.move_pointer(Pos2::new(10.0, 10.0));
    runner.step();
    assert_eq!(delta(&runner), Vec2::zeros());

    runner.move_pointer(Pos2::new(25.0, 12.0));
    runner.step();
    assert_eq!(delta(&runner), Vec2::new(15.0, 2.0));

    runner.step();
    assert_eq!(delta(&runner), Vec2::zeros());

    runner.move_pointer(Pos2::new(35.0, 12.0));
    runner.step();
    assert_eq!(delta(&runner), Vec2::new(10.0, 0.0));
}

#[test]
fn input_surfaces_in_one_pass_share_the_cursor_delta() {
    let ctx = egui::Context::default();
    let mut state = InputState::default();
    let pass = |position: Pos2| RawInput {
        events: vec![egui::Event::PointerMoved(position)],
        ..Default::default()
    };

    ctx.begin_pass(pass(Pos2::new(10.0, 10.0)));
    Input::from_ctx(&ctx, None, &mut state, true);
    let _ = ctx.end_pass();

    ctx.begin_pass(pass(Pos2::new(25.0, 12.0)));
    let first = Input::from_ctx(&ctx, None, &mut state, true);
    let second = Input::from_ctx(&ctx, None, &mut state, true);
    let inactive = Input::from_ctx(&ctx, None, &mut state, false);
    let _ = ctx.end_pass();

    assert_eq!(first.cursor_delta(), Vec2::new(15.0, 2.0));
    assert_eq!(second.cursor_delta(), Vec2::new(15.0, 2.0));
    assert_eq!(inactive.cursor_delta(), Vec2::zeros());
}

#[test]
fn malformed_project_action_map_is_reported() {
    let dir = std::env::temp_dir().join(format!("calyx-input-bad-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{PROJECT_ACTION_MAP_NAME}.cxinput")),
        "not json",
    )
    .unwrap();
    let assets = test_registries_with_assets(vec![dir.clone()]);

    let mut state = InputState::default();
    let result = state.load_project_action_map(assets.assets());
    assert!(result.is_err());

    let empty = std::env::temp_dir().join(format!("calyx-input-none-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&empty).unwrap();
    let assets = test_registries_with_assets(vec![empty.clone()]);
    let result = state.load_project_action_map(assets.assets());
    assert!(result.is_ok());

    std::fs::remove_dir_all(dir).unwrap();
    std::fs::remove_dir_all(empty).unwrap();
}

#[test]
fn an_added_file_is_an_asset_beside_the_tracked_ones_until_the_assets_drop() {
    let source = "@compute @workgroup_size(1) fn main() {}";
    let assets = TestAssets::engine().with_file("test/added.wgsl", source);
    let registries = assets.registries();
    let shader = registries.assets().load::<Shader>("test/added").unwrap();
    assert_eq!(shader.read().compute_pipeline_count(), 0);
    assert!(registries.assets().asset_id("engine/meshes/cube").is_some());

    let added = assets.roots().pop().unwrap();
    assert!(added.starts_with(std::env::temp_dir()));
    assert!(!added.join("test/added.meta").exists());
    drop(assets);
    assert!(!added.exists());
}

#[test]
fn registries_over_the_tracked_assets_share_engine_shaders_and_nothing_else() {
    let load = |assets: &TestAssets| {
        let registries = assets.registries();
        let assets = registries.assets();
        (
            assets.load::<Shader>("engine/shaders/mesh/pbr").unwrap(),
            assets.load::<Material>("engine/materials/default").unwrap(),
        )
    };
    let (shader, material) = load(&TestAssets::engine());
    let (same_shader, other_material) = load(&TestAssets::engine());
    let (copied_shader, _) = load(&TestAssets::engine().copied());

    assert_eq!(shader.ptr_id(), same_shader.ptr_id());
    assert_ne!(material.ptr_id(), other_material.ptr_id());
    assert_ne!(shader.ptr_id(), copied_shader.ptr_id());
}

#[test]
fn a_project_beside_the_tracked_assets_can_change_and_they_cannot() {
    let project = std::env::temp_dir().join(format!("calyx-project-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&project).unwrap();
    std::fs::copy(
        TestAssets::engine()
            .engine_root()
            .join("engine/materials/default.cxmat"),
        project.join("own.cxmat"),
    )
    .unwrap();

    let registries = TestAssets::engine().registries_for_project(&project);
    let assets = registries.assets();
    assert_eq!(assets.root_path(), &project);
    assert!(assets.load::<Material>("own").is_ok());
    assert!(project.join("own.meta").exists());
    let cube = assets.asset_meta("engine/meshes/cube");
    assert!(assets.source().is_read_only(&cube.unwrap().path.unwrap()));
    assert!(!assets.source().is_read_only(&project.join("own.cxmat")));

    drop(registries);
    std::fs::remove_dir_all(project).unwrap();
}

/// wgpu gives all of them the same sampler. If the driver hears their labels, it frees the last
/// one twice, and the whole test program ends.
#[test]
fn threads_can_label_equal_samplers_at_the_same_time() {
    let context = test_render_context();
    let sampler = |label: &str| {
        context.device().create_sampler(&wgpu::SamplerDescriptor {
            label: Some(label),
            ..Default::default()
        })
    };
    let _shared = sampler("kept");
    std::thread::scope(|scope| {
        for thread in 0..8 {
            scope.spawn(move || {
                for nth in 0..2000 {
                    sampler(&format!("sampler {nth} of thread {thread}"));
                }
            });
        }
    });
}
