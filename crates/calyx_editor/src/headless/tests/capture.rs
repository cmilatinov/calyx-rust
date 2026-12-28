//! What a capture and a pick show, and that taking one changes nothing.

use std::io::{Read, Write};
use std::net::TcpStream;

use calyx_engine::assets::skybox::Skybox;
use calyx_engine::assets::AssetRef;
use calyx_engine::component;
use calyx_engine::component::{
    ComponentCamera, ComponentEventContext, ComponentGlobalIlluminationVolume, ComponentHud,
    ComponentID, ComponentMesh, ComponentPointLight, ComponentReadContext, ComponentSkyLight,
    ComponentUpdate, HookTarget,
};
use calyx_engine::input::Input;
use calyx_engine::math::Transform;
use calyx_engine::resource::Resources;
use calyx_engine::scene::Scene;
use calyx_engine::test_support::test_scene;
use calyx_engine::ui::{
    button, image, stack, Element, StylePatch, UiColor, UiContext, UiLength, UiRect,
};
use calyx_remote_protocol::response::PickResponse;
use image::RgbaImage;
use nalgebra::UnitQuaternion;
use nalgebra_glm::vec3;

use super::*;
use crate::scene_file::write_scene_file;

/// Covers the left half of the view with a red image, over a button whose
/// clicks its update counts.
#[component(uuid = "6c1d5a0e-8f43-4b7a-9d52-1e7f0b3c9a64", hooks(Update, Hud))]
#[derive(Default)]
struct RedHalf {
    updates: u32,
    clicks: u32,
}

impl ComponentUpdate for RedHalf {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        _resources: &mut Resources,
        input: &Input,
    ) {
        let clicked = input.hud_clicked("half");
        let _ = this.write(ctx.scene, |half| {
            half.updates += 1;
            half.clicks += u32::from(clicked);
        });
    }
}

impl ComponentHud for RedHalf {
    fn build_hud(
        _this: HookTarget<Self>,
        _ctx: ComponentReadContext,
        _ui: &UiContext,
        viewport: UiRect,
    ) -> Option<Element> {
        let width = UiLength::Px(viewport.width() / 2.0);
        let height = UiLength::Px(viewport.height());
        // An image is tinted with its text color.
        let untinted = StylePatch::default().text_color(UiColor::WHITE);
        let red = image("engine/textures/red")
            .width(width)
            .height(height)
            .style(untinted);
        let half = button("").id("half").width(width).height(height);
        Some(stack().children([half, red]))
    }
}

/// Queues its own object's deletion in its first update.
#[component(uuid = "b2f86c47-05de-4c1b-a3b9-7d40e1c85f12", hooks(Update))]
#[derive(Default)]
struct Fleeting;

impl ComponentUpdate for Fleeting {
    fn update(
        _this: HookTarget<Self>,
        ctx: ComponentEventContext,
        _resources: &mut Resources,
        _input: &Input,
    ) {
        ctx.scene.delete(ctx.game_object);
    }
}

fn add(scene: &mut Scene, name: &str) -> calyx_engine::scene::GameObject {
    let id = ComponentID {
        name: name.into(),
        ..Default::default()
    };
    scene.create(Some(id), None)
}

/// The editor on a scene whose camera, at the origin, sees its green clear
/// color behind the HUD of a [`RedHalf`]. `edit` adds to the scene.
/// `second.cxscene` has no camera.
fn project(edit: impl FnOnce(&mut Scene)) -> Project {
    let root = AssetRoot::new();
    let mut scene = test_scene();
    let camera = add(&mut scene, "Camera");
    let green = ComponentCamera {
        clear_color: calyx_engine::math::Color::from_rgb(0, 200, 0),
        ..Default::default()
    };
    scene.add_component(camera, green);
    let hud = add(&mut scene, "Hud");
    scene.add_component(hud, RedHalf::default());
    edit(&mut scene);
    write_scene_file(&root.file("first.cxscene"), &scene).unwrap();
    Project::with(root)
}

impl Project {
    fn asset_id(&self, name: &str) -> Uuid {
        let game = &self.client.editor.state.session.game;
        game.registries.assets().asset_id(name).unwrap()
    }

    /// Creates a cube with the default material at `position`.
    fn create_cube(&mut self, name: &str, position: [f32; 3]) {
        let mesh = ComponentMesh {
            mesh: AssetRef::from_id(self.asset_id("engine/meshes/cube")),
            material: AssetRef::from_id(self.asset_id("engine/materials/default")),
            ..Default::default()
        };
        self.client.create(name);
        self.client.place(name, position);
        self.client.add_component(name, "ComponentMesh");
        self.client
            .set_component(name, "ComponentMesh", json!(mesh));
    }

