//! Screenshots of the game view, for the editor and the player: the size a
//! capture may have, the scene's HUD painted offscreen at that size, and the
//! PNG written at the end.

use super::runtime::CommandError;
use crate::render::RenderContext;
use crate::scene::{Scene, SceneHud};
use crate::ui::UiInput;
use calyx_remote_protocol::response::ScreenshotResponse;
use calyx_remote_protocol::{CaptureTarget, ErrorKind};
use egui::epaint::mutex::RwLock;
use egui_wgpu::wgpu;
use std::path::Path;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

/// The largest width or height a game capture renders at, unless the GPU's
/// texture limit is lower.
const MAX_CAPTURE_DIMENSION: u32 = 8192;

/// How long a capture waits for the HUD's images, from when it first finds one
/// still loading. Time a pass spends waiting for the GPU before that does not count.
const HUD_IMAGE_DEADLINE: Duration = Duration::from_secs(10);

/// The size a capture of `target` asks for, if any. Only a capture of the
/// game may ask for one, with 2 to 8192 pixels on each side, or up to
/// `device_limit` when that is lower.
pub fn requested_capture_size(
    target: CaptureTarget,
    size: Option<[u32; 2]>,
    device_limit: u32,
) -> Result<Option<(u32, u32)>, CommandError> {
    let Some([width, height]) = size else {
        return Ok(None);
    };
    if target != CaptureTarget::Game {
        return Err((
            ErrorKind::BadRequest,
            "a capture size is only for the game target; use `--target game`".to_string(),
        ));
    }
    let max_dimension = MAX_CAPTURE_DIMENSION.min(device_limit);
    let in_range = |side: u32| (2..=max_dimension).contains(&side);
    if !in_range(width) || !in_range(height) {
        return Err((
            ErrorKind::BadRequest,
            format!(
                "cannot capture the game view at {width}x{height}: width and height must each be 2 to {max_dimension} pixels"
            ),
        ));
    }
    Ok(Some((width, height)))
}

/// The error of a game capture of a scene that no camera shows.
pub fn no_camera_error() -> CommandError {
    (
        ErrorKind::BadRequest,
        "the scene has no enabled camera to render the game view from".to_string(),
    )
}

/// Egui paints into an 8-bit target that is not sRGB-aware, as it paints the
/// window, so the layer holds gamma-space colors with premultiplied
/// alpha.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const BYTES_PER_PIXEL: u32 = 4;

/// Paints the HUD with its own egui context, renderer and HUD state, so a
/// capture leaves the host's HUD and egui pass untouched.
/// The HUD registers its image textures with that renderer.
#[derive(Default)]
pub struct HudCapture {
    ctx: egui::Context,
    hud: SceneHud,
    renderer: Option<Arc<RwLock<egui_wgpu::Renderer>>>,
}

impl HudCapture {
    /// Paints `scene`'s HUD over a game view of `size` physical pixels at
    /// `pixels_per_point`, as the host would at that size, and reads it back,
    /// waiting for its images to load. Returns `None` when the scene paints
    /// no HUD.
    pub fn paint(
        &mut self,
        render_context: &RenderContext,
        scene: &Scene,
        size: (u32, u32),
        pixels_per_point: f32,
    ) -> Result<Option<image::RgbaImage>, String> {
        self.paint_within(
            render_context,
            scene,
            size,
            pixels_per_point,
            HUD_IMAGE_DEADLINE,
        )
    }

