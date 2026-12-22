use super::{
    native_options, player_icon, player_scene, present_mode, profile_file, renderer_options,
    window_pixels,
};
use crate::component::ComponentCamera;
use crate::math::Transform;
use crate::registries::Registries;
use crate::render::{ReadbackPoll, SceneRenderer, SceneRendererOptions};
use crate::scene::Scene;
use crate::test_support::{SceneBuilder, TestAssets};
use calyx_project::Project;
use egui::Color32;
use egui_wgpu::wgpu;
use std::ffi::OsStr;
use std::path::PathBuf;

fn project_directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../sandbox")
}

#[test]
fn player_opens_the_scene_the_environment_names_over_the_startup_scene() {
    let settings = Project::load(project_directory()).unwrap();
    assert_eq!(
        player_scene(&settings, None),
        settings.startup_scene_path(),
        "without a scene named, the startup scene"
    );
    assert_eq!(
        player_scene(&settings, Some(OsStr::new(""))),
        settings.startup_scene_path()
    );
    assert_eq!(
        player_scene(
            &settings,
            Some(OsStr::new("assets/game/scenes/arena.cxscene"))
        ),
        Some(project_directory().join("assets/game/scenes/arena.cxscene"))
    );
}

#[test]
fn player_appends_profiles_to_the_file_the_environment_names() {
    assert_eq!(profile_file(None), None);
    assert_eq!(profile_file(Some(OsStr::new("1"))), None);
    assert_eq!(profile_file(Some(OsStr::new(""))), None);
    assert_eq!(
        profile_file(Some(OsStr::new("logs/profile.jsonl"))),
        Some(PathBuf::from("logs/profile.jsonl"))
    );
}

#[test]
fn player_waits_for_vsync_unless_the_environment_turns_it_off() {
    assert_eq!(present_mode(None), wgpu::PresentMode::AutoVsync);
    assert_eq!(
        present_mode(Some(OsStr::new("1"))),
        wgpu::PresentMode::AutoVsync
    );
    assert_eq!(
        present_mode(Some(OsStr::new("0"))),
        wgpu::PresentMode::AutoNoVsync
    );
}

#[test]
fn player_sizes_its_window_in_pixels_the_environment_names() {
    assert_eq!(window_pixels(None), None);
    assert_eq!(
        window_pixels(Some(OsStr::new("1920x1080"))),
        Some((1920, 1080))
    );
    assert_eq!(window_pixels(Some(OsStr::new("800X600"))), Some((800, 600)));
    for invalid in ["", "1920", "0x1080", "1920x", "wide x tall", "-1x5"] {
        assert_eq!(window_pixels(Some(OsStr::new(invalid))), None, "{invalid}");
    }
}

#[test]
fn player_renders_without_the_editor_grid_or_gizmos() {
    let options = renderer_options();
    assert!(!options.grid);
    assert!(options.gizmos.is_none());
}

#[test]
fn player_draws_no_object_ids() {
    assert!(!renderer_options().object_ids);
}

#[test]
fn player_renders_one_sample_per_pixel_as_the_game_panel_does() {
    assert_eq!(renderer_options().samples, 1);
}

#[test]
fn player_renders_shadows() {
    assert!(renderer_options().shadows);
}

/// A scene holding only a camera that clears to `clear_color`: no sky light
/// and no meshes, so every pixel shows the clear color.
fn camera_scene(registries: &Registries, clear_color: Color32) -> Scene {
    let mut builder = SceneBuilder::new(registries.clone());
    let camera = builder.spawn("camera");
    builder.add_component(
        camera,
        ComponentCamera {
            clear_color,
            ..Default::default()
        },
    );
    builder.finish()
}

fn scene_renderer(registries: &Registries, options: SceneRendererOptions) -> SceneRenderer {
    SceneRenderer::new(registries, options, (16, 16)).expect("scene renderer should load")
}

fn center_pixel(registries: &Registries, renderer: &SceneRenderer) -> [u8; 4] {
    let render_context = registries.render_context();
    let mut readback = renderer
        .submit_scene_texture_readback()
        .expect("scene texture has a size");
    loop {
        let _ = render_context.device().poll(wgpu::Maintain::Wait);
        match readback.try_finish(&render_context) {
            ReadbackPoll::Pending => continue,
            ReadbackPoll::Ready(image) => return image.get_pixel(8, 8).0,
            ReadbackPoll::Failed(error) => panic!("scene readback failed: {error}"),
        }
    }
}

/// The pixel a renderer told to clear to `clear_color` shows, which
/// includes the tone mapping the clear color goes through.
fn cleared_pixel(registries: &Registries, clear_color: Color32) -> [u8; 4] {
    let options = SceneRendererOptions {
        clear_color,
        ..renderer_options()
    };
    let mut renderer = scene_renderer(registries, options);
    let scene = camera_scene(registries, Color32::BLACK);
    let camera = ComponentCamera::default().camera(1.0);
    renderer.render_scene_base(&camera, &Transform::default(), &scene, None, None);
    renderer.finalize_scene();
    center_pixel(registries, &renderer)
}

#[test]
fn player_clears_to_the_main_cameras_color_each_frame() {
    // Kept until the end: dropping it deletes the assets.
    let assets = TestAssets::engine();
    let registries = assets.registries();
    let mut renderer = scene_renderer(&registries, renderer_options());
    let black = cleared_pixel(&registries, Color32::BLACK);

    // One renderer draws both, so the second color replaces the first.
    for clear_color in [
        Color32::from_rgb(27, 39, 56),
        Color32::from_rgb(200, 120, 40),
    ] {
        let scene = camera_scene(&registries, clear_color);
        assert!(renderer.render_main_camera(None, &scene, None, 1.0));
        let pixel = center_pixel(&registries, &renderer);
        assert_eq!(pixel, cleared_pixel(&registries, clear_color));
        assert_ne!(pixel, black, "{clear_color:?} should not show as black");
    }
}

#[test]
fn player_reads_startup_scene_and_window_from_sandbox_project() {
    let settings = Project::load(project_directory()).unwrap();

    let startup_scene = settings.startup_scene_path().unwrap();
    assert_eq!(
        startup_scene,
        project_directory().join("assets/showcase/main/showcase.cxscene")
    );
    assert!(startup_scene.is_file(), "{}", startup_scene.display());

    let options = native_options(&settings, player_icon(&settings));
    assert_eq!(
        options.viewport.inner_size,
        Some(egui::vec2(
            settings.window().width as f32,
            settings.window().height as f32
        ))
    );
    assert!(!options.persist_window);
    assert_eq!(
        options.viewport.app_id.as_deref(),
        Some(super::PLAYER_APP_ID)
    );
    assert_eq!(
        settings.window().icon,
        None,
        "the sandbox uses the Calyx icon"
    );
    assert_eq!(options.viewport.icon, Some(crate::runtime::calyx_icon()));
}

#[test]
fn player_reads_the_demo_projects_own_startup_scene() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../demos");
    let settings = Project::load(&root).unwrap();

    assert_eq!(settings.assets_directory(), root.join("assets"));
    let startup_scene = settings.startup_scene_path().unwrap();
    assert_eq!(startup_scene, root.join("assets/rpg_poly/rpg_poly.cxscene"));
    assert!(startup_scene.is_file(), "{}", startup_scene.display());
    assert_eq!(
        native_options(&settings, player_icon(&settings))
            .viewport
            .inner_size,
        Some({
            let (width, height) = settings.window().size_or_default();
            egui::vec2(width as f32, height as f32)
        })
    );
}
