//! Draws small probe shaders and reloads them, for tests of shader reloads.

use super::validation_scope::ValidationScope;
use super::Shader;
use crate::registries::Registries;
use crate::render::{PipelineOptions, RenderUtils};
use egui_wgpu::wgpu;
use notify::{Event, EventKind};
use std::path::Path;
use std::time::Duration;

pub(crate) fn options() -> PipelineOptions {
    PipelineOptions::fullscreen_builder()
        .target(RenderUtils::color_alpha_blending(
            wgpu::TextureFormat::Rgba8Unorm,
        ))
        .build()
}

pub(crate) fn write_and_reload(assets: &Registries, path: &Path, source: &str) {
    std::fs::write(path, source).expect("the shader is writable");
    let registry = assets.assets();
    registry.recv_notify_event(
        Event::new(EventKind::Modify(notify::event::ModifyKind::Any)).add_path(path.to_path_buf()),
    );
    std::thread::sleep(Duration::from_millis(200));
    registry.reload_assets();
}

pub(crate) fn reload_error_messages(assets: &Registries) -> Vec<String> {
    assets
        .assets()
        .reload_errors()
        .iter()
        .map(|error| error.error.to_string())
        .collect()
}

/// A 1x1 target the probe shaders draw into, and a buffer to read it.
pub(crate) struct Target {
    texture: wgpu::Texture,
    readback: wgpu::Buffer,
}

impl Target {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        Self {
            texture: device.create_texture(&wgpu::TextureDescriptor {
                label: Some("layout_probe_target"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            }),
            readback: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("layout_probe_readback"),
                size: 256,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
        }
    }
}

/// Draws a frame of `shader` into `target` with `groups` bound in order
/// and returns its pixel, or the wgpu validation error the frame raised.
pub(crate) fn draw(
    context: &Registries,
    shader: &Shader,
    groups: &[&wgpu::BindGroup],
    target: &Target,
) -> Result<[u8; 4], wgpu::Error> {
    let pipeline = shader.pipeline(&options()).expect("a pipeline");
    let device = context.render_context().device();
    let queue = context.render_context().queue();
    let scope = ValidationScope::push(device);
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let view = target.texture.create_view(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("layout_probe"),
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
        });
        pass.set_pipeline(&pipeline);
        for (index, group) in groups.iter().enumerate() {
            pass.set_bind_group(index as u32, *group, &[]);
        }
        pass.draw(0..3, 0..1);
    }
    encoder.copy_texture_to_buffer(
        target.texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &target.readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    if let Some(error) = scope.pop() {
        return Err(error);
    }
    let slice = target.readback.slice(..4);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::Maintain::Wait);
    let pixel = {
        let bytes = slice.get_mapped_range();
        [bytes[0], bytes[1], bytes[2], bytes[3]]
    };
    target.readback.unmap();
    Ok(pixel)
}

pub(crate) fn uniform(context: &Registries, color: [f32; 4]) -> wgpu::Buffer {
    use egui_wgpu::wgpu::util::DeviceExt;
    context
        .render_context()
        .device()
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("layout_probe_uniform"),
            contents: bytemuck::cast_slice(&color),
            usage: wgpu::BufferUsages::UNIFORM,
        })
}

/// A material shader: groups 0 to 2 hold a uniform each, as a renderer
/// fills them, and group 3 the material's own color. `extra` is spliced
/// into group 3 and `sample` into the fragment color.
pub(crate) fn material_shader(extra: &str, sample: &str) -> String {
    format!(
        r#"
struct Tint {{ color: vec4f }}
@group(0) @binding(0) var<uniform> u0: Tint;
@group(1) @binding(0) var<uniform> u1: Tint;
@group(2) @binding(0) var<uniform> u2: Tint;

struct MaterialProperties {{ base_color: vec4f }}
@group(3) @binding(0) var<uniform> material: MaterialProperties;
{extra}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {{
    let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(uv * 2.0 - 1.0, 0.0, 1.0);
}}

@fragment
fn fs_main() -> @location(0) vec4f {{
    return u0.color * u1.color * u2.color * material.base_color{sample};
}}
"#
    )
}
