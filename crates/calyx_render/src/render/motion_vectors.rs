//! The motion vectors behind [`SceneInput::Velocity`]: how far each pixel's
//! surface moved on the screen since the view's last frame. A full-screen
//! pass writes the camera's motion from the scene depth, then the meshes
//! that moved are drawn over it. Their space, sign and format, and the
//! motion they leave out, are in `docs/design/rendering/gbuffer.md`.
//!
//! [`SceneInput::Velocity`]: crate::render::postprocess::SceneInput::Velocity

use crate::assets::mesh::BoneTransform;
use crate::assets::{AssetHandle, AssetId};
use crate::math::Transform;
use crate::profiler::RenderCounts;
use crate::registries::Registries;
use crate::render::buffer::ResizableBuffer;
use crate::render::draw_collection::{DrawCollection, DrawListElement};
use crate::render::postprocess::DepthResolve;
use crate::render::scene_renderer::LeveledDraw;
use crate::render::{
    AssetRenderState, CachedBindGroup, Camera, DrawBatch, PipelineOptions, RenderContext,
    RenderTarget, RenderUtils, SceneRendererError, Shader, ViewInstances,
};
use crate::scene::SceneId;
use egui_wgpu::wgpu;
use nalgebra_glm::{DMat4, Mat4};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use uuid::Uuid;

/// `MotionView` of `engine/shaders/common/motion_vectors.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct MotionView {
    previous_clip_from_clip: [[f32; 4]; 4],
    clip_from_world: [[f32; 4]; 4],
    previous_clip_from_world: [[f32; 4]; 4],
    infinite_depth: f32,
    _padding: [f32; 3],
}

impl MotionView {
    /// The view through `projection`, whose clip space is
    /// `clip_from_world`, after a frame at `previous_clip_from_world`.
    fn new(projection: &Mat4, clip_from_world: &Mat4, previous_clip_from_world: &Mat4) -> Self {
        // An unmoved camera takes the identity itself, not a rounded product
        // with its inverse, so a still view's vectors are exactly zero.
        let previous_clip_from_clip = if clip_from_world == previous_clip_from_world {
            Mat4::identity()
        } else {
            let clip_from_world: DMat4 = nalgebra_glm::convert(*clip_from_world);
            let previous: DMat4 = nalgebra_glm::convert(*previous_clip_from_world);
            nalgebra_glm::convert_unchecked(previous * nalgebra_glm::inverse(&clip_from_world))
        };
        Self {
            previous_clip_from_clip: previous_clip_from_clip.into(),
            clip_from_world: (*clip_from_world).into(),
            previous_clip_from_world: (*previous_clip_from_world).into(),
            infinite_depth: projection[(2, 2)] / projection[(3, 2)],
            _padding: Default::default(),
        }
    }
}

/// `MovedInstance` of `engine/shaders/mesh/mesh_motion.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct MovedInstance {
    instance: u32,
    previous_palette: i32,
    _padding: [u32; 2],
    previous_transform: [[f32; 4]; 4],
}

/// The object and mesh of a draw, which find the same draw in another frame.
type DrawKey = (Uuid, AssetId);

/// How a frame drew one mesh of one object.
struct DrawnMesh {
    transform: [[f32; 4]; 4],
    /// Its bone palette; empty for a mesh drawn without one.
    palette: Vec<BoneTransform>,
}

/// What the vectors of a view's next frame compare with.
struct DrawnFrame {
    scene: Option<SceneId>,
    size: wgpu::Extent3d,
    clip_from_world: Mat4,
    /// Each mesh drawn on its own, or `None` where one object drew the mesh
    /// more than once, as foliage does: nothing tells those draws apart from
    /// one frame to the next.
    meshes: HashMap<DrawKey, Option<DrawnMesh>>,
}

/// The meshes that moved since the last frame, as the mesh pass draws them.
#[derive(Default)]
struct MovedMeshes {
    instances: Vec<MovedInstance>,
    /// The last frame's palettes of the skinned ones.
    palettes: Vec<BoneTransform>,
    /// Runs of `instances` that draw one level of detail of one mesh.
    batches: Vec<(AssetId, usize, Range<u32>)>,
}

