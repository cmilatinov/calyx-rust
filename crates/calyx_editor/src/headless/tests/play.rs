//! Playing a scene: which commands advance the game, and what reaches it.

use calyx_engine::component;
use calyx_engine::component::{
    ColliderShape, ComponentCollider, ComponentEventContext, ComponentHud, ComponentID,
    ComponentParticleSystem, ComponentReadContext, ComponentRigidBody, ComponentUpdate, HookTarget,
    RigidBodyType,
};
use calyx_engine::input::{ActionMap, Input, InputBinding};
use calyx_engine::resource::Resources;
use calyx_engine::runtime::HostCommand;
use calyx_engine::test_support::test_scene;
use calyx_engine::ui::{button, Element, UiContext, UiLength, UiRect};
use nalgebra_glm::vec3;

use super::*;
use crate::scene_file::write_scene_file;

/// Records what reaches its update, and covers the left half of the view with
/// a HUD button. Q quits the game.
#[component(uuid = "0e5b7f4c-3a52-4a0b-8a44-b4f6f2a5c1d9", hooks(Update, Hud))]
#[derive(Default, PartialEq, Debug)]
struct Probe {
    updates: u32,
    updates_with_w: u32,
    escapes: u32,
    hud_clicks: u32,
    pointer_x: f32,
    pointer_y: f32,
    dragged: f32,
    time: f64,
}

impl ComponentUpdate for Probe {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        resources: &mut Resources,
        input: &Input,
    ) {
        let _ = this.write(ctx.scene, |probe| {
            probe.updates += 1;
            probe.updates_with_w += u32::from(input.action("w").pressed());
            probe.escapes += u32::from(input.action("escape").just_pressed());
            probe.hud_clicks += u32::from(input.hud_clicked("half"));
            if let Some(position) = input.pointer_pos() {
                (probe.pointer_x, probe.pointer_y) = (position.x, position.y);
            }
            let drag = input.drag_delta(egui::PointerButton::Primary);
            probe.dragged += drag.unwrap_or_default().x;
            probe.time = resources.time.time();
        });
        if input.action("quit").just_pressed() {
            resources.host_commands.push(HostCommand::Quit);
        }
    }
}

impl ComponentHud for Probe {
    fn build_hud(
        _this: HookTarget<Self>,
        _ctx: ComponentReadContext,
        _ui: &UiContext,
        viewport: UiRect,
    ) -> Option<Element> {
        Some(
            button("")
                .id("half")
                .width(UiLength::Px(viewport.width() / 2.0))
                .height(UiLength::Px(viewport.height())),
        )
    }
}

/// An object's name, and an id that is the same in every run: the file holds
/// the objects in the order of their ids, and physics solves them in it.
fn named(name: &str) -> Option<ComponentID> {
    let mut id = [0; 16];
    id[..name.len()].copy_from_slice(name.as_bytes());
    Some(ComponentID {
        id: Uuid::from_bytes(id),
        name: name.into(),
        ..Default::default()
    })
}

/// The editor on a scene with a [`Probe`], a particle system, and a sphere
/// falling off another onto a floor. `second.cxscene` has none of them.
fn project() -> Project {
    let root = AssetRoot::new();
    let mut actions = ActionMap::new();
    for (name, key) in [
        ("w", egui::Key::W),
        ("escape", egui::Key::Escape),
        ("quit", egui::Key::Q),
    ] {
        actions.bind_action(name, InputBinding::Key(key));
    }
    let actions = serde_json::to_vec(&actions).unwrap();
    fs::write(root.file("input.cxinput"), actions).unwrap();

    let mut scene = test_scene();
    let probe = scene.create(named("Probe"), None);
    scene.add_component(probe, Probe::default());
    let smoke = scene.create(named("Smoke"), None);
    scene.add_component(smoke, ComponentParticleSystem::default());
    let sphere = ColliderShape::Sphere { radius: 0.5 };
    let floor = ColliderShape::Cuboid {
        half_extents: vec3(10.0, 0.5, 10.0),
    };
    let (fixed, dynamic) = (RigidBodyType::Fixed, RigidBodyType::Dynamic);
    for (name, ty, shape, position) in [
        ("Floor", fixed, floor, vec3(0.0f32, -0.5, 0.0)),
        ("Lower", dynamic, sphere.clone(), vec3(0.0, 0.5, 0.0)),
        ("Upper", dynamic, sphere, vec3(0.2, 2.0, 0.1)),
    ] {
        let object = scene.create(named(name), None);
        scene.set_world_transform(object, nalgebra_glm::translation(&position));
        let body = ComponentRigidBody {
            ty,
            ..Default::default()
        };
        scene.add_component(object, body);
        let collider = ComponentCollider {
            shape,
            ..Default::default()
        };
        scene.add_component(object, collider);
    }
    write_scene_file(&root.file("first.cxscene"), &scene).unwrap();
    Project::with(root)
}

