use super::*;
use crate as calyx_engine;
use crate::assets::error::AssetError;
use crate::assets::mesh::Mesh;
use crate::assets::skybox::Skybox;
use crate::assets::texture::Texture;
use crate::assets::{AssetRef, LoadedAsset};
use crate::component;
use crate::component::{
    ColliderShape, ComponentCamera, ComponentCollider, ComponentEventContext, ComponentMesh,
    ComponentSkyLight, ComponentUpdate, HookTarget,
};
use crate::context::GameContext;
use crate::input::Input;
use crate::math::Color;
use crate::profiler::{self, CAPTURE};
use crate::render::{ReadbackPoll, SceneRenderer};
use crate::resource::Resources;
use crate::runtime::player::game::PlayerGame;
use crate::runtime::player::remote::tests::{Player, UpdateCounter};
use crate::runtime::player::{render_game, renderer_options};
use crate::test_support::{test_game_context, TestAssets};
use crate::utils::TypeUuid;
use egui::{Context, TextureId};
use egui_wgpu::wgpu;
use nalgebra_glm::vec3;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(60);
const CLEAR_COLOR: Color = Color::from_rgb(0, 200, 0);

/// An asset whose load lasts until [`open`] is called on its file.
struct GatedAsset;

impl TypeUuid for GatedAsset {
    fn type_uuid() -> Uuid {
        Uuid::from_u128(0x71c3_5e90_4a1d_4b6e_8d02_c5f7_19ab_3e64)
    }
}

impl Asset for GatedAsset {
    fn file_extensions() -> &'static [&'static str] {
        &["cxgated"]
    }

    fn from_file(_assets: &Registries, path: &Path) -> Result<LoadedAsset<Self>, AssetError> {
        let started = Instant::now();
        while !path.with_extension("open").exists() {
            assert!(started.elapsed() < TIMEOUT, "nothing opened the gate");
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(LoadedAsset::new(Self))
    }
}

fn open(gated: &Path) {
    std::fs::write(gated.with_extension("open"), "").unwrap();
}

/// Refers to any asset by its id.
#[component(uuid = "0b7f2f1e-5c39-4d0a-9f5e-6a1c8e4d7b20")]
#[derive(Default)]
struct Reference {
    asset: Uuid,
}

/// Replaces its scene, as it updates, with one that refers to the gated asset.
#[component(uuid = "3d1a7c52-8e46-4f0b-b1d9-52c60e7f9a18", hooks(Update))]
#[derive(Default)]
struct SceneSwap {}

impl ComponentUpdate for SceneSwap {
    fn update(
        _this: HookTarget<Self>,
        ctx: ComponentEventContext,
        _resources: &mut Resources,
        _input: &Input,
    ) {
        let mut scene = ctx.registries.scene();
        add_reference(&mut scene, id(ctx.registries, "gated"));
        *ctx.scene = scene;
    }
}

/// The engine's assets, with a [`GatedAsset`] named `gated`.
fn gated_assets() -> (TestAssets, Registries, PathBuf) {
    let assets = TestAssets::engine().copied();
    let file = assets.engine_root().join("gated.cxgated");
    std::fs::write(&file, "").unwrap();
    let registries = assets.registries();
    registries.assets().register_asset_type::<GatedAsset>();
    registries.assets().build_meta().unwrap();
    (assets, registries, file)
}

fn id(registries: &Registries, name: &str) -> Uuid {
    let id = registries.assets().asset_id(name);
    id.unwrap_or_else(|| panic!("{name} is an asset"))
}

fn add_reference(scene: &mut Scene, asset: Uuid) {
    let object = scene.create(None, None);
    scene.add_component(object, Reference { asset });
}

/// Adds a camera with a green background, a sky light with `skybox`, and a
/// sphere in the middle of the view that the sky lights.
fn add_sky_view(scene: &mut Scene, registries: &Registries, skybox: Uuid) {
    let camera = scene.create(None, None);
    let view = ComponentCamera {
        clear_color: CLEAR_COLOR,
        ..Default::default()
    };
    scene.add_component(camera, view);
    let light = ComponentSkyLight {
        skybox: AssetRef::<Skybox>::from_id(skybox),
        ..Default::default()
    };
    scene.add_component(camera, light);
    let sphere = scene.create(None, None);
    scene.set_world_transform(sphere, nalgebra_glm::translation(&vec3(0.0, 0.0, 4.0)));
    let mesh = ComponentMesh {
        mesh: AssetRef::from_id(id(registries, "engine/meshes/sphere")),
        material: AssetRef::from_id(id(registries, "engine/materials/default")),
        ..Default::default()
    };
    scene.add_component(sphere, mesh);
}