impl MovedMeshes {
    fn push(&mut self, mesh_id: AssetId, level: usize, instance: u32, previous: &DrawnMesh) {
        let index = self.instances.len() as u32;
        self.instances.push(MovedInstance {
            instance,
            previous_palette: if previous.palette.is_empty() {
                -1
            } else {
                self.palettes.len() as i32
            },
            _padding: Default::default(),
            previous_transform: previous.transform,
        });
        self.palettes.extend_from_slice(&previous.palette);
        match self.batches.last_mut() {
            Some((last_mesh, last_level, range))
                if (*last_mesh, *last_level) == (mesh_id, level) =>
            {
                range.end += 1
            }
            _ => self.batches.push((mesh_id, level, index..index + 1)),
        }
    }
}

/// What a frame's motion vectors are written from, besides the draws.
pub(crate) struct MotionVectorInputs<'a> {
    /// The camera the scene was drawn through. Its projection must hold no
    /// sub-pixel jitter, even where the one in `camera_uniform_buffer` does.
    pub camera: &'a Camera,
    pub camera_transform: &'a Transform,
    /// The camera uniform the scene passes drew with, which places the moved
    /// meshes at the depth they left in the scene depth.
    pub camera_uniform_buffer: &'a wgpu::Buffer,
    /// The finished scene depth, at any sample count.
    pub scene_depth: &'a RenderTarget,
    pub cull_mode: Option<wgpu::Face>,
    /// The view's own assets, which the draws are locked together with.
    pub sky_assets: &'a AssetRenderState,
}

/// Writes one view's motion vectors, on the frames whose post-processing
/// chain reads them. It remembers the view's last frame, so each renderer
/// has its own.
pub(crate) struct MotionVectorRenderer {
    camera_shader: AssetHandle<Shader>,
    mesh_shader: AssetHandle<Shader>,
    view_buffer: wgpu::Buffer,
    depth: DepthResolve,
    target: Option<RenderTarget>,
    last_frame: Option<DrawnFrame>,
    moved_buffer: ResizableBuffer,
    palette_buffer: ResizableBuffer,
    camera_bind_group: CachedBindGroup<(u64, wgpu::TextureView)>,
    mesh_view_bind_group: CachedBindGroup<(u64, wgpu::Buffer)>,
    moved_bind_group: CachedBindGroup<(u64, [wgpu::Buffer; 2])>,
}

impl MotionVectorRenderer {
    /// UV-space motion in RG.
    pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

    pub fn new(context: &Registries) -> Result<Self, SceneRendererError> {
        let device = context.render_context().device();
        let storage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
        Ok(Self {
            camera_shader: SceneRendererError::load(
                context,
                "engine/shaders/postprocess/camera_motion",
            )?,
            mesh_shader: SceneRendererError::load(context, "engine/shaders/mesh/mesh_motion")?,
            view_buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("motion_view_uniform"),
                size: size_of::<MotionView>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            depth: DepthResolve::new(context)?,
            target: None,
            last_frame: None,
            moved_buffer: ResizableBuffer::new(storage),
            palette_buffer: ResizableBuffer::new(storage),
            camera_bind_group: Default::default(),
            mesh_view_bind_group: Default::default(),
            moved_bind_group: Default::default(),
        })
    }

    /// The last frame's motion vectors, or `None` when its chain did not
    /// read them.
    pub fn target(&self) -> Option<&RenderTarget> {
        self.target.as_ref()
    }

    /// Frees the vectors and forgets the last frame, on a frame whose chain
    /// does not read them.
    pub fn release(&mut self) {
        self.target = None;
        self.last_frame = None;
        self.depth.clear();
        self.camera_bind_group.clear();
    }