    /// Captures `target` at `size`, or at the view's.
    fn shot_at(&mut self, target: &str, size: Option<[u32; 2]>) -> RgbaImage {
        let path = self.root.file("shot.png");
        let shot = json!({"cmd": "screenshot", "target": target, "path": path, "size": size});
        self.client.ok(shot);
        image::open(&path).unwrap().to_rgba8()
    }

    fn shot(&mut self, target: &str) -> RgbaImage {
        self.shot_at(target, None)
    }
}

impl Client {
    fn place(&mut self, object: &str, position: [f32; 3]) {
        self.ok(json!({"cmd": "set_transform", "object": object, "position": position}));
    }

    fn add_component(&mut self, object: &str, component: &str) {
        self.ok(json!({"cmd": "add_component", "object": object, "component": component}));
    }

    fn component(&mut self, object: &str, component: &str) -> Value {
        self.ok(json!({"cmd": "get_component", "object": object, "component": component}))
    }

    fn set_component(&mut self, object: &str, component: &str, value: Value) {
        self.ok(json!({
            "cmd": "set_component", "object": object, "component": component, "value": value,
        }));
    }

    fn look(&mut self, position: [f32; 3], look_at: [f32; 3]) {
        self.ok(json!({"cmd": "viewport_camera", "position": position, "look_at": look_at}));
    }

    /// The name of the object in the middle of `target`.
    fn pick(&mut self, target: &str) -> Option<String> {
        self.pick_at(target, target, [0.5, 0.5]).name
    }

    fn pick_at(&mut self, target: &str, space: &str, [x, y]: [f32; 2]) -> PickResponse {
        self.read(json!({"cmd": "pick", "x": x, "y": y, "space": space, "target": target}))
    }
}

fn is_red(image: &RgbaImage, x: u32, y: u32) -> bool {
    let [r, g, b, _] = image.get_pixel(x, y).0;
    r > 150 && g < 100 && b < 100
}

fn is_green(image: &RgbaImage, x: u32, y: u32) -> bool {
    let [r, g, b, _] = image.get_pixel(x, y).0;
    g > 150 && r < 100 && b < 100
}

/// The pixels of two captures of one size that differ by more than rounding.
fn differing(a: &RgbaImage, b: &RgbaImage) -> usize {
    assert_eq!(a.dimensions(), b.dimensions());
    let differs = |(a, b): &(&image::Rgba<u8>, &image::Rgba<u8>)| {
        a.0.iter().zip(b.0).any(|(a, b)| a.abs_diff(b) > 4)
    };
    a.pixels().zip(b.pixels()).filter(differs).count()
}

#[test]
fn the_views_have_one_size_and_the_game_has_its_hud() {
    let mut project = project(|_| {});
    for play in [false, true] {
        if play {
            project.client.ok(json!({"cmd": "play"}));
        }
        for size in [None, Some([200, 100])] {
            let game = project.shot_at("game", size);
            let (width, height) = size.map_or(VIEW, |[width, height]| (width, height));
            assert_eq!(game.dimensions(), (width, height));
            for y in [2, height - 3] {
                for x in [2, width / 2 - 3] {
                    assert!(
                        is_red(&game, x, y),
                        "{:?} at {x}, {y}",
                        game.get_pixel(x, y)
                    );
                }
                assert!(is_green(&game, width / 2 + 3, y) && is_green(&game, width - 3, y));
            }
        }
        let viewport = project.shot("viewport");
        assert_eq!(viewport.dimensions(), VIEW);
        assert!(!is_red(&viewport, 2, 2));
    }

    let path = project.root.file("shot.png");
    let sized = json!({
        "cmd": "screenshot", "target": "viewport", "path": path, "size": [200, 100],
    });
    let message = project.client.refusal(sized);
    assert!(message.contains("--target game"), "{message}");
}

#[test]
fn a_project_s_window_size_is_the_size_of_its_captures() {
    let folder = ProjectFolder::new();
    let manifest = folder.0.join("project.toml");
    let mut settings = fs::read_to_string(&manifest).unwrap();
    settings.push_str("\n[runtime.window]\nwidth = 90\nheight = 50\n");
    fs::write(&manifest, settings).unwrap();
    let mut client = Client::of(folder.open(folder.remote(0)).unwrap());
    client.create("Camera");
    client.add_component("Camera", "ComponentCamera");
    for target in ["viewport", "game"] {
        let path = folder.0.join("shot.png");
        let shot = json!({"cmd": "screenshot", "target": target, "path": path});
        let shot = client.ok(shot);
        assert_eq!([&shot["width"], &shot["height"]], [90, 50], "{target}");
    }
}