impl Client {
    fn probe(&mut self) -> Probe {
        self.read(json!({"cmd": "get_component", "object": "Probe", "component": "Probe"}))
    }

    fn input(&mut self, events: Value) {
        self.ok(json!({"cmd": "inject_input", "events": events}));
    }

    /// Runs the commands that change, read and show the scene, and lets real
    /// time pass.
    fn edit_and_look(&mut self, shot: &std::path::Path) {
        self.create("Lamp");
        self.ok(json!({"cmd": "set_transform", "object": "Lamp", "position": [1.0, 2.0, 3.0]}));
        self.ok(json!({"cmd": "delete_object", "object": "Lamp"}));
        assert!(!self.names().contains(&"Lamp".to_string()));
        for target in ["viewport", "game"] {
            let size = (target == "game").then_some([32, 32]);
            self.ok(json!({"cmd": "screenshot", "target": target, "path": shot, "size": size}));
        }
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(10));
            self.turn();
        }
    }
}

/// Adds a camera to the open scene, which a game screenshot needs.
fn add_camera(client: &mut Client) {
    client.create("Camera");
    let camera = json!({
        "cmd": "add_component", "object": "Camera", "component": "ComponentCamera",
    });
    client.ok(camera);
}

#[test]
fn only_the_frames_a_command_waits_for_advance_the_game() {
    let mut project = project();
    let shot = project.root.file("shot.png");
    let client = &mut project.client;
    add_camera(client);

    client.ok(json!({"cmd": "play"}));
    assert!(client.info().is_simulating);
    client.edit_and_look(&shot);
    assert_eq!(client.probe(), Probe::default());

    client.ok(json!({"cmd": "wait_frames", "frames": 3}));
    let start = client.probe();
    assert_eq!(start.updates, 3);
    let advanced = |client: &mut Client, frames: u32| {
        client.edit_and_look(&shot);
        let probe = client.probe();
        assert_eq!(probe.updates, 3 + frames);
        let time = probe.time - start.time;
        let expected = f64::from(frames) / 60.0;
        assert!((time - expected).abs() < 1e-9, "{time} is not {expected}");
    };
    advanced(client, 0);
    // The key goes down in the first frame and up in the fifth.
    client.input(json!([{"type": "key_press", "key": "W", "hold_frames": 4}]));
    advanced(client, 5);

    client.ok(json!({"cmd": "pause"}));
    assert!(!client.info().is_simulating);
    client.ok(json!({"cmd": "wait_frames", "frames": 7}));
    client.input(json!([{"type": "key_press", "key": "W", "hold_frames": 2}]));
    advanced(client, 5);
    // A step pauses the game again.
    client.ok(json!({"cmd": "step_frames", "frames": 2}));
    client.ok(json!({"cmd": "wait_frames", "frames": 7}));
    advanced(client, 7);
    client.ok(json!({"cmd": "play"}));
    client.ok(json!({"cmd": "wait_frames", "frames": 1}));
    advanced(client, 8);
}

#[test]
fn play_runs_a_copy_of_the_scene_it_is_given() {
    let mut project = project();
    let second = project.root.file("second.cxscene");
    let client = &mut project.client;
    let edit_scene = client.names();

    client.ok(json!({"cmd": "play", "scene": second}));
    assert_eq!(client.names(), ["Other", "Second"]);
    client.create("Lamp");
    client.ok(json!({"cmd": "stop"}));
    assert_eq!(client.names(), edit_scene);

    client.ok(json!({"cmd": "step_frames", "frames": 2}));
    assert_eq!(client.probe().updates, 2);
    client.ok(json!({"cmd": "stop"}));
    assert_eq!(client.probe(), Probe::default());
    assert!(!client.info().has_simulation_scene);
}

#[test]
fn previewed_particles_advance_only_in_the_frames_a_command_waits_for() {
    let mut project = project();
    let shot = project.root.file("shot.png");
    let client = &mut project.client;
    add_camera(client);
    client.ok(json!({"cmd": "wait_frames", "frames": 2}));
    let frames = |client: &Client| client.editor.state.session.game.particles.frames();
    assert_eq!(frames(client), 2);
    client.edit_and_look(&shot);
    assert_eq!(frames(client), 2);
    client.ok(json!({"cmd": "wait_frames", "frames": 3}));
    assert_eq!(frames(client), 5);
}

