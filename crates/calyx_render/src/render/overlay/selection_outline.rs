//! The editor's selection outline: the hovered and selected objects drawn
//! as outlines, an overlay over the post-processed scene. Not the ink
//! outlines of `postprocess/ink_outline.rs`.
//!
//! An outline runs along the edge of its object's whole silhouette, where the
//! object-id buffer shows the object. The object-id buffer alone holds only
//! what is visible, in which the edge of an object in front looks like an
//! edge of the outlined one.

use crate::assets::AssetHandle;
use crate::math::Color;
use crate::profiler::RenderCounts;
use crate::registries::Registries;
use crate::render::asset_render_state::LockedAssetRenderState;
use crate::render::mesh_renderer::{draw_meshes, DrawBatch};
use crate::render::overlay::{OverlayContext, OverlayPass};
use crate::render::{
    CachedBindGroup, GizmoRenderer, PipelineOptions, RenderContext, RenderTarget, RenderUtils,
    SceneRendererError, Shader, ViewInstances,
};
use egui_wgpu::wgpu;
use std::sync::Arc;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct OutlineUniform {
    target_object_id: u32,
    outline_radius: u32,
    silhouette_channel: u32,
    _padding: u32,
    outline_color: [f32; 4],
}

/// `OutlineTargets` in `engine/shaders/editor/outline_targets.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct OutlineTargets {
    hovered: u32,
    selected: u32,
    _padding: [u32; 2],
}

/// What the silhouette pass draws: the draws of the view's object id pass.
pub(crate) struct SilhouetteDraws<'a> {
    pub assets: &'a LockedAssetRenderState<'a>,
    pub view_instances: &'a ViewInstances,
    pub camera_uniform_buffer: &'a wgpu::Buffer,
    pub draw_list: &'a [DrawBatch],
    /// The view's gizmos, when it shows them.
    pub gizmos: Option<&'a GizmoRenderer>,
}

/// One outline's uniforms and bind group. Each outline has its own uniform
/// buffer: both draw in one render pass before one submit, so a shared
/// buffer would hold only the last outline's values.
pub(crate) struct SelectionOutline {
    uniform_buffer: wgpu::Buffer,
    bind_group: CachedBindGroup<(wgpu::BindGroupLayout, [wgpu::TextureView; 2])>,
}

impl SelectionOutline {
    #[cfg(test)]
    pub(crate) fn is_cached(&self) -> bool {
        self.bind_group.is_cached()
    }

    fn new(device: &wgpu::Device) -> Self {
        Self {
            uniform_buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("outline_uniform_buffer"),
                size: size_of::<OutlineUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            bind_group: Default::default(),
        }
    }
}

/// Draws the hovered and selected objects' outlines in the editor viewport.
pub struct SelectionOutlineRenderer {
    shader: AssetHandle<Shader>,
    silhouette_shader: AssetHandle<Shader>,
    silhouette_camera: CachedBindGroup<(wgpu::BindGroupLayout, wgpu::Buffer)>,
    targets_buffer: wgpu::Buffer,
    targets_bind_group: CachedBindGroup<wgpu::BindGroupLayout>,
    /// The whole shapes of the hovered object, in red, and of the selected
    /// one, in green. Kept only while an object is outlined.
    silhouettes: Option<RenderTarget>,
    pub(crate) hovered_pass: SelectionOutline,
    pub(crate) selected_pass: SelectionOutline,
    selected_object_id: u32,
    hovered_object_id: u32,
    selected_color: Color,
    hovered_color: Color,
}

impl SelectionOutlineRenderer {
    const SELECTED_OUTLINE_RADIUS: u32 = 1;
    const HOVERED_OUTLINE_RADIUS: u32 = 2;
    const HOVERED_CHANNEL: u32 = 0;
    const SELECTED_CHANNEL: u32 = 1;
    const SILHOUETTE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg8Unorm;