#[test]
fn a_capture_and_a_pick_show_what_the_last_command_left() {
    let mut project = project(|_| {});
    let start = project.client.info().frame_index;
    for play in [false, true] {
        if play {
            project.client.ok(json!({"cmd": "play"}));
        }
        // The scene view looks at the cube from its side, away from the grid.
        project.client.look([4.0, 0.0, 5.0], [0.0, 0.0, 5.0]);
        let empty = ["viewport", "game"].map(|target| project.shot(target));
        project.create_cube("Cube", [0.0, 0.0, 5.0]);
        for (target, empty) in ["viewport", "game"].into_iter().zip(&empty) {
            let cube = project.shot(target);
            let shown = differing(&cube, empty);
            assert!(shown > 20, "{target} shows {shown} pixels of the cube");
            assert_eq!(project.client.pick(target).as_deref(), Some("Cube"));
        }
        project.client.place("Cube", [0.0, 50.0, 5.0]);
        for (target, empty) in ["viewport", "game"].into_iter().zip(&empty) {
            assert_eq!(differing(&project.shot(target), empty), 0, "{target}");
            assert_eq!(project.client.pick(target), None, "{target}");
        }
        let delete = json!({"cmd": "delete_object", "object": "Cube"});
        project.client.ok(delete);
    }
    assert_eq!(project.client.info().frame_index, start);

    let second = project.root.file("second.cxscene");
    project.client.ok(json!({"cmd": "stop"}));
    let load = json!({"cmd": "load_scene", "path": second});
    project.client.ok(load);
    for request in [
        json!({"cmd": "screenshot", "target": "game", "path": "never.png"}),
        json!({"cmd": "pick", "x": 0.5, "y": 0.5, "space": "game", "target": "game"}),
    ] {
        let message = project.client.refusal(request);
        assert!(message.contains("no enabled camera"), "{message}");
    }
}

#[test]
fn the_scene_view_s_camera_and_mode_need_no_panel() {
    let mut project = project(|_| {});
    project.create_cube("Cube", [0.0, 0.0, 5.0]);
    project.client.look([4.0, 0.0, 5.0], [0.0, 0.0, 5.0]);
    let lit = project.shot("viewport");
    let views = ["albedo", "normals"].map(|view| {
        let view = json!({"cmd": "set_scene_view", "view": view});
        project.client.ok(view);
        project.shot("viewport")
    });
    let center = |image: &RgbaImage| image.get_pixel(VIEW.0 / 2, VIEW.1 / 2).0;
    assert_ne!(center(&views[0]), center(&lit));
    assert_ne!(center(&views[1]), center(&views[0]));
    let lit_view = json!({"cmd": "set_scene_view", "view": "lit"});
    project.client.ok(lit_view);
    assert_eq!(differing(&project.shot("viewport"), &lit), 0);

    let client = &mut project.client;
    client.look([4.0, 0.0, 5.0], [20.0, 0.0, 5.0]);
    assert_eq!(client.pick("viewport"), None);
    assert!(differing(&project.shot("viewport"), &lit) > 20);
}

#[test]
fn a_pick_takes_window_points_in_either_view() {
    let mut project = project(|_| {});
    project.create_cube("Cube", [0.0, 0.0, 5.0]);
    let client = &mut project.client;
    client.look([4.0, 0.0, 5.0], [0.0, 0.0, 5.0]);
    let panels = client.ok(json!({"cmd": "query_panels"}));
    assert_eq!(panels["pixels_per_point"], 1.0);
    for (target, panel) in [("viewport", "Viewport"), ("game", "Game")] {
        assert_eq!(panels["panels"][panel]["size"], json!([64.0, 48.0]));
        let center = client.pick_at(target, "window", [32.0, 24.0]);
        assert_eq!(center.pixel, [32, 24]);
        assert_eq!(center.name.as_deref(), Some("Cube"), "{target}");
        let corner = client.pick_at(target, "window", [1.0, 1.0]);
        assert_eq!(corner.pixel, [1, 1]);
        assert_eq!(corner.name, None, "{target}");
    }
    // A capture at another size does not move what a pick finds.
    project.shot_at("game", Some([200, 100]));
    let center = project.client.pick_at("game", "game", [0.5, 0.5]);
    assert_eq!(center.pixel, [32, 24]);
}