/// Runs one frame of `game` as the window does. Returns whether it showed the
/// scene.
fn frame(game: &mut PlayerGame) -> bool {
    let mut shown = false;
    let _ = Context::default().run(Default::default(), |ctx| {
        shown = game.update(ctx, TextureId::default(), false);
    });
    shown
}

/// Runs frames until one shows the scene, and returns how many did not.
fn frames_until_shown(game: &mut PlayerGame) -> usize {
    let started = Instant::now();
    let mut waited = 0;
    while !frame(game) {
        waited += 1;
        assert!(started.elapsed() < TIMEOUT, "the scene never started");
        std::thread::sleep(Duration::from_millis(1));
    }
    waited
}

/// Renders the frame `game` is in, as the window does.
fn render(game: &PlayerGame, renderer: &mut SceneRenderer) -> image::RgbaImage {
    let game = game.context();
    let render_context = game.registries.render_context();
    assert!(render_game(
        renderer,
        game,
        (96, 96),
        1.0,
        false,
        &Default::default()
    ));
    let mut readback = renderer.submit_scene_texture_readback().unwrap();
    loop {
        let _ = render_context.device().poll(wgpu::Maintain::Wait);
        match readback.try_finish(render_context) {
            ReadbackPoll::Pending => continue,
            ReadbackPoll::Ready(image) => break image,
            ReadbackPoll::Failed(error) => panic!("scene readback failed: {error}"),
        }
    }
}

fn renderer(registries: &Registries) -> SceneRenderer {
    SceneRenderer::new(registries, renderer_options(), (96, 96)).unwrap()
}

fn is_clear_color(image: &image::RgbaImage, x: u32, y: u32) -> bool {
    let [r, g, b, _] = image.get_pixel(x, y).0;
    g > 150 && r < 100 && b < 100
}

/// How far the image's most different channel is from `other`'s.
fn difference(image: &image::RgbaImage, other: &image::RgbaImage) -> u8 {
    let channels = image.as_raw().iter().zip(other.as_raw());
    channels.map(|(a, b)| a.abs_diff(*b)).max().unwrap()
}

#[test]
fn the_first_frame_of_a_scene_has_its_sky_and_its_light() {
    let assets = TestAssets::engine();
    let registries = assets.registries();
    let skybox = id(&registries, "engine/skyboxes/prefab_studio");
    let mut game = GameContext::new(registries.clone());
    add_sky_view(game.scenes.current_scene_mut(), &registries, skybox);
    let mut renderer = renderer(&registries);
    let mut game = PlayerGame::new(game, None);

    let waited = frames_until_shown(&mut game);

    assert!(waited > 0, "the window kept running while the sky loaded");
    let first = render(&game, &mut renderer);
    assert!(!is_clear_color(&first, 2, 2), "the sky is behind the scene");
    let sphere = first.get_pixel(48, 48).0;
    assert!(sphere[..3].iter().any(|c| *c > 40), "lit: {sphere:?}");
    std::thread::sleep(Duration::from_millis(100));
    for _ in 0..3 {
        assert!(frame(&mut game));
        let later = render(&game, &mut renderer);
        let difference = difference(&first, &later);
        assert!(difference <= 1, "a later frame differs by {difference}");
    }
}

#[test]
fn a_scene_loaded_later_waits_for_its_sky_too() {
    let assets = TestAssets::engine();
    let registries = assets.registries();
    let mut renderer = renderer(&registries);
    let mut game = PlayerGame::new(GameContext::new(registries.clone()), None);
    assert_eq!(frames_until_shown(&mut game), 0, "an empty scene is ready");

    let mut scene = registries.scene();
    let skybox = id(&registries, "engine/skyboxes/prefab_studio");
    add_sky_view(&mut scene, &registries, skybox);
    let scene = AssetHandle::new(scene);
    game.context_mut().scenes.load_scene(scene.readonly());

    assert!(frames_until_shown(&mut game) > 0);
    let first = render(&game, &mut renderer);
    assert!(!is_clear_color(&first, 2, 2), "the sky is behind the scene");
}

