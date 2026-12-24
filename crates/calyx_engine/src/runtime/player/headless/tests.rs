use super::*;
use crate::assets::skybox::Skybox;
use crate::assets::AssetRef;
use crate::component;
use crate::component::{ColliderShape, ComponentCollider, ComponentRigidBody, HookTarget};
use crate::component::{
    ComponentCamera, ComponentHud, ComponentID, ComponentReadContext, ComponentSkyLight,
};
use crate::context::GameContext;
use crate::runtime::player::remote::tests::Player;
use crate::runtime::HostCommand;
use crate::test_support::{test_game_context, TestAssets};
use crate::ui::{image, Element, StylePatch, UiColor, UiContext, UiLength, UiRect};
use calyx_remote_protocol::ErrorKind;
use nalgebra_glm::vec3;
use rapier3d::dynamics::RigidBodyType;
use serde_json::{json, Value};

const VIEW: (u32, u32) = (320, 200);

fn named(name: &str) -> Option<ComponentID> {
    Some(ComponentID {
        name: name.into(),
        ..Default::default()
    })
}

#[test]
fn only_the_frames_a_command_waits_for_advance_the_game() {
    let mut player = Player::headless(test_game_context(), VIEW);
    let hold_still = |player: &mut Player, updates: u32| {
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(20));
            player.frame();
        }
        assert_eq!(player.counter().updates, updates);
        let time = player.game().resources.time.time();
        let expected = f64::from(updates) / 60.0;
        assert!((time - expected).abs() < 1e-12, "{time} is not {expected}");
    };
    hold_still(&mut player, 0);

    for frames in 1..=3 {
        player.ok(json!({"cmd": "step_frames", "frames": frames}));
    }
    hold_still(&mut player, 6);
    assert_eq!(player.game().resources.time.delta_time(), 1.0 / 60.0);

    // W goes down in the first frame and up in the eighth.
    let press = json!([{"type": "key_press", "key": "W", "hold_frames": 7}]);
    player.ok(json!({"cmd": "inject_input", "events": press}));
    assert_eq!(player.counter().updates_with_w, 7);
    hold_still(&mut player, 14);

    player.ok(json!({"cmd": "wait_frames", "frames": 5}));
    hold_still(&mut player, 19);

    player.ok(json!({"cmd": "pause"}));
    let (kind, message) = player.error(json!({"cmd": "play"}));
    assert_eq!(kind, ErrorKind::Unsupported);
    assert!(message.contains("step, wait and input"), "{message}");
    hold_still(&mut player, 19);
}

#[test]
fn a_shutdown_is_answered_and_ends_the_player() {
    let mut player = Player::headless(test_game_context(), VIEW);
    player.ok(json!({"cmd": "ping"}));
    assert!(!player.closed);
    player.ok(json!({"cmd": "shutdown"}));
    assert!(player.closed);
}

#[test]
fn a_game_that_quits_ends_the_player() {
    let mut game = test_game_context();
    game.resources.host_commands.push(HostCommand::Quit);
    let mut player = Player::headless(game, VIEW);
    player.frame();
    assert!(!player.closed, "no update has run");
    player.ok(json!({"cmd": "step_frames", "frames": 1}));
    player.frame();
    assert!(player.closed);
}

