//! A scene drawn from a `.cxassets` file against the same scene drawn from
//! the asset folders.

use super::*;
use crate::assets::{AssetFiles, AssetRegistry, AssetSelection};

/// The first frame a new renderer draws of the sandbox's line-up of props, seen
/// by its main camera. That scene has no water, whose draws come in another
/// order in each renderer, and no swaying grass, so a frame always has the same
/// pixels.
fn props_frame(context: &Registries) -> image::RgbaImage {
    const SIZE: (u32, u32) = (640, 360);
    let assets = context.assets();
    // A renderer loads the sky in the background and lights the scene once it
    // is there, so without this a frame depends on how fast the sky loads.
    assets
        .load::<Skybox>("shared/skyboxes/industrial_sunset_puresky_4k")
        .expect("the scene's sky loads");
    let scene = assets
        .load::<Scene>("lookdev/tank_direction")
        .expect("the scene loads");
    let mut scene = scene.write();
    scene.prepare();
    let (object, component) = scene.main_camera().expect("the scene has a camera");
    let camera = component.camera(SIZE.0 as f32 / SIZE.1 as f32);
    let transform = scene.world_transform(object);
    let mut renderer = renderer(context, 4, SIZE);
    renderer.render_scene_base(&SceneView::new(&camera, &transform), &scene, None, None);
    renderer.finalize_scene();
    read_scene_texture(&renderer, context.render_context())
}

#[test]
fn a_sandbox_scene_draws_the_same_from_folders_and_from_an_archive() {
    let assets = TestAssets::game().copied();
    let roots = vec![assets.sandbox_root().into(), assets.engine_root().into()];
    let folders = test_registries_with_assets(roots);
    let path = assets.engine_root().with_file_name("game.cxassets");
    let selection = AssetSelection::default();
    folders
        .assets()
        .write_archive(&path, &selection, None)
        .unwrap();
    // The first frame computes the sky's maps and the second reuses them.
    let from_folders = [props_frame(&folders), props_frame(&folders)];
    // Nothing may still come from the folders.
    std::fs::remove_dir_all(assets.sandbox_root()).unwrap();
    std::fs::remove_dir_all(assets.engine_root()).unwrap();

    let types = Registries::host_types();
    let files = AssetFiles::packaged(&path, None, None).unwrap();
    let archive = AssetRegistry::new(files, folders.render_context().clone(), types).unwrap();
    let archive = archive.registries();
    let from_archive = [props_frame(&archive), props_frame(&archive)];

    for (folder, archive) in from_folders.iter().zip(&from_archive) {
        let colors: std::collections::HashSet<_> = folder.pixels().collect();
        assert!(colors.len() > 1000, "the frame shows the props");
        let pixels = folder.pixels().zip(archive.pixels());
        let differing = pixels.filter(|(folder, archive)| folder != archive);
        assert_eq!(differing.count(), 0, "pixels differ");
    }
}