#[test]
fn a_broken_or_missing_asset_does_not_keep_a_scene_from_starting() {
    let assets = TestAssets::engine().copied();
    let broken = assets.engine_root().join("broken.hdr");
    std::fs::write(broken, "not a picture").unwrap();
    let registries = assets.registries();
    let missing = Uuid::from_u128(0x828);
    for skybox in [id(&registries, "broken"), missing] {
        let mut game = GameContext::new(registries.clone());
        add_sky_view(game.scenes.current_scene_mut(), &registries, skybox);
        let mut renderer = renderer(&registries);
        let mut game = PlayerGame::new(game, None);

        frames_until_shown(&mut game);

        assert!(is_clear_color(&render(&game, &mut renderer), 2, 2));
        let load = registries
            .assets()
            .load_by_id_in_background::<Skybox>(skybox);
        assert!(matches!(load, BackgroundLoad::Failed(_)), "{load:?}");
    }
}

/// A scene whose [`UpdateCounter`] refers to nothing, beside a reference to
/// the gated asset.
fn gated_game(registries: &Registries) -> GameContext {
    let mut game = GameContext::new(registries.clone());
    let gated = id(registries, "gated");
    let scene = game.scenes.current_scene_mut();
    add_reference(scene, gated);
    let counter = scene.create(None, None);
    scene.add_component(counter, UpdateCounter::default());
    game
}

fn updates(game: &GameContext) -> u32 {
    let scene = game.scenes.current_scene();
    let mut counters = scene.objects_with::<UpdateCounter>();
    let counter = counters.next().unwrap();
    scene
        .read_component::<UpdateCounter, _, _>(counter, |counter| counter.updates)
        .unwrap()
}

#[test]
fn frames_go_on_and_the_scene_holds_still_while_an_asset_loads() {
    let (_assets, registries, gated) = gated_assets();
    let mut game = PlayerGame::new(gated_game(&registries), None);

    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(500) {
        // The gate is closed, so waiting for the asset here would hang.
        assert!(!frame(&mut game));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(updates(game.context()), 0);
    open(&gated);
    frames_until_shown(&mut game);

    assert_eq!(updates(game.context()), 1);
    let step = game.context().resources.time.delta_time();
    assert!(step < 0.25, "the first update is {step} s long");
}

#[test]
fn the_mouse_is_free_while_a_scene_loads() {
    let (_assets, registries, gated) = gated_assets();
    let mut game = PlayerGame::new(GameContext::new(registries.clone()), None);
    let is_captured = |game: &PlayerGame| game.context().resources.input.mouse_is_captured();
    game.context_mut().resources.input.capture_mouse();
    assert!(frame(&mut game));
    assert!(is_captured(&game));

    let mut scene = registries.scene();
    add_reference(&mut scene, id(&registries, "gated"));
    let scene = AssetHandle::new(scene);
    game.context_mut().scenes.load_scene(scene.readonly());
    assert!(!frame(&mut game));
    assert!(!is_captured(&game));
    open(&gated);
}

#[test]
fn frames_that_load_a_scene_are_not_among_the_slowest() {
    let _capture = CAPTURE.lock();
    let (_assets, registries, gated) = gated_assets();
    let mut game = GameContext::new(registries.clone());
    let scene = game.scenes.current_scene_mut();
    let swap = scene.create(None, None);
    scene.add_component(swap, SceneSwap::default());
    let mut game = PlayerGame::new(game, None);
    let slowest = || {
        let frames = profiler::slowest_frames();
        let mut frames: Vec<u64> = frames.iter().map(|frame| frame.index).collect();
        frames.sort_unstable();
        frames
    };
    let request = profiler::request_capture();
    profiler::new_frame();

    // The first frame shows the first scene, and its update swaps it.
    assert!(!frame(&mut game));
    profiler::new_frame();
    assert!(!frame(&mut game));
    open(&gated);
    while !frame(&mut game) {
        std::thread::sleep(Duration::from_millis(1));
        profiler::new_frame();
    }
    // That was the first frame that showed the second scene.
    profiler::new_frame();
    assert_eq!(slowest(), [0u64; 0]);

    let loaded = profiler::current_frame();
    assert!(frame(&mut game));
    profiler::new_frame();
    assert_eq!(slowest(), [loaded]);
    drop(request);
    profiler::new_frame();
}

#[test]
fn a_client_joins_a_session_while_an_asset_loads() {
    let (_assets, registries, gated) = gated_assets();
    let mut host = test_game_context();
    let address = "127.0.0.1:0".parse().unwrap();
    host.resources.network.host(address).unwrap();
    let mut client = gated_game(&registries);
    let address = host.resources.network.host_addr().unwrap();
    client.resources.network.connect(address).unwrap();
    let mut client = PlayerGame::new(client, None);

    let started = Instant::now();
    while !client.context().resources.network.is_connected() {
        assert!(started.elapsed() < TIMEOUT, "the client never connected");
        host.update();
        assert!(!frame(&mut client), "the asset is still loading");
        std::thread::sleep(Duration::from_millis(1));
    }
    open(&gated);
}

#[test]
fn a_headless_game_spends_none_of_its_frames_on_loading() {
    let (_assets, registries, gated) = gated_assets();
    let opener = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        open(&gated);
    });
    let mut game = GameContext::new(registries.clone());
    add_reference(game.scenes.current_scene_mut(), id(&registries, "gated"));
    let mut player = Player::headless(game, (320, 200));

    player.ok(json!({"cmd": "step_frames", "frames": 3}));

    assert_eq!(player.counter().updates, 3);
    let time = player.game().resources.time.time();
    assert!((time - 3.0 / 60.0).abs() < 1e-12, "{time}");
    opener.join().unwrap();
}

