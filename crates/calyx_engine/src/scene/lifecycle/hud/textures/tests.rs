use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui_wgpu::wgpu;

use super::{
    resolve_image_key, HudImage, HudTextureBackend, HudTextures, MissingHudImage,
    EVICT_AFTER_FRAMES,
};
use crate::assets::AssetRegistry;
use crate::test_support::TestAssets;

/// What the fake renderer was asked to do.
#[derive(Default)]
struct Calls {
    registered: Vec<egui::TextureId>,
    freed: Vec<egui::TextureId>,
}

#[derive(Clone, Default)]
struct FakeRenderer(Arc<Mutex<Calls>>);

impl HudTextureBackend for FakeRenderer {
    fn register(&mut self, _device: &wgpu::Device, _view: &wgpu::TextureView) -> egui::TextureId {
        let mut calls = self.0.lock().unwrap();
        let id = egui::TextureId::User(calls.registered.len() as u64 + 1);
        calls.registered.push(id);
        id
    }

    fn free(&mut self, id: egui::TextureId) {
        self.0.lock().unwrap().freed.push(id);
    }
}

fn textures() -> (HudTextures, FakeRenderer) {
    let renderer = FakeRenderer::default();
    let mut textures = HudTextures::default();
    textures.set_backend(Box::new(renderer.clone()));
    (textures, renderer)
}

/// Paints `key` in one frame.
fn frame(textures: &mut HudTextures, assets: &AssetRegistry, key: &str) -> HudImage {
    textures.begin_frame(assets);
    textures.image(assets, assets.registries().render_context().device(), key)
}

/// Paints `key` frame after frame until its texture is loaded.
fn frame_until_loaded(
    textures: &mut HudTextures,
    assets: &AssetRegistry,
    key: &str,
) -> egui::TextureId {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match frame(textures, assets, key) {
            HudImage::Texture(id) => return id,
            HudImage::Loading => {
                assert!(Instant::now() < deadline, "`{key}` never loaded");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

#[test]
fn an_image_key_is_a_texture_name_or_id() {
    let test_assets = TestAssets::engine();
    let registries = test_assets.registries();
    let assets = registries.assets();
    let red = assets.asset_id("textures/red").unwrap();

    assert_eq!(resolve_image_key(assets, "textures/red"), Ok(red));
    assert_eq!(resolve_image_key(assets, &red.to_string()), Ok(red));
    assert_eq!(
        resolve_image_key(assets, "materials/default"),
        Err(MissingHudImage::NotATexture)
    );
    assert_eq!(
        resolve_image_key(assets, "textures/nope"),
        Err(MissingHudImage::NotFound)
    );
    assert_eq!(
        resolve_image_key(assets, &uuid::Uuid::new_v4().to_string()),
        Err(MissingHudImage::NotFound)
    );
}

#[test]
fn a_texture_is_registered_once_and_painted_every_frame() {
    let test_assets = TestAssets::engine();
    let registries = test_assets.registries();
    let assets = registries.assets();
    let (mut textures, renderer) = textures();

    let id = frame_until_loaded(&mut textures, assets, "textures/red");
    for _ in 0..5 {
        assert_eq!(
            frame(&mut textures, assets, "textures/red"),
            HudImage::Texture(id)
        );
    }
    assert_eq!(renderer.0.lock().unwrap().registered, vec![id]);
    assert_eq!(textures.registered_count(), 1);
    assert!(textures.warned_keys().is_empty());
}

#[test]
fn a_key_that_names_no_texture_paints_the_missing_texture_and_warns_once() {
    let test_assets = TestAssets::engine();
    let registries = test_assets.registries();
    let assets = registries.assets();
    let (mut textures, renderer) = textures();

    let missing = frame(&mut textures, assets, "textures/nope");
    let HudImage::Texture(missing) = missing else {
        panic!("a missing key paints at once, got {missing:?}");
    };
    for _ in 0..3 {
        assert_eq!(
            frame(&mut textures, assets, "textures/nope"),
            HudImage::Texture(missing)
        );
        assert_eq!(
            frame(&mut textures, assets, "materials/default"),
            HudImage::Texture(missing)
        );
    }
    // The fallback is the built-in missing texture, registered once for
    // every key that misses.
    assert_eq!(renderer.0.lock().unwrap().registered, vec![missing]);
    let mut warned: Vec<_> = textures.warned_keys().iter().cloned().collect();
    warned.sort();
    assert_eq!(warned, vec!["materials/default", "textures/nope"]);
}

#[test]
fn a_texture_no_frame_paints_is_freed() {
    let test_assets = TestAssets::engine();
    let registries = test_assets.registries();
    let assets = registries.assets();
    let (mut textures, renderer) = textures();

    let id = frame_until_loaded(&mut textures, assets, "textures/red");
    for _ in 0..EVICT_AFTER_FRAMES {
        textures.begin_frame(assets);
    }
    assert!(renderer.0.lock().unwrap().freed.is_empty());
    textures.begin_frame(assets);
    assert_eq!(renderer.0.lock().unwrap().freed, vec![id]);
    assert_eq!(textures.registered_count(), 0);

    // Painted again, it is registered again; dropping the HUD frees it.
    let again = frame_until_loaded(&mut textures, assets, "textures/red");
    drop(textures);
    assert_eq!(renderer.0.lock().unwrap().freed, vec![id, again]);
}