#[test]
fn input_reaches_the_game_and_its_hud_without_focus() {
    let mut project = project();
    let client = &mut project.client;
    // The project's window is 16:9 and the view 4:3, which is covered whole.
    client.ok(json!({"cmd": "play"}));
    let click =
        |space: &str, x: f32, y: f32| json!({"type": "click", "x": x, "y": y, "space": space});
    client.input(json!([click("game", 0.25, 0.02)]));
    assert_eq!(client.probe().hud_clicks, 1);
    client.input(json!([click("window", 16.0, 47.0)]));
    assert_eq!(client.probe().hud_clicks, 2);
    client.input(json!([click("game", 1.0, 1.0)]));
    let probe = client.probe();
    assert_eq!([probe.pointer_x, probe.pointer_y], [64.0, 48.0]);
    assert_eq!(probe.hud_clicks, 2);

    client.input(json!([
        {"type": "pointer_down", "x": 40.0, "y": 1.0, "space": "window"},
        {"type": "pointer_move", "x": 50.0, "y": 1.0, "space": "window"},
        {"type": "pointer_up", "x": 60.0, "y": 1.0, "space": "window"},
    ]));
    assert_eq!(client.probe().dragged, 20.0);

    // In a window, Escape gives the keyboard back to the editor.
    client.input(json!([{"type": "key_press", "key": "Escape"}]));
    assert_eq!(client.probe().escapes, 1);
    client.ok(json!({"cmd": "focus_game", "grab": true}));
    client.ok(json!({"cmd": "focus_game", "grab": false}));
    client.input(json!([{"type": "key_press", "key": "W", "hold_frames": 4}]));
    assert_eq!(client.probe().updates_with_w, 4);

    let updates = client.probe().updates;
    let events = json!([click("viewport", 0.5, 0.5)]);
    let message = client.refusal(json!({"cmd": "inject_input", "events": events}));
    assert!(message.contains("game or window space"), "{message}");
    assert_eq!(client.probe().updates, updates);
}

#[test]
fn a_game_that_quits_stops_play_and_leaves_the_editor_running() {
    let mut project = project();
    let client = &mut project.client;
    client.ok(json!({"cmd": "play"}));
    client.input(json!([{"type": "key_press", "key": "Q"}]));
    assert!(!client.info().has_simulation_scene);
    assert!(!client.ended);
    client.create("Lamp");
    client.ok(json!({"cmd": "step_frames", "frames": 1}));
    assert_eq!(client.probe().updates, 1);
}

/// The state of the game after every command of one script. A `disturbed` run
/// lets real time pass and takes a screenshot before each.
fn scripted_run(disturbed: bool) -> Vec<Value> {
    let mut project = project();
    let shot = project.root.file("shot.png");
    let shot = json!({"cmd": "screenshot", "target": "viewport", "path": shot});
    let client = &mut project.client;
    let mut script = vec![json!({"cmd": "step_frames", "frames": 1}); 60];
    script.insert(0, json!({"cmd": "play"}));
    // A step leaves the game paused, where input does not reach it.
    script.insert(20, json!({"cmd": "play"}));
    script.insert(
        21,
        json!({"cmd": "inject_input", "events": [
            {"type": "key_down", "key": "W"},
            {"type": "click", "x": 0.25, "y": 0.5, "space": "game"},
        ]}),
    );
    script.insert(40, json!({"cmd": "play"}));
    script.insert(41, json!({"cmd": "wait_frames", "frames": 10}));
    let mut states = Vec::new();
    for command in script {
        if disturbed {
            std::thread::sleep(Duration::from_millis(7));
            client.ok(shot.clone());
        }
        client.ok(command);
        let mut state = Vec::new();
        for object in ["Lower", "Upper"] {
            let object = client.ok(json!({"cmd": "get_object", "object": object}));
            state.push(object["world_transform"].clone());
        }
        let probe = json!({"cmd": "get_component", "object": "Probe", "component": "Probe"});
        state.push(client.ok(probe));
        states.push(state.into());
    }
    states
}

#[test]
fn a_script_gives_the_same_states_on_every_run() {
    let first = scripted_run(false);
    let second = scripted_run(true);
    let last = first.last().unwrap();
    assert_ne!(first[0][0], last[0], "the lower sphere was hit");
    assert_eq!(last[2]["hud_clicks"], 1);
    assert!(last[2]["updates_with_w"].as_u64() > Some(40));
    for (step, (first, second)) in first.iter().zip(&second).enumerate() {
        assert_eq!(first, second, "after command {step}");
    }
}