    /// Writes the vectors from the view's last frame to this one, which drew
    /// `draws` as `draw_list`, the batches of `leveled_draws`, into
    /// `inputs.scene_depth`. They are all zero when the last frame wrote none,
    /// showed another scene or had another size.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        render_context: &Arc<RenderContext>,
        encoder: &mut wgpu::CommandEncoder,
        draws: &DrawCollection,
        leveled_draws: &[LeveledDraw],
        draw_list: &[DrawBatch],
        view_instances: &ViewInstances,
        inputs: MotionVectorInputs,
        counts: &mut Option<RenderCounts>,
    ) {
        let device = render_context.device();
        let queue = render_context.queue();
        let size = inputs.scene_depth.descriptor.size;
        let clip_from_world = inputs.camera.projection * inputs.camera_transform.inverse_matrix();
        let last_frame = self
            .last_frame
            .take()
            .filter(|last| last.scene == draws.scene() && last.size == size);
        let meshes = drawn_meshes(draws);
        let moved = match &last_frame {
            Some(last) => moved_meshes(draws, leveled_draws, draw_list, &meshes, &last.meshes),
            None => Default::default(),
        };
        let previous_clip_from_world = last_frame
            .as_ref()
            .map_or(clip_from_world, |last| last.clip_from_world);
        self.last_frame = Some(DrawnFrame {
            scene: draws.scene(),
            size,
            clip_from_world,
            meshes,
        });
        queue.write_buffer(
            &self.view_buffer,
            0,
            bytemuck::bytes_of(&MotionView::new(
                &inputs.camera.projection,
                &clip_from_world,
                &previous_clip_from_world,
            )),
        );

        if self
            .target
            .as_ref()
            .is_none_or(|target| target.descriptor.size != size)
        {
            self.target = Some(RenderTarget::new(
                render_context.clone(),
                &wgpu::TextureDescriptor {
                    label: Some("motion_vectors"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: Self::FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                },
            ));
        }
        let Self {
            camera_shader,
            mesh_shader,
            view_buffer,
            depth,
            target,
            moved_buffer,
            palette_buffer,
            camera_bind_group,
            mesh_view_bind_group,
            moved_bind_group,
            ..
        } = self;
        let target = target.as_ref().expect("the target was just created");
        let depth = depth.resolve(render_context, encoder, inputs.scene_depth, counts);

        {
            let shader = camera_shader.read();
            let pipeline = shader.pipeline(
                &PipelineOptions::fullscreen_builder()
                    .target(RenderUtils::color_default(Self::FORMAT))
                    .build(),
            );
            let bind_group = camera_bind_group.get_or_try_create(
                (shader.layout_generation(), depth.view.clone()),
                || {
                    shader.create_bind_group(
                        0,
                        Some("camera_motion_bind_group"),
                        &[
                            ("motion", view_buffer.as_entire_binding()),
                            (
                                "depth_texture",
                                wgpu::BindingResource::TextureView(&depth.view),
                            ),
                        ],
                    )
                },
            );
            let mut pass = RenderUtils::fullscreen_pass(encoder, &target.view, "Camera Motion");
            if let (Some(pipeline), Some(bind_group)) = (pipeline, bind_group) {
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, bind_group, &[]);
                RenderUtils::draw_fullscreen_counted(&mut pass, counts);
            }
        }

        if moved.instances.is_empty() {
            return;
        }
        moved_buffer.write_buffer(device, queue, &moved.instances, None);
        // A binding holds at least one element of its array.
        palette_buffer.resize(device, size_of::<BoneTransform>() as u64);
        palette_buffer.write_buffer(device, queue, &moved.palettes, None);
        let shader = mesh_shader.read();
        let pipeline = shader.pipeline(
            &PipelineOptions::builder()
                .cull_mode(inputs.cull_mode)
                .fragment_targets(vec![Some(RenderUtils::color_default(Self::FORMAT))])
                .depth_stencil(Some(wgpu::DepthStencilState {
                    depth_write_enabled: false,
                    depth_compare: wgpu::CompareFunction::Equal,
                    ..RenderUtils::depth_default(depth.descriptor.format)
                }))
                .build(),
        );
        let view_group = mesh_view_bind_group.get_or_try_create(
            (
                shader.layout_generation(),
                inputs.camera_uniform_buffer.clone(),
            ),
            || {
                shader.create_bind_group(
                    0,
                    Some("mesh_motion_view_bind_group"),
                    &[
                        ("camera", inputs.camera_uniform_buffer.as_entire_binding()),
                        ("motion", view_buffer.as_entire_binding()),
                    ],
                )
            },
        );
        let buffers = [
            moved_buffer.get_wgpu_buffer().clone(),
            palette_buffer.get_wgpu_buffer().clone(),
        ];
        let moved_group = moved_bind_group.get_or_try_create(
            (shader.layout_generation(), buffers.clone()),
            || {
                shader.create_bind_group(
                    2,
                    Some("mesh_motion_moved_bind_group"),
                    &[
                        ("moved_instances", buffers[0].as_entire_binding()),
                        ("previous_bones", buffers[1].as_entire_binding()),
                    ],
                )
            },
        );
        let (Some(pipeline), Some(view_group), Some(moved_group)) =
            (pipeline, view_group, moved_group)
        else {
            return;
        };
        let assets = draws.assets.lock_with(inputs.sky_assets, &draws.meshes);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Mesh Motion"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth.view,
                // Read-only: the scene depth stays as the frame left it.
                depth_ops: None,
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, view_group, &[]);
        pass.set_bind_group(2, moved_group, &[]);
        for (mesh_id, level, instances) in moved.batches {
            let (Some(mesh), Some(instance_group)) =
                (assets.mesh(mesh_id), view_instances.bind_group(mesh_id))
            else {
                continue;
            };
            pass.set_bind_group(1, instance_group, &[]);
            mesh.bind(&mut pass);
            mesh.draw_instanced(&mut pass, level, instances, counts);
        }
    }
}

