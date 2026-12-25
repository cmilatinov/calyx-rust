use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::epaint::mutex::RwLock;
use egui_wgpu::wgpu;

use super::{
    register, resolve_image_key, HudTextures, MissingHudImage, UiImage, UiTextureBackend,
    EVICT_AFTER_FRAMES,
};
use crate::assets::texture::Texture;
use crate::assets::AssetRegistry;
use crate::test_support::TestAssets;
use crate::ui::RendererTextures;

/// What the fake renderer was asked to do.
#[derive(Default)]
struct Calls {
    registered: Vec<egui::TextureId>,
    freed: Vec<egui::TextureId>,
}

#[derive(Clone, Default)]
struct FakeRenderer(Arc<Mutex<Calls>>);

impl UiTextureBackend for FakeRenderer {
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
fn frame(textures: &mut HudTextures, assets: &AssetRegistry, key: &str) -> UiImage {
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
            UiImage::Texture(id) => return id,
            UiImage::Loading => {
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
    let red = assets.asset_id("engine/textures/red").unwrap();

    assert_eq!(resolve_image_key(assets, "engine/textures/red"), Ok(red));
    assert_eq!(resolve_image_key(assets, &red.to_string()), Ok(red));
    assert_eq!(
        resolve_image_key(assets, "engine/materials/default"),
        Err(MissingHudImage::NotATexture)
    );
    assert_eq!(
        resolve_image_key(assets, "engine/textures/nope"),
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

    let id = frame_until_loaded(&mut textures, assets, "engine/textures/red");
    for _ in 0..5 {
        assert_eq!(
            frame(&mut textures, assets, "engine/textures/red"),
            UiImage::Texture(id)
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

    let missing = frame(&mut textures, assets, "engine/textures/nope");
    let UiImage::Texture(missing) = missing else {
        panic!("a missing key paints at once, got {missing:?}");
    };
    for _ in 0..3 {
        assert_eq!(
            frame(&mut textures, assets, "engine/textures/nope"),
            UiImage::Texture(missing)
        );
        assert_eq!(
            frame(&mut textures, assets, "engine/materials/default"),
            UiImage::Texture(missing)
        );
    }
    // The fallback is the built-in missing texture, registered once for
    // every key that misses.
    assert_eq!(renderer.0.lock().unwrap().registered, vec![missing]);
    let mut warned: Vec<_> = textures.warned_keys().iter().cloned().collect();
    warned.sort();
    assert_eq!(
        warned,
        vec!["engine/materials/default", "engine/textures/nope"]
    );
}

#[test]
fn a_texture_no_frame_paints_is_freed() {
    let test_assets = TestAssets::engine();
    let registries = test_assets.registries();
    let assets = registries.assets();
    let (mut textures, renderer) = textures();

    let id = frame_until_loaded(&mut textures, assets, "engine/textures/red");
    for _ in 0..EVICT_AFTER_FRAMES {
        textures.begin_frame(assets);
    }
    assert!(renderer.0.lock().unwrap().freed.is_empty());
    textures.begin_frame(assets);
    assert_eq!(renderer.0.lock().unwrap().freed, vec![id]);
    assert_eq!(textures.registered_count(), 0);

    // Painted again, it is registered again; dropping the HUD frees it.
    let again = frame_until_loaded(&mut textures, assets, "engine/textures/red");
    drop(textures);
    assert_eq!(renderer.0.lock().unwrap().freed, vec![id, again]);
}

/// The width of the image `paint_over_dark` paints, in pixels.
const IMAGE_WIDTH: u32 = 4;
/// The background `paint_over_dark` paints the image over.
const DARK: [u8; 4] = [20, 20, 20, 255];

/// Paints the egui texture `id` with `renderer`, stretched over a
/// `width` by `height` `Rgba8Unorm` target cleared to [`DARK`], and reads the
/// target back row by row.
fn paint_over_dark(
    renderer: &RwLock<egui_wgpu::Renderer>,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    id: egui::TextureId,
    width: u32,
    height: u32,
) -> Vec<[u8; 4]> {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("hud_image_test_target"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width as f32, height as f32));
    let mut mesh = egui::Mesh::with_texture(id);
    mesh.add_rect_with_uv(
        rect,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );
    let primitives = [egui::ClippedPrimitive {
        clip_rect: rect,
        primitive: egui::epaint::Primitive::Mesh(mesh),
    }];
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [width, height],
        pixels_per_point: 1.0,
    };
    let mut encoder = device.create_command_encoder(&Default::default());
    let mut renderer = renderer.write();
    let commands = renderer.update_buffers(device, queue, &mut encoder, &primitives, &screen);
    {
        let dark = |channel: u8| f64::from(channel) / 255.0;
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("hud_image_test_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: dark(DARK[0]),
                            g: dark(DARK[1]),
                            b: dark(DARK[2]),
                            a: dark(DARK[3]),
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            })
            .forget_lifetime();
        renderer.render(&mut pass, &primitives, &screen);
    }
    let bytes_per_row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("hud_image_test_readback"),
        size: u64::from(bytes_per_row * height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        size,
    );
    queue.submit(commands.into_iter().chain([encoder.finish()]));
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |result| result.expect("map failed"));
    let _ = device.poll(wgpu::Maintain::Wait);
    let bytes = slice.get_mapped_range().to_vec();
    (0..height as usize)
        .flat_map(|row| {
            let start = row * bytes_per_row as usize;
            bytes[start..start + width as usize * 4]
                .chunks_exact(4)
                .map(|texel| texel.try_into().unwrap())
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn a_hud_image_paints_its_texture_as_straight_alpha() {
    let test_assets = TestAssets::engine();
    let registries = test_assets.registries();
    let render_context = registries.render_context();
    let (device, queue) = (render_context.device(), render_context.queue());
    // Columns of transparent white, half-transparent orange and opaque blue,
    // as straight alpha.
    let image =
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(IMAGE_WIDTH, 1, |x, _| {
            image::Rgba(match x {
                0 | 1 => [255, 255, 255, 0],
                2 => [200, 100, 50, 128],
                _ => [0, 0, 255, 255],
            })
        }));
    let texture =
        Texture::from_image(&registries, "test/straight_alpha", image).expect("the image uploads");
    let renderer = Arc::new(RwLock::new(egui_wgpu::Renderer::new(
        device,
        wgpu::TextureFormat::Rgba8Unorm,
        None,
        1,
        false,
    )));
    let mut backend = RendererTextures(renderer.clone());

    let (_copy, id) = register(&mut backend, registries.assets(), device, &texture)
        .expect("the texture registers");
    let painted = paint_over_dark(&renderer, device, queue, id, IMAGE_WIDTH, 1);

    // The transparent texels paint nothing, whatever color they store.
    assert_eq!(painted[0], DARK);
    assert_eq!(painted[1], DARK);
    // The half-transparent texel blends over the background by its alpha.
    let alpha = 128.0 / 255.0;
    let expected = [200.0, 100.0, 50.0]
        .map(|channel: f32| (channel * alpha + f32::from(DARK[0]) * (1.0 - alpha)).round() as u8);
    for (channel, want) in painted[2].into_iter().zip(expected) {
        assert!(
            channel.abs_diff(want) <= 2,
            "the half-transparent texel blends as straight alpha, got {:?}, expected {expected:?}",
            painted[2]
        );
    }
    assert_eq!(painted[3], [0, 0, 255, 255]);
}