/// A game whose first update changes to a scene with the gated asset.
fn swapping_game(registries: &Registries) -> GameContext {
    let mut game = GameContext::new(registries.clone());
    let scene = game.scenes.current_scene_mut();
    let object = scene.create(None, None);
    scene.add_component(object, SceneSwap::default());
    game
}

#[test]
fn a_scene_that_an_update_changes_to_does_not_show_before_its_assets_load() {
    let (_assets, registries, gated) = gated_assets();
    let mut game = PlayerGame::new(swapping_game(&registries), None);

    for _ in 0..3 {
        assert!(!frame(&mut game), "the new scene's asset still loads");
    }
    open(&gated);

    frames_until_shown(&mut game);
}

#[test]
fn a_headless_game_answers_after_an_update_changes_its_scene() {
    let (_assets, registries, gated) = gated_assets();
    let opener = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        open(&gated);
    });

    let mut player = Player::headless(swapping_game(&registries), (320, 200));

    player.ok(json!({"cmd": "step_frames", "frames": 1}));
    player.ok(json!({"cmd": "ping"}));
    opener.join().unwrap();
}

#[test]
fn a_remote_command_waits_for_the_scene() {
    let (_assets, registries, gated) = gated_assets();
    let mut game = GameContext::new(registries.clone());
    add_reference(game.scenes.current_scene_mut(), id(&registries, "gated"));
    let mut player = Player::with_game(game);
    for _ in 0..20 {
        player.frame();
    }
    open(&gated);

    player.ok(json!({"cmd": "step_frames", "frames": 3}));

    // The game may run some frames before the command arrives, and none of
    // the three may be one that only waited.
    let updates = player.counter().updates;
    assert!(updates >= 3, "{updates}");
}

#[test]
fn an_asset_loads_with_the_assets_it_refers_to() {
    let assets = TestAssets::engine().copied();
    let registries = assets.registries();
    let red = id(&registries, "engine/textures/red");
    let shader = id(&registries, "engine/shaders/mesh/pbr");
    let material = json!({"shader": shader, "variables": [{
        "group": 3, "binding": 0, "offset": null, "name": "texture_diffuse", "span": null,
        "value": {"Texture2D": {"Asset": red}},
    }]});
    let file = assets.engine_root().join("red.cxmat");
    std::fs::write(file, material.to_string()).unwrap();
    registries.assets().build_meta().unwrap();
    let mut scene = registries.scene();
    let object = scene.create(None, None);
    let mesh = ComponentMesh {
        material: AssetRef::from_id(id(&registries, "red")),
        ..Default::default()
    };
    scene.add_component(object, mesh);
    let teapot = id(&registries, "engine/meshes/teapot");
    let collider = ComponentCollider {
        shape: ColliderShape::ConvexHull {
            mesh: AssetRef::from_id(teapot),
        },
        ..Default::default()
    };
    scene.add_component(object, collider);
    let loaded = |registries: &Registries| {
        let assets = registries.assets();
        (
            assets.loaded_by_id::<Texture>(red).is_some(),
            assets.loaded_by_id::<Mesh>(teapot).is_some(),
        )
    };
    assert_eq!(loaded(&registries), (false, false));

    let mut scene_assets = SceneAssets::default();
    let started = Instant::now();
    while !scene_assets.poll(&scene, &registries) {
        assert!(started.elapsed() < TIMEOUT);
        std::thread::sleep(Duration::from_millis(1));
    }

    assert_eq!(loaded(&registries), (true, true));
}