    fn paint_within(
        &mut self,
        render_context: &RenderContext,
        scene: &Scene,
        (width, height): (u32, u32),
        pixels_per_point: f32,
        image_deadline: Duration,
    ) -> Result<Option<image::RgbaImage>, String> {
        let Self { ctx, hud, renderer } = self;
        let device = render_context.device();
        let queue = render_context.queue();
        let renderer = renderer.get_or_insert_with(|| {
            let renderer = Arc::new(RwLock::new(egui_wgpu::Renderer::new(
                device, FORMAT, None, 1, false,
            )));
            hud.set_renderer(renderer.clone());
            renderer
        });

        let rect = egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width as f32, height as f32) / pixels_per_point,
        );
        let mut raw_input = egui::RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        };
        raw_input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(pixels_per_point);

        // The HUD's fonts are added during a pass and only take effect on the
        // next one, so no pass before the second is the one painted.
        let mut loading_since = None;
        let mut output = None;
        let mut passes = 0;
        while passes < 2 || hud.images_loading() {
            if passes >= 2 {
                let since = *loading_since.get_or_insert_with(Instant::now);
                if since.elapsed() > image_deadline {
                    return Err("the HUD's images did not load in time".to_string());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            passes += 1;
            let pass = ctx.run(raw_input.clone(), |ctx| {
                let painter = ctx.layer_painter(egui::LayerId::background());
                // Shows the HUD at rest, with every animation at its end.
                let input = UiInput {
                    delta_time: f32::INFINITY,
                    ..Default::default()
                };
                hud.paint(scene, &painter, rect, input);
            });
            let mut renderer = renderer.write();
            for (id, delta) in &pass.textures_delta.set {
                renderer.update_texture(device, queue, *id, delta);
            }
            if let Some(previous) = output.replace(pass) {
                free_textures(&mut renderer, &previous);
            }
        }
        let output = output.expect("at least two passes ran");
        let primitives = ctx.tessellate(output.shapes.clone(), output.pixels_per_point);
        let mut renderer = renderer.write();
        let renderer = &mut *renderer;
        let image = if primitives.is_empty() {
            None
        } else {
            Some(render(
                device,
                queue,
                renderer,
                &primitives,
                (width, height),
                output.pixels_per_point,
            )?)
        };
        free_textures(renderer, &output);
        Ok(image)
    }
}

fn free_textures(renderer: &mut egui_wgpu::Renderer, output: &egui::FullOutput) {
    for id in &output.textures_delta.free {
        renderer.free_texture(id);
    }
}

/// Renders `primitives` into a transparent target and reads it back,
/// blocking until the GPU is done.
fn render(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut egui_wgpu::Renderer,
    primitives: &[egui::ClippedPrimitive],
    (width, height): (u32, u32),
    pixels_per_point: f32,
) -> Result<image::RgbaImage, String> {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("hud_capture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [width, height],
        pixels_per_point,
    };
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("hud_capture"),
    });
    let mut commands = renderer.update_buffers(device, queue, &mut encoder, primitives, &screen);
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("hud_capture"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            })
            .forget_lifetime();
        renderer.render(&mut pass, primitives, &screen);
    }

    let unpadded_bytes_per_row = width * BYTES_PER_PIXEL;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("hud_capture_readback"),
        size: padded_bytes_per_row as u64 * height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        size,
    );
    commands.push(encoder.finish());
    queue.submit(commands);

    let slice = buffer.slice(..);
    let (sender, receiver) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    let _ = device.poll(wgpu::Maintain::Wait);
    receiver
        .recv()
        .map_err(|_| "HUD readback channel disconnected".to_string())?
        .map_err(|error| format!("HUD readback failed: {error}"))?;
    let mut pixels = Vec::with_capacity((unpadded_bytes_per_row * height) as usize);
    {
        let data = slice.get_mapped_range();
        for row in data.chunks_exact(padded_bytes_per_row as usize) {
            pixels.extend_from_slice(&row[..unpadded_bytes_per_row as usize]);
        }
    }
    buffer.unmap();
    image::RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| "HUD readback produced a malformed image".to_string())
}

/// Paints `hud`, gamma-space colors with premultiplied alpha, over `view`, as
/// egui blends the HUD over the game image in the window.
pub fn composite_hud(view: &mut image::RgbaImage, hud: &image::RgbaImage) -> Result<(), String> {
    if view.dimensions() != hud.dimensions() {
        return Err(format!(
            "the HUD is {:?} but the game view is {:?}",
            hud.dimensions(),
            view.dimensions()
        ));
    }
    for (pixel, hud) in view.pixels_mut().zip(hud.pixels()) {
        let coverage = 255 - hud[3] as u32;
        for channel in 0..4 {
            let under = (pixel[channel] as u32 * coverage + 127) / 255;
            pixel[channel] = (hud[channel] as u32 + under).min(255) as u8;
        }
    }
    Ok(())
}

/// Writes `image` to `path` as PNG, creating parent directories, and returns
/// the screenshot response as success data.
pub fn save_png(path: &Path, image: image::RgbaImage) -> Result<serde_json::Value, CommandError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let (width, height) = image.dimensions();
    image
        .save_with_format(path, image::ImageFormat::Png)
        .map_err(|error| {
            (
                ErrorKind::Internal,
                format!("failed to write {}: {error}", path.display()),
            )
        })?;
    let absolute = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    serde_json::to_value(ScreenshotResponse {
        path: absolute.display().to_string(),
        width,
        height,
    })
    .map_err(|error| (ErrorKind::Internal, error.to_string()))
}

#[cfg(test)]
mod tests;