    pub fn new(context: &Registries) -> Result<Self, SceneRendererError> {
        let shader =
            SceneRendererError::load::<Shader>(context, "engine/shaders/editor/object_outline")?;
        let silhouette_shader =
            SceneRendererError::load::<Shader>(context, "engine/shaders/mesh/object_silhouette")?;
        let device = context.render_context().device();
        Ok(Self {
            shader,
            silhouette_shader,
            silhouette_camera: Default::default(),
            targets_buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("outline_targets_buffer"),
                size: size_of::<OutlineTargets>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            targets_bind_group: Default::default(),
            silhouettes: None,
            hovered_pass: SelectionOutline::new(device),
            selected_pass: SelectionOutline::new(device),
            selected_object_id: 0,
            hovered_object_id: 0,
            selected_color: Color::from_rgb(255, 149, 0),
            hovered_color: Color::from_rgba_unmultiplied(143, 214, 255, 220),
        })
    }

    /// Sets the object outlined as selected; `0` outlines nothing.
    pub fn set_selected_object_id(&mut self, selected_object_id: u32) {
        self.selected_object_id = selected_object_id;
        // An inactive pass releases the object-id view it bound, which a
        // resize may have replaced since.
        if selected_object_id == 0 {
            self.selected_pass.bind_group.clear();
        }
    }

    /// Sets the object outlined as hovered; `0` outlines nothing.
    pub fn set_hovered_object_id(&mut self, hovered_object_id: u32) {
        self.hovered_object_id = hovered_object_id;
        if hovered_object_id == 0 {
            self.hovered_pass.bind_group.clear();
        }
    }

    /// Whether an object is outlined.
    fn is_active(&self) -> bool {
        self.selected_object_id != 0 || self.hovered_object_id != 0
    }

    /// Draws the silhouettes of the outlined objects from `draws`, at the
    /// `size` of the view's object-id texture. Without an outlined object it
    /// draws nothing and releases their texture.
    pub(crate) fn render_silhouettes(
        &mut self,
        render_context: &Arc<RenderContext>,
        encoder: &mut wgpu::CommandEncoder,
        size: wgpu::Extent3d,
        draws: SilhouetteDraws<'_>,
        counts: &mut Option<RenderCounts>,
    ) {
        if !self.is_active() {
            self.silhouettes = None;
            return;
        }
        let device = render_context.device();
        let targets = OutlineTargets {
            hovered: self.hovered_object_id,
            selected: self.selected_object_id,
            _padding: Default::default(),
        };
        render_context
            .queue()
            .write_buffer(&self.targets_buffer, 0, bytemuck::bytes_of(&targets));

        // An object may be both, so the channels of its fragments add up.
        let keep_both = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Max,
        };
        let target = wgpu::ColorTargetState {
            format: Self::SILHOUETTE_FORMAT,
            blend: Some(wgpu::BlendState {
                color: keep_both,
                alpha: keep_both,
            }),
            write_mask: wgpu::ColorWrites::ALL,
        };
        let options = PipelineOptions::builder()
            .depth_stencil(None)
            .fragment_targets(vec![Some(target.clone())])
            .build();
        let shader = self.silhouette_shader.read();
        let camera_layout = &shader.bind_group_layouts[0];
        let camera_buffer = draws.camera_uniform_buffer;
        let camera_bind_group = self.silhouette_camera.get_or_create(
            (camera_layout.clone(), camera_buffer.clone()),
            || {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("silhouette_camera_bind_group"),
                    layout: camera_layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: camera_buffer.as_entire_binding(),
                    }],
                })
            },
        );
        let targets_layout = &shader.bind_group_layouts[2];
        let targets_buffer = &self.targets_buffer;
        let targets_bind_group =
            self.targets_bind_group
                .get_or_create(targets_layout.clone(), || {
                    device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("outline_targets_bind_group"),
                        layout: targets_layout,
                        entries: &[wgpu::BindGroupEntry {
                            binding: 0,
                            resource: targets_buffer.as_entire_binding(),
                        }],
                    })
                });

        if self
            .silhouettes
            .as_ref()
            .is_none_or(|texture| texture.descriptor.size != size)
        {
            self.silhouettes = Some(RenderTarget::new(
                render_context.clone(),
                &wgpu::TextureDescriptor {
                    label: Some("outline_silhouettes"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: Self::SILHOUETTE_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
            ));
        }
        let silhouettes = self
            .silhouettes
            .as_ref()
            .expect("the texture was just made");
        let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Outline Silhouettes"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &silhouettes.view,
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
        if let Some(pipeline) = shader.pipeline(&options) {
            render_pass.set_pipeline(&pipeline);
            render_pass.set_bind_group(0, camera_bind_group, &[]);
            render_pass.set_bind_group(2, targets_bind_group, &[]);
            draw_meshes(
                &mut render_pass,
                draws.assets,
                draws.view_instances,
                draws.draw_list,
                counts,
            );
        }
        if let Some(gizmos) = draws.gizmos {
            gizmos.render_icon_silhouettes(target, targets_bind_group, &mut render_pass);
        }
    }

    /// The outline passes that draw this frame, hovered first, each with
    /// the object it outlines, its color, its radius and its channel in the
    /// silhouettes.
    fn active_passes(
        &mut self,
    ) -> impl Iterator<Item = (&mut SelectionOutline, u32, Color, u32, u32)> {
        [
            (
                &mut self.hovered_pass,
                self.hovered_object_id,
                self.hovered_color,
                Self::HOVERED_OUTLINE_RADIUS,
                Self::HOVERED_CHANNEL,
            ),
            (
                &mut self.selected_pass,
                self.selected_object_id,
                self.selected_color,
                Self::SELECTED_OUTLINE_RADIUS,
                Self::SELECTED_CHANNEL,
            ),
        ]
        .into_iter()
        .filter(|(_, object_id, ..)| *object_id != 0)
    }
}