/// The object and mesh `draw` draws, or `None` for a static batch, which
/// stands still.
fn draw_key(draws: &DrawCollection, draw: &DrawListElement) -> Option<DrawKey> {
    let index = draw.object_id.checked_sub(1)?;
    let object = draws.object_ids.ids().get(index as usize)?;
    Some((*object, draw.mesh_id))
}

/// How `draws` draws each mesh that views show this frame.
fn drawn_meshes(draws: &DrawCollection) -> HashMap<DrawKey, Option<DrawnMesh>> {
    let mut meshes = HashMap::new();
    for draw in draws.draw_list.iter().filter(|draw| !draw.shadow_only) {
        let Some(key) = draw_key(draws, draw) else {
            continue;
        };
        meshes
            .entry(key)
            .and_modify(|drawn| *drawn = None)
            .or_insert_with(|| {
                Some(DrawnMesh {
                    transform: draw.transform,
                    palette: draws.bone_palette(draw).to_vec(),
                })
            });
    }
    meshes
}

/// The `leveled_draws` of `draws`, batched as `draw_list`, that `last` drew with
/// another transform or bone palette than `now` does. A draw `last` does not
/// hold has just appeared, and does not count as moved.
fn moved_meshes(
    draws: &DrawCollection,
    leveled_draws: &[LeveledDraw],
    draw_list: &[DrawBatch],
    now: &HashMap<DrawKey, Option<DrawnMesh>>,
    last: &HashMap<DrawKey, Option<DrawnMesh>>,
) -> MovedMeshes {
    let mut moved = MovedMeshes::default();
    // The batches list the draws' instances in the draws' own order.
    let instances = draw_list.iter().flat_map(|batch| batch.instances.clone());
    for (&(draw, level), instance) in leveled_draws.iter().zip(instances) {
        if draw.shadow_only {
            continue;
        }
        let Some(key) = draw_key(draws, draw) else {
            continue;
        };
        let Some(Some(drawn)) = now.get(&key) else {
            continue;
        };
        // An object drawn for the first time since it left its static batch
        // was standing where the batch had it.
        let batched;
        let previous = match last.get(&key) {
            Some(Some(previous)) => previous,
            Some(None) => continue,
            None => match draws.static_batches.left(draw.object_id, draw.mesh_id) {
                Some(transform) => {
                    batched = DrawnMesh {
                        transform,
                        palette: Vec::new(),
                    };
                    &batched
                }
                None => continue,
            },
        };
        // A mesh reloaded with other bones has no pose to compare with.
        if previous.palette.len() != drawn.palette.len() {
            continue;
        }
        let still = previous.transform == drawn.transform
            && bytemuck::cast_slice::<_, u8>(&previous.palette)
                == bytemuck::cast_slice::<_, u8>(&drawn.palette);
        if !still {
            moved.push(draw.mesh_id, level, instance, previous);
        }
    }
    moved
}
