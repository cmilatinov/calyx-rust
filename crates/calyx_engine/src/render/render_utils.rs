use crate::math::Color;
use crate::profiler::RenderCounts;
use egui_wgpu::wgpu;

/// Small helpers for common render-pass setup.
pub struct RenderUtils;

impl RenderUtils {
    /// Builds a color attachment that clears to `clear_color`.
    pub fn color_attachment(
        view: &wgpu::TextureView,
        clear_color: Color,
    ) -> wgpu::RenderPassColorAttachment<'_> {
        wgpu::RenderPassColorAttachment {
            view,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(Self::clear_value(clear_color)),
                store: wgpu::StoreOp::Store,
            },
        }
    }

    /// The clear value of a color target cleared to `clear_color`, each of
    /// its bytes over 255.
    pub fn clear_value(clear_color: Color) -> wgpu::Color {
        let [x, y, z, w] = clear_color.to_array();
        wgpu::Color {
            r: x as f64 / 255.0,
            g: y as f64 / 255.0,
            b: z as f64 / 255.0,
            a: w as f64 / 255.0,
        }
    }

    /// Builds a depth/stencil attachment that clears depth to `clear_value`.
    pub fn depth_stencil_attachment(
        view: &wgpu::TextureView,
        clear_value: f32,
        stencil_ops: Option<wgpu::Operations<u32>>,
    ) -> wgpu::RenderPassDepthStencilAttachment<'_> {
        wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(clear_value),
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops,
        }
    }

    /// Begins a pass that draws over what `color` and `depth` already hold.
    ///
    /// Both attachments load their contents and store the result, with no
    /// resolve target. Pass `None` for `depth` when the overlay ignores depth.
    pub fn overlay_pass<'e>(
        encoder: &'e mut wgpu::CommandEncoder,
        color: &wgpu::TextureView,
        depth: Option<&wgpu::TextureView>,
        label: &str,
    ) -> wgpu::RenderPass<'e> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: color,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: depth.map(|view| wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        })
    }

    /// Begins a pass that overwrites every pixel of `output`, with no depth.
    ///
    /// It clears rather than loads, since a full-screen draw never reads the
    /// old contents.
    pub fn fullscreen_pass<'e>(
        encoder: &'e mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        label: &str,
    ) -> wgpu::RenderPass<'e> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(Self::color_attachment(output, Color::TRANSPARENT))],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        })
    }

    /// Draws the full-screen triangle of `engine/shaders/common/fullscreen.wgsl`:
    /// three vertices, no vertex buffers, one instance. The pipeline must
    /// come from [`crate::render::PipelineOptions::fullscreen_builder`].
    pub fn draw_fullscreen(render_pass: &mut wgpu::RenderPass<'_>) {
        render_pass.draw(0..3, 0..1);
    }

    /// Draws as [`Self::draw_fullscreen`] does, and adds the draw to `counts`.
    pub fn draw_fullscreen_counted(
        render_pass: &mut wgpu::RenderPass<'_>,
        counts: &mut Option<RenderCounts>,
    ) {
        Self::count_draw(counts, 3, 1);
        Self::draw_fullscreen(render_pass);
    }

    /// Adds a draw of a list of triangles with `indices` corners to `counts`,
    /// which are `None` while the profiler does not record.
    pub fn count_draw(counts: &mut Option<RenderCounts>, indices: u32, instances: u32) {
        if let Some(counts) = counts {
            counts.draw_calls += 1;
            counts.triangles += u64::from(indices / 3) * u64::from(instances);
            counts.instances += u64::from(instances);
        }
    }

    /// Returns a color target state configured for alpha blending.
    pub fn color_alpha_blending(format: wgpu::TextureFormat) -> wgpu::ColorTargetState {
        wgpu::ColorTargetState {
            format,
            blend: Some(wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::SrcAlpha,
                    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent::OVER,
            }),
            write_mask: wgpu::ColorWrites::ALL,
        }
    }

    /// Returns a color target state configured for additive blending.
    pub fn color_additive_blending(format: wgpu::TextureFormat) -> wgpu::ColorTargetState {
        wgpu::ColorTargetState {
            format,
            blend: Some(wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::SrcAlpha,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent::OVER,
            }),
            write_mask: wgpu::ColorWrites::ALL,
        }
    }

    /// Returns a default color target state for `texture_format`.
    pub fn color_default(texture_format: wgpu::TextureFormat) -> wgpu::ColorTargetState {
        texture_format.into()
    }

    /// Returns a default depth state for `format`.
    pub fn depth_default(format: wgpu::TextureFormat) -> wgpu::DepthStencilState {
        wgpu::DepthStencilState {
            format,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }
    }

    /// Returns a default multisample state for `samples`.
    pub fn multisample_default(samples: u32) -> wgpu::MultisampleState {
        wgpu::MultisampleState {
            count: samples,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests;