#[test]
fn the_first_capture_waits_for_the_sky() {
    for target in ["viewport", "game"] {
        let sky = {
            let registries = calyx_engine::test_support::TestAssets::engine().registries();
            let id = registries
                .assets()
                .asset_id("engine/skyboxes/prefab_studio");
            AssetRef::<Skybox>::from_id(id.unwrap())
        };
        let mut project = project(|scene| {
            let light = ComponentSkyLight {
                skybox: sky,
                ..Default::default()
            };
            let object = add(scene, "Sky");
            scene.add_component(object, light);
        });
        project.client.look([0.0, 5.0, 0.0], [0.0, 6.0, 10.0]);
        let first = project.shot(target);
        project
            .client
            .ok(json!({"cmd": "wait_frames", "frames": 2}));
        assert_eq!(differing(&project.shot(target), &first), 0, "{target}");
        let disable = json!({
            "cmd": "set_component_enabled",
            "object": "Sky", "component": "ComponentSkyLight", "enabled": false,
        });
        project.client.ok(disable);
        let dark = differing(&project.shot(target), &first);
        assert!(dark > 500, "{target} shows the sky, {dark} pixels changed");
    }
}

#[test]
fn a_capture_shows_the_finished_light_of_each_edit_and_play_keeps_it() {
    for target in ["viewport", "game"] {
        let mut project = project(|scene| {
            let registries = calyx_engine::test_support::TestAssets::engine().registries();
            let asset = |name| registries.assets().asset_id(name).unwrap();
            // A floor under a slab, both lit by the lamp between them.
            for (name, y, height) in [("Floor", -2.0, 0.2), ("Slab", 2.0, 0.2)] {
                let block = add(scene, name);
                let mesh = ComponentMesh {
                    mesh: AssetRef::from_id(asset("engine/meshes/cube")),
                    material: AssetRef::from_id(asset("engine/materials/default")),
                    ..Default::default()
                };
                scene.add_component(block, mesh);
                scene.set_world_transform(
                    block,
                    Transform::from_components(
                        vec3(0.0, y, 6.0),
                        UnitQuaternion::identity(),
                        vec3(8.0, height, 8.0),
                    ),
                );
            }
            let lamp = add(scene, "Lamp");
            let light = ComponentPointLight {
                intensity: 50.0,
                ..Default::default()
            };
            scene.add_component(lamp, light);
            scene.set_world_transform(lamp, Transform::from_xyz(0.0, 0.0, 6.0));
            let volume = add(scene, "Volume");
            scene.add_component(volume, ComponentGlobalIlluminationVolume::default());
        });
        project.client.look([0.0, 0.0, 0.0], [0.0, 0.0, 10.0]);
        let first = project.shot(target);
        assert_eq!(differing(&project.shot(target), &first), 0, "{target}");
        let disable = json!({
            "cmd": "set_component_enabled",
            "object": "Volume",
            "component": "ComponentGlobalIlluminationVolume",
            "enabled": false,
        });
        project.client.ok(disable.clone());
        let without = differing(&project.shot(target), &first);
        assert!(without > 200, "{target}: {without} pixels lost the light");
        let mut enable = disable;
        enable["enabled"] = json!(true);
        project.client.ok(enable);
        assert_eq!(differing(&project.shot(target), &first), 0, "{target}");

        project.client.place("Lamp", [2.0, 1.0, 6.0]);
        let moved = project.shot(target);
        assert!(differing(&moved, &first) > 200, "{target}");
        assert_eq!(differing(&project.shot(target), &moved), 0, "{target}");
        project.client.ok(json!({"cmd": "play"}));
        assert_eq!(differing(&project.shot(target), &moved), 0, "{target}");
        project.client.ok(json!({"cmd": "stop"}));
        assert_eq!(differing(&project.shot(target), &moved), 0, "{target}");
    }
}