/// Outlines the hovered and the selected object from the object-id texture
/// and their silhouettes, over the post-processed scene. Each outline is one
/// full-screen draw.
impl OverlayPass for SelectionOutlineRenderer {
    fn name(&self) -> &str {
        "outline"
    }

    fn enabled(&self, _context: &OverlayContext) -> bool {
        self.is_active()
    }

    fn prepare(&mut self, context: &OverlayContext) {
        let layout = self.shader.read().bind_group_layouts[0].clone();
        let device = context.render_context.device();
        let queue = context.render_context.queue();
        let object_ids = &context.object_ids.view;
        let Some(silhouettes) = self.silhouettes.as_ref().map(|target| target.view.clone()) else {
            return;
        };
        for (pass, target_object_id, outline_color, outline_radius, silhouette_channel) in
            self.active_passes()
        {
            let uniform = OutlineUniform {
                target_object_id,
                outline_radius,
                silhouette_channel,
                _padding: Default::default(),
                outline_color: outline_color.to_linear(),
            };
            queue.write_buffer(&pass.uniform_buffer, 0, bytemuck::bytes_of(&uniform));
            let uniform_buffer = &pass.uniform_buffer;
            let views = [object_ids.clone(), silhouettes.clone()];
            pass.bind_group.get_or_create((layout.clone(), views), || {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("outline_bind_group"),
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(object_ids),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: uniform_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&silhouettes),
                        },
                    ],
                })
            });
        }
    }

    fn record(&mut self, context: &OverlayContext, render_pass: &mut wgpu::RenderPass<'_>) {
        let Some(pipeline) = self
            .shader
            .read()
            .pipeline(&Self::pipeline_options(context))
        else {
            return;
        };
        render_pass.set_pipeline(&pipeline);
        for (pass, ..) in self.active_passes() {
            // `prepare` built the group for this frame's textures.
            let Some(bind_group) = pass.bind_group.get() else {
                continue;
            };
            render_pass.set_bind_group(0, bind_group, &[]);
            RenderUtils::draw_fullscreen(render_pass);
        }
    }
}

impl SelectionOutlineRenderer {
    /// The outline's pipeline: a full-screen draw blended into the overlay
    /// target, which ignores the overlay pass's depth.
    fn pipeline_options(context: &OverlayContext) -> PipelineOptions {
        PipelineOptions::fullscreen_builder()
            .samples(context.samples)
            .target(RenderUtils::color_alpha_blending(context.format))
            .depth_stencil(wgpu::DepthStencilState {
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Always,
                ..RenderUtils::depth_default(wgpu::TextureFormat::Depth32Float)
            })
            .build()
    }
}

#[cfg(test)]
mod tests;