/// A sphere falling off another onto a floor.
fn falling_spheres() -> GameContext {
    let mut game = test_game_context();
    let scene = game.scenes.current_scene_mut();
    let sphere = ColliderShape::Sphere { radius: 0.5 };
    let floor = ColliderShape::Cuboid {
        half_extents: vec3(10.0, 0.5, 10.0),
    };
    for (name, ty, shape, position) in [
        (
            "Floor",
            RigidBodyType::Fixed,
            floor,
            vec3(0.0f32, -0.5, 0.0),
        ),
        (
            "Lower",
            RigidBodyType::Dynamic,
            sphere.clone(),
            vec3(0.0, 0.5, 0.0),
        ),
        ("Upper", RigidBodyType::Dynamic, sphere, vec3(0.2, 2.0, 0.1)),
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
    game
}

/// The state of [`falling_spheres`] after every command of one script, with
/// `pause` of real time before each.
fn scripted_run(pause: Duration) -> Vec<Value> {
    let mut player = Player::headless(falling_spheres(), VIEW);
    let press = json!([{"type": "key_press", "key": "W", "hold_frames": 3}]);
    let mut script = vec![json!({"cmd": "step_frames", "frames": 1}); 60];
    script.insert(20, json!({"cmd": "inject_input", "events": press}));
    script.insert(40, json!({"cmd": "wait_frames", "frames": 10}));
    let mut states = Vec::new();
    for command in script {
        std::thread::sleep(pause);
        player.ok(command);
        let mut state = Vec::new();
        for object in ["Lower", "Upper"] {
            let object = player.ok(json!({"cmd": "get_object", "object": object}));
            state.push(object["world_transform"].clone());
        }
        let counter = player.counter();
        state.push(json!([counter.updates, counter.updates_with_w]));
        states.push(state.into());
    }
    states
}

#[test]
fn a_script_gives_the_same_states_on_every_run() {
    let first = scripted_run(Duration::ZERO);
    let second = scripted_run(Duration::from_millis(7));
    assert_ne!(first[0][0], first[61][0], "the lower sphere was hit");
    assert_eq!(first[61][2], json!([74, 3]));
    for (step, (first, second)) in first.iter().zip(&second).enumerate() {
        assert_eq!(first, second, "after command {step}");
    }
}

/// An image over the left half of the view.
#[component(uuid = "9a1f3f0e-7f0b-4be2-9c39-3b1a1b7f64d5", hooks(Hud))]
#[derive(Default)]
struct HalfViewImage;

impl ComponentHud for HalfViewImage {
    fn build_hud(
        _this: HookTarget<Self>,
        _ctx: ComponentReadContext,
        _ui: &UiContext,
        viewport: UiRect,
    ) -> Option<Element> {
        Some(
            image("engine/textures/red")
                .width(UiLength::Px(viewport.width() / 2.0))
                .height(UiLength::Px(viewport.height()))
                // An image is tinted with its text color.
                .style(StylePatch::default().text_color(UiColor::WHITE)),
        )
    }
}

#[test]
fn the_first_screenshot_shows_the_hud_images_and_the_sky() {
    let assets = TestAssets::engine();
    let mut game = GameContext::new(assets.registries());
    let sky = game
        .registries
        .assets()
        .asset_id("engine/skyboxes/prefab_studio")
        .expect("the engine has a sky");
    let scene = game.scenes.current_scene_mut();
    let hud = scene.create(named("Hud"), None);
    scene.add_component(hud, HalfViewImage);
    let camera = scene.create(named("Camera"), None);
    let clear_color = egui::Color32::from_rgb(0, 200, 0);
    let view = ComponentCamera {
        clear_color,
        ..Default::default()
    };
    scene.add_component(camera, view);
    let light = ComponentSkyLight {
        skybox: AssetRef::<Skybox>::from_id(sky),
        ..Default::default()
    };
    scene.add_component(camera, light);
    let mut player = Player::headless(game, VIEW);

    let path = player.directory.join("shot.png");
    let shot = json!({"cmd": "screenshot", "target": "game", "path": path, "size": [640, 360]});
    player.ok(shot);

    let shot = ::image::open(&path).unwrap().to_rgba8();
    assert_eq!(shot.dimensions(), (640, 360));
    let red = ::image::open(assets.engine_root().join("engine/textures/red.png")).unwrap();
    let red = red.to_rgba8().get_pixel(0, 0).0;
    for (x, y) in [(5, 5), (160, 180), (310, 350)] {
        let pixel = shot.get_pixel(x, y).0;
        let differs = pixel.iter().zip(red).any(|(a, b)| a.abs_diff(b) > 2);
        assert!(
            !differs,
            "the image shows {pixel:?}, not {red:?}, at {x}, {y}"
        );
    }
    let [r, g, b, _] = shot.get_pixel(480, 180).0;
    assert!(
        !(g > 150 && r < 100 && b < 100),
        "the sky covers the clear color, not {r} {g} {b}"
    );
    assert_eq!(player.counter().updates, 0, "a capture advances nothing");
}

#[test]
fn a_game_nothing_could_advance_is_refused() {
    let port = Some(OsStr::new("0"));
    assert_eq!(check_remote_control(None, port), Ok(()));
    assert_eq!(check_remote_control(Some(BuildKind::Debug), port), Ok(()));
    let error = check_remote_control(None, None).unwrap_err();
    assert!(error.contains("needs CALYX_REMOTE_PORT"), "{error}");
    let error = check_remote_control(Some(BuildKind::Release), port).unwrap_err();
    assert!(error.contains("a release package cannot"), "{error}");
}

#[test]
fn a_machine_without_a_gpu_is_told_so() {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::empty(),
        ..Default::default()
    });
    let error = headless_render_context(&instance).err().unwrap();
    assert!(error.starts_with("no usable GPU"), "{error}");
}

#[test]
fn the_environment_asks_for_a_headless_player() {
    assert!(requested(Some(OsStr::new("1"))));
    for value in [None, Some(OsStr::new("")), Some(OsStr::new("0"))] {
        assert!(!requested(value), "{value:?}");
    }
}