#[test]
fn a_capture_draws_edited_colliders_and_particles_without_a_frame() {
    let mut project = project(|_| {});
    let client = &mut project.client;
    client.look([4.0, 0.0, 5.0], [0.0, 0.0, 5.0]);
    client.create("Wall");
    client.place("Wall", [0.0, 0.0, 5.0]);
    let empty = project.shot("viewport");
    project.client.add_component("Wall", "ComponentCollider");
    let outlined = project.shot("viewport");
    assert_ne!(differing(&outlined, &empty), 0);
    project.client.ok(json!({"cmd": "play"}));
    assert_eq!(differing(&project.shot("viewport"), &outlined), 0);
    project
        .client
        .ok(json!({"cmd": "wait_frames", "frames": 1}));
    project.client.place("Wall", [0.0, 50.0, 5.0]);
    assert_eq!(differing(&project.shot("viewport"), &empty), 0);
    project.client.place("Wall", [0.0, 0.0, 5.0]);
    assert_eq!(differing(&project.shot("viewport"), &outlined), 0);
    let delete = json!({"cmd": "delete_object", "object": "Wall"});
    project.client.ok(delete.clone());
    assert_eq!(differing(&project.shot("viewport"), &empty), 0);
    project.client.ok(json!({"cmd": "stop"}));
    project.client.ok(delete);
    assert_eq!(differing(&project.shot("viewport"), &empty), 0);

    let client = &mut project.client;
    client.create("Smoke");
    client.place("Smoke", [0.0, 0.0, 5.0]);
    client.add_component("Smoke", "ComponentParticleSystem");
    client.ok(json!({"cmd": "step_frames", "frames": 20}));
    let smoke = project.shot("viewport");
    assert_eq!(differing(&project.shot("viewport"), &smoke), 0);
    let client = &mut project.client;
    let mut system = client.component("Smoke", "ComponentParticleSystem");
    for key in system["color"]["gradient"]["keys"].as_array_mut().unwrap() {
        key["color"] = json!([0.0, 0.0, 1.0, 1.0]);
    }
    client.set_component("Smoke", "ComponentParticleSystem", system);
    assert_ne!(differing(&project.shot("viewport"), &smoke), 0);
}

#[test]
fn captures_between_edits_leave_the_physics_alone() {
    let run = |captures: bool| {
        let mut project = project(|_| {});
        project.client.ok(json!({"cmd": "play"}));
        for (name, height) in [("Floor", 0.0), ("Ball", 3.0)] {
            project.client.create(name);
            project.client.place(name, [0.0, height, 5.0]);
            for component in ["ComponentCollider", "ComponentRigidBody"] {
                project.client.add_component(name, component);
                if captures {
                    project.shot("viewport");
                }
            }
        }
        let mut body = project.client.component("Floor", "ComponentRigidBody");
        body["ty"] = json!("Fixed");
        project
            .client
            .set_component("Floor", "ComponentRigidBody", body);
        project
            .client
            .ok(json!({"cmd": "step_frames", "frames": 90}));
        let ball = json!({"cmd": "get_object", "object": "Ball"});
        let ball: GetObjectResponse = project.client.read(ball);
        ball.world_transform.position
    };
    let landed = run(false);
    assert!(landed[1] > 0.1 && landed[1] < 2.9, "{landed:?}");
    assert_eq!(run(true), landed);
}

#[test]
fn a_capture_leaves_the_game_s_input_and_events_alone() {
    let mut project = project(|scene| {
        let object = add(scene, "Fleeting");
        scene.add_component(object, Fleeting);
    });
    let look = |project: &mut Project| {
        project.shot("viewport");
        project.shot("game");
        project.shot_at("game", Some([200, 100]));
        project.client.pick("viewport");
        project.client.pick("game");
    };
    project.client.ok(json!({"cmd": "play"}));
    project
        .client
        .ok(json!({"cmd": "wait_frames", "frames": 1}));
    // The game's next frame is what removes the object it deleted.
    let names = project.client.names();
    assert!(names.contains(&"Fleeting".to_string()));
    look(&mut project);
    assert_eq!(project.client.names(), names);

    // The button's click ends in a later command than it began in.
    for kind in ["pointer_down", "pointer_up"] {
        let events = json!([{"type": kind, "x": 0.25, "y": 0.5, "space": "game"}]);
        let input = json!({"cmd": "inject_input", "events": events});
        project.client.ok(input);
        look(&mut project);
    }
    assert_eq!(project.client.component("Hud", "RedHalf")["clicks"], 1);

    // Another client's input still has frames to run when a capture comes.
    let updates = |project: &mut Project| {
        let half = project.client.component("Hud", "RedHalf");
        half["updates"].as_u64().unwrap()
    };
    let start = updates(&mut project);
    let mut other = TcpStream::connect(("127.0.0.1", project.client.port)).unwrap();
    let events = json!([{"type": "key_press", "key": "W", "hold_frames": 200}]);
    let input = json!({"id": 1, "cmd": "inject_input", "events": events});
    writeln!(other, "{input}").unwrap();
    let frames = project.client.editor.frames;
    while project.client.editor.frames < frames + 3 {
        project.client.turn();
    }
    let scheduled = |client: &Client| {
        let remote = client.editor.state.remote.as_ref().unwrap();
        remote.runtime.input_schedule.len()
    };
    assert!(scheduled(&project.client) > 0);
    look(&mut project);
    while scheduled(&project.client) > 0 {
        project.client.turn();
    }
    let mut answer = [0];
    other.read_exact(&mut answer).unwrap();
    // The key goes down in the first frame and up in the last.
    assert_eq!(updates(&mut project), start + 201);
}
