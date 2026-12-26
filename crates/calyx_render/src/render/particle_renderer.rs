use crate::assets::texture::Texture;
use crate::assets::AssetHandle;
use crate::assets::{AssetId, AssetRegistry};
use crate::component::{ParticleBillboard, ParticleBlendMode};
use crate::profiler::RenderCounts;
use crate::registries::Registries;
use crate::render::buffer::{wgpu_buffer_init_desc, BufferLayout};
use crate::render::draw_collection::ParticleEmitter;
use crate::render::RenderTarget;
use crate::render::{
    buffer_entry, workgroups, CachedBindGroup, ComputeKernel, GpuCurveRange, GpuGradientRange,
    ParticleSimulation, PipelineOptions, RenderContext, RenderUtils, SceneRendererError, Shader,
    SystemKeys, VertexLayout, PARTICLE_KERNELS,
};
use crate::scene::{GameObject, SceneId};
use egui_wgpu::wgpu;
use egui_wgpu::wgpu::util::DeviceExt;
use nalgebra_glm::Vec3;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ParticleVertex {
    position: [f32; 2],
    uv: [f32; 2],
}

impl ParticleVertex {
    const ATTRIBUTES: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2];
}

impl BufferLayout for ParticleVertex {
    const ATTRIBS: &'static [wgpu::VertexAttribute] = &Self::ATTRIBUTES;
}

/// Instance data the particle renderer draws for one particle, laid out as
/// the `Instance` struct of `particles_simulate.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct ParticleRenderInstance {
    /// World position and size.
    pub position_size: [f32; 4],
    /// Linear RGBA.
    pub color: [f32; 4],
    /// World direction times billboard length/width, or zero for camera-facing,
    /// and the minimum screen width in pixels.
    pub direction_min_size: [f32; 4],
}

impl ParticleRenderInstance {
    const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
        wgpu::vertex_attr_array![2 => Float32x4, 3 => Float32x4, 4 => Float32x4];
}

impl BufferLayout for ParticleRenderInstance {
    const ATTRIBS: &'static [wgpu::VertexAttribute] = &Self::ATTRIBUTES;
}

/// `RenderParams` of `particles_simulate.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct RenderParams {
    emitter: [[f32; 4]; 4],
    camera_position: [f32; 3],
    local_space: u32,
    slot_count: u32,
    sort_count: u32,
    _padding: [u32; 2],
    size_curve: GpuCurveRange,
    color_gradient: GpuGradientRange,
    intensity: f32,
    min_screen_size: f32,
    length_scale: f32,
    billboard_mode: u32,
    direction: [f32; 3],
    _render_padding: f32,
}

/// `SortParams` of `particles_simulate.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SortParams {
    j: u32,
    k: u32,
    _padding: [u32; 2],
}

/// The `(j, k)` of each compare-and-swap pass of a bitonic sort over `count`
/// keys, a power of two, in order. The passes of a smaller count are a
/// prefix of a larger count's.
fn sort_passes(count: u32) -> Vec<(u32, u32)> {
    let mut passes = Vec::new();
    let mut k = 2;
    while k <= count {
        let mut j = k / 2;
        while j > 0 {
            passes.push((j, k));
            j /= 2;
        }
        k *= 2;
    }
    passes
}

/// The evaluate, sort and gather kernels.
struct ViewKernels {
    evaluate: ComputeKernel,
    sort: ComputeKernel,
    gather: ComputeKernel,
}

/// Parameters of every sort pass, one per uniform-aligned entry, shared by
/// every system the view draws.
struct SortPassParams {
    /// Sort size the entries cover.
    count: u32,
    stride: u64,
    buffer: wgpu::Buffer,
}

impl SortPassParams {
    fn new(device: &wgpu::Device, count: u32) -> Self {
        let stride = (device.limits().min_uniform_buffer_offset_alignment as u64)
            .max(size_of::<SortParams>() as u64);
        let passes = sort_passes(count);
        let mut contents = vec![0u8; (passes.len().max(1) as u64 * stride) as usize];
        for (index, (j, k)) in passes.into_iter().enumerate() {
            let offset = index * stride as usize;
            contents[offset..offset + size_of::<SortParams>()].copy_from_slice(bytemuck::bytes_of(
                &SortParams {
                    j,
                    k,
                    _padding: [0; 2],
                },
            ));
        }
        Self {
            count,
            stride,
            buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("particle_sort_params"),
                contents: &contents,
                usage: wgpu::BufferUsages::UNIFORM,
            }),
        }
    }
}

type ViewBindGroup = CachedBindGroup<(wgpu::BindGroupLayout, wgpu::Buffer)>;
type EvaluateBindGroup = CachedBindGroup<(
    wgpu::BindGroupLayout,
    wgpu::Buffer,
    wgpu::Buffer,
    wgpu::Buffer,
)>;

/// What one view keeps for one simulated system: the buffers its particles
/// are evaluated, sorted and gathered through, and the bind groups over
/// them.
struct ViewSystem {
    slot_count: u32,
    params: wgpu::Buffer,
    keys: wgpu::Buffer,
    /// The instances in the order of their slots.
    evaluated: wgpu::Buffer,
    /// The instances in sorted order.
    instances: wgpu::Buffer,
    evaluate_group: EvaluateBindGroup,
    /// One bind group per sort pass recorded so far.
    sort_groups: Vec<ViewBindGroup>,
    gather_group: CachedBindGroup<wgpu::BindGroupLayout>,
}

impl ViewSystem {
    fn new(device: &wgpu::Device, slot_count: u32) -> Self {
        let sort_count = slot_count.max(1).next_power_of_two();
        let storage = |label, size: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::STORAGE | usage,
                mapped_at_creation: false,
            })
        };
        let slots = slot_count.max(1) as usize;
        Self {
            slot_count,
            params: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("particle_render_params"),
                size: size_of::<RenderParams>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            keys: storage(
                "particle_sort_keys",
                sort_count as usize * 8,
                wgpu::BufferUsages::empty(),
            ),
            evaluated: storage(
                "particle_evaluated",
                slots * size_of::<ParticleRenderInstance>(),
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_SRC,
            ),
            instances: storage(
                "particle_instances",
                slots * size_of::<ParticleRenderInstance>(),
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_SRC,
            ),
            evaluate_group: Default::default(),
            sort_groups: Vec::new(),
            gather_group: Default::default(),
        }
    }

    /// The instances to draw for `draw`: its live ones in sorted order, or its used slots as they
    /// are, of which the dead ones draw nothing.
    fn drawn(&self, draw: &ParticleDraw) -> (&wgpu::Buffer, u32) {
        if draw.is_sorted() {
            (&self.instances, draw.live_count)
        } else {
            (&self.evaluated, draw.used_slots)
        }
    }

    /// Records evaluate and, for a system that draws in order, every sort pass and gather.
    fn record(
        &mut self,
        device: &wgpu::Device,
        kernels: &ViewKernels,
        sort_params: &SortPassParams,
        particles: &wgpu::Buffer,
        draw: &ParticleDraw,
        pass: &mut wgpu::ComputePass,
    ) {
        let keys = &draw.keys;
        let layout = &kernels.evaluate.bind_group_layouts[0];
        let group = self.evaluate_group.get_or_create(
            (
                layout.clone(),
                particles.clone(),
                keys.curve_keys.clone(),
                keys.gradient_keys.clone(),
            ),
            || {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("particle_evaluate_bind_group"),
                    layout,
                    entries: &[
                        buffer_entry(4, &self.params),
                        buffer_entry(5, particles),
                        buffer_entry(6, &self.keys),
                        buffer_entry(7, &self.evaluated),
                        buffer_entry(10, &keys.curve_keys),
                        buffer_entry(11, &keys.gradient_keys),
                    ],
                })
            },
        );
        let (x, y) = workgroups(draw.sort_count());
        pass.set_pipeline(&kernels.evaluate.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(x, y, 1);
        if !draw.is_sorted() {
            return;
        }

        let passes = sort_passes(draw.sort_count()).len();
        if self.sort_groups.len() < passes {
            self.sort_groups.resize_with(passes, Default::default);
        }
        let layout = &kernels.sort.bind_group_layouts[0];
        pass.set_pipeline(&kernels.sort.pipeline);
        for (index, group) in self.sort_groups[..passes].iter_mut().enumerate() {
            let group = group.get_or_create((layout.clone(), sort_params.buffer.clone()), || {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("particle_sort_bind_group"),
                    layout,
                    entries: &[
                        buffer_entry(4, &self.params),
                        buffer_entry(6, &self.keys),
                        wgpu::BindGroupEntry {
                            binding: 9,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &sort_params.buffer,
                                offset: index as u64 * sort_params.stride,
                                size: wgpu::BufferSize::new(size_of::<SortParams>() as u64),
                            }),
                        },
                    ],
                })
            });
            pass.set_bind_group(0, group, &[]);
            pass.dispatch_workgroups(x, y, 1);
        }

        let layout = &kernels.gather.bind_group_layouts[0];
        let group = self.gather_group.get_or_create(layout.clone(), || {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("particle_gather_bind_group"),
                layout,
                entries: &[
                    buffer_entry(4, &self.params),
                    buffer_entry(6, &self.keys),
                    buffer_entry(7, &self.evaluated),
                    buffer_entry(8, &self.instances),
                ],
            })
        });
        let (x, y) = workgroups(draw.used_slots);
        pass.set_pipeline(&kernels.gather.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(x, y, 1);
    }
}

/// `ParticleDepthUniform` of `particles_depth.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ParticleDepthUniform {
    coverage: f32,
    _padding: [f32; 3],
}

/// The depth a depth-only pass writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DepthTarget {
    /// The scene depth, at [`ParticleRenderer::SCENE_DEPTH_COVERAGE`].
    Scene,
    /// [`ParticleRenderer::particle_depth`], at
    /// [`ParticleRenderer::PARTICLE_DEPTH_COVERAGE`].
    Particle,
}

/// Which of the particle shaders a bind group belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ParticleShader {
    Color,
    Depth,
}

/// One system's draw this frame.
struct ParticleDraw {
    game_object: GameObject,
    /// The system's curve and gradient keys.
    keys: SystemKeys,
    texture: AssetHandle<Texture>,
    blend_mode: ParticleBlendMode,
    live_count: u32,
    /// How many slots from the first one on hold every live particle. The kernels leave the
    /// others alone.
    used_slots: u32,
}

impl ParticleDraw {
    /// Whether the particles draw back to front. Additive ones add up to the same picture in any
    /// order.
    fn is_sorted(&self) -> bool {
        self.blend_mode == ParticleBlendMode::Alpha
    }

    /// The keys that evaluate writes. The sort needs a power of two of them.
    fn sort_count(&self) -> u32 {
        if self.is_sorted() {
            self.used_slots.next_power_of_two()
        } else {
            self.used_slots
        }
    }
}

/// Draws the particles of a [`ParticleSimulation`] for one view.
///
/// It keeps only per-view state: for each simulated system the buffers its
/// particles are evaluated, sorted back to front and gathered through, kept
/// until the system leaves the simulation. Additive systems skip the sort and
/// the gathering.
///
/// Every particle's colour draws without writing depth, so particles blend
/// against each other in their sorted order. All systems draw in one pass, in
/// the order of the scene. After them, depth-only passes
/// write the depth of the particles that cover their pixel, as
/// `docs/design/post-processing/architecture.md` decides:
///
/// - alpha-blended particles write the scene depth where their coverage
///   reaches [`Self::SCENE_DEPTH_COVERAGE`], so they occlude like geometry.
///   Additive particles, and the fringe of alpha-blended ones, stay out of
///   it;
/// - when asked, every particle writes [`Self::particle_depth`] where its
///   coverage reaches [`Self::PARTICLE_DEPTH_COVERAGE`]: a copy of the scene
///   depth that only depth-based post-processing reads.
pub struct ParticleRenderer {
    shader: AssetHandle<Shader>,
    depth_shader: AssetHandle<Shader>,
    kernels: AssetHandle<Shader>,
    default_texture: AssetHandle<Texture>,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    /// The scene of the simulation the per-view state belongs to.
    simulation_scene: Option<SceneId>,
    /// Per-view state of each simulated system drawn so far.
    particle_systems: HashMap<GameObject, ViewSystem>,
    sort_params: Option<SortPassParams>,
    camera_bind_groups: HashMap<ParticleShader, BufferBindGroup>,
    /// Texture bind groups of the textures drawn last frame, by texture id
    /// and shader.
    texture_bind_groups: HashMap<(AssetId, ParticleShader), CachedBindGroup<TextureBindGroupKey>>,
    /// The coverage threshold of the scene and the particle depth passes,
    /// with their bind groups.
    depth_uniforms: [(wgpu::Buffer, BufferBindGroup); 2],
    /// The scene depth with every particle drawn in, when asked for.
    particle_depth: Option<RenderTarget>,
    /// Whether the last frame wrote [`Self::particle_depth`].
    particle_depth_written: bool,
}

type BufferBindGroup = CachedBindGroup<(wgpu::BindGroupLayout, wgpu::Buffer)>;

type TextureBindGroupKey = (wgpu::BindGroupLayout, wgpu::TextureView, wgpu::Sampler);

impl ParticleRenderer {
    /// Coverage at which an alpha-blended particle writes the scene depth:
    /// where it hides more of what is behind it than it shows.
    pub const SCENE_DEPTH_COVERAGE: f32 = 0.5;
    /// Coverage at which any particle writes [`Self::particle_depth`]:
    /// wherever it visibly adds to its pixel.
    pub const PARTICLE_DEPTH_COVERAGE: f32 = 0.1;

    pub fn new(context: &Registries) -> Result<Self, SceneRendererError> {
        let device = context.render_context().device();
        let shader =
            SceneRendererError::load::<Shader>(context, "engine/shaders/particles/particles")?;
        let depth_shader = SceneRendererError::load::<Shader>(
            context,
            "engine/shaders/particles/particles_depth",
        )?;
        let kernels = SceneRendererError::load::<Shader>(context, PARTICLE_KERNELS)?;
        let default_texture = SceneRendererError::builtin(
            context.assets().white_texture(),
            AssetRegistry::WHITE_TEXTURE,
        )?;
        let vertices = [
            ParticleVertex {
                position: [-0.5, -0.5],
                uv: [0.0, 1.0],
            },
            ParticleVertex {
                position: [0.5, -0.5],
                uv: [1.0, 1.0],
            },
            ParticleVertex {
                position: [0.5, 0.5],
                uv: [1.0, 0.0],
            },
            ParticleVertex {
                position: [-0.5, 0.5],
                uv: [0.0, 0.0],
            },
        ];
        let indices = [0u16, 1, 2, 2, 3, 0];

        let depth_uniforms =
            [Self::SCENE_DEPTH_COVERAGE, Self::PARTICLE_DEPTH_COVERAGE].map(|coverage| {
                let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("particle_depth_uniform"),
                    contents: bytemuck::bytes_of(&ParticleDepthUniform {
                        coverage,
                        _padding: [0.0; 3],
                    }),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                (buffer, Default::default())
            });

        Ok(Self {
            shader,
            depth_shader,
            kernels,
            default_texture,
            vertex_buffer: device.create_buffer_init(&wgpu_buffer_init_desc(
                wgpu::BufferUsages::VERTEX,
                &vertices,
            )),
            index_buffer: device
                .create_buffer_init(&wgpu_buffer_init_desc(wgpu::BufferUsages::INDEX, &indices)),
            simulation_scene: None,
            particle_systems: HashMap::new(),
            sort_params: None,
            camera_bind_groups: Default::default(),
            texture_bind_groups: Default::default(),
            depth_uniforms,
            particle_depth: None,
            particle_depth_written: false,
        })
    }

    /// The scene depth with every particle drawn in, as the last
    /// [`Self::render`] wrote it, or `None` when it wrote none: it was not
    /// asked to or drew no particle, so the scene depth is all there is.
    pub fn particle_depth(&self) -> Option<&RenderTarget> {
        self.particle_depth
            .as_ref()
            .filter(|_| self.particle_depth_written)
    }

    /// Draws the particles of `emitters`, collected from `scene`, from
    /// `simulation` when it simulates that scene, sorted back
    /// to front from `camera_position`. Draws nothing for another scene or
    /// without a simulation.
    ///
    /// Alpha-blended particles then write `depth_target` where they cover
    /// their pixel. With `particle_depth` set, every particle then writes
    /// [`Self::particle_depth`]; without it, that texture is freed.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        render_context: &Arc<RenderContext>,
        encoder: &mut wgpu::CommandEncoder,
        asset_context: &Registries,
        scene: Option<SceneId>,
        emitters: &[ParticleEmitter],
        simulation: Option<&ParticleSimulation>,
        camera_position: &Vec3,
        camera_uniform_buffer: &wgpu::Buffer,
        color_target: &RenderTarget,
        depth_target: &RenderTarget,
        samples: u32,
        particle_depth: bool,
        counts: &mut Option<RenderCounts>,
    ) {
        self.particle_depth_written = false;
        if !particle_depth {
            self.particle_depth = None;
        }
        let Some(simulation) = simulation else {
            return;
        };
        // Per-view state lives as long as its system in the simulation.
        if self.simulation_scene != simulation.scene_id() {
            self.particle_systems.clear();
            self.simulation_scene = simulation.scene_id();
        }
        self.particle_systems
            .retain(|game_object, _| simulation.system(*game_object).is_some());
        if scene.is_none() || simulation.scene_id() != scene {
            return;
        }
        let Some(kernels) = self.view_kernels() else {
            return;
        };
        let device = render_context.device();
        let queue = render_context.queue();

        let mut draws = Vec::new();
        for emitter in emitters {
            let game_object = emitter.game_object;
            let Some(simulated) = simulation.system(game_object) else {
                continue;
            };
            let live_count = simulated.live_count();
            if live_count == 0 {
                continue;
            }
            let slot_count = simulated.capacity();
            let view = self
                .particle_systems
                .entry(game_object)
                .or_insert_with(|| ViewSystem::new(device, slot_count));
            if view.slot_count != slot_count {
                *view = ViewSystem::new(device, slot_count);
            }
            let keys = simulated.keys().clone();
            let (billboard_mode, direction, length_scale) = match emitter.rendering.billboard {
                ParticleBillboard::CameraFacing => (0, [0.0; 3], 1.0),
                ParticleBillboard::VelocityAligned { length_scale } => (1, [0.0; 3], length_scale),
                ParticleBillboard::Directional {
                    direction,
                    length_scale,
                } => (2, direction.into(), length_scale),
            };
            let texture = emitter
                .rendering
                .texture
                .get_ref(asset_context)
                .unwrap_or_else(|| self.default_texture.clone());
            let draw = ParticleDraw {
                game_object,
                keys,
                texture,
                blend_mode: emitter.rendering.blend_mode,
                live_count,
                used_slots: simulated.used_slots(),
            };
            let keys = &draw.keys;
            queue.write_buffer(
                &view.params,
                0,
                bytemuck::bytes_of(&RenderParams {
                    emitter: emitter.transform.into(),
                    camera_position: (*camera_position).into(),
                    local_space: emitter.local_space as u32,
                    slot_count: draw.used_slots,
                    sort_count: draw.sort_count(),
                    _padding: [0; 2],
                    size_curve: keys.size_curve,
                    color_gradient: keys.color_gradient,
                    intensity: emitter.rendering.intensity.max(0.0),
                    min_screen_size: emitter.rendering.min_screen_size.max(0.0),
                    length_scale: length_scale.max(1.0),
                    billboard_mode,
                    direction,
                    _render_padding: 0.0,
                }),
            );
            draws.push(draw);
        }
        if draws.is_empty() {
            return;
        }

        let sort_count = draws
            .iter()
            .filter(|draw| draw.is_sorted())
            .map(ParticleDraw::sort_count)
            .max()
            .unwrap_or(1);
        if self
            .sort_params
            .as_ref()
            .is_none_or(|params| params.count < sort_count)
        {
            self.sort_params = Some(SortPassParams::new(device, sort_count));
        }
        let sort_params = self.sort_params.as_ref().expect("just created");
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("particle_evaluate"),
                timestamp_writes: None,
            });
            for draw in &draws {
                let simulated = simulation
                    .system(draw.game_object)
                    .expect("drawn systems are simulated");
                self.particle_systems
                    .get_mut(&draw.game_object)
                    .expect("drawn systems have view state")
                    .record(
                        device,
                        &kernels,
                        sort_params,
                        simulated.particles(),
                        draw,
                        &mut pass,
                    );
            }
        }

        let camera_bind_group =
            self.camera_bind_group(device, ParticleShader::Color, camera_uniform_buffer);
        let color_format = color_target.descriptor.format;
        let depth_format = depth_target.descriptor.format;
        let mut drawn_textures = HashSet::new();
        {
            // One pass for every system, in their order: a pass each would load and store the
            // targets once per system.
            let mut render_pass = RenderUtils::overlay_pass(
                encoder,
                &color_target.view,
                Some(&depth_target.view),
                "Particle Pass",
            );
            render_pass.set_bind_group(0, &camera_bind_group, &[]);
            render_pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            render_pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint16);
            for draw in &draws {
                drawn_textures.insert(draw.texture.id());
                let texture_bind_group =
                    self.texture_bind_group(device, ParticleShader::Color, &draw.texture);
                let Some(pipeline) =
                    self.pipeline(draw.blend_mode, samples, color_format, depth_format)
                else {
                    continue;
                };
                let (instances, count) = self.particle_systems[&draw.game_object].drawn(draw);
                render_pass.set_pipeline(&pipeline);
                render_pass.set_bind_group(1, &texture_bind_group, &[]);
                render_pass.set_vertex_buffer(1, instances.slice(..));
                render_pass.draw_indexed(0..6, 0, 0..count);
                RenderUtils::count_draw(counts, 6, count);
            }
        }

        // Depth only after every colour draw, so it never hides a particle
        // from the ones drawn after it.
        let alpha: Vec<_> = draws
            .iter()
            .filter(|draw| draw.blend_mode == ParticleBlendMode::Alpha)
            .collect();
        self.render_depth(
            device,
            encoder,
            camera_uniform_buffer,
            &alpha,
            (depth_target, DepthTarget::Scene),
            samples,
            counts,
        );
        if particle_depth {
            let target = self
                .particle_depth
                .take()
                .filter(|target| {
                    target.descriptor.size == depth_target.descriptor.size
                        && target.descriptor.sample_count == depth_target.descriptor.sample_count
                        && target.descriptor.format == depth_target.descriptor.format
                })
                .unwrap_or_else(|| Self::create_particle_depth(render_context, depth_target));
            encoder.copy_texture_to_texture(
                depth_target.texture.as_image_copy(),
                target.texture.as_image_copy(),
                depth_target.descriptor.size,
            );
            self.render_depth(
                device,
                encoder,
                camera_uniform_buffer,
                &draws.iter().collect::<Vec<_>>(),
                (&target, DepthTarget::Particle),
                samples,
                counts,
            );
            self.particle_depth = Some(target);
            self.particle_depth_written = true;
        }
        self.texture_bind_groups
            .retain(|(id, _), _| drawn_textures.contains(id));
    }

    /// Records one depth-only pass into `depth_target` that writes the depth
    /// of `draws`' particles where they cover their pixel, at the coverage of
    /// the kind of depth it is.
    #[allow(clippy::too_many_arguments)]
    fn render_depth(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        camera_uniform_buffer: &wgpu::Buffer,
        draws: &[&ParticleDraw],
        (depth_target, kind): (&RenderTarget, DepthTarget),
        samples: u32,
        counts: &mut Option<RenderCounts>,
    ) {
        if draws.is_empty() {
            return;
        }
        let options = Self::depth_pipeline_options(samples, depth_target.descriptor.format);
        let Some(pipeline) = self.depth_shader.read().pipeline(&options) else {
            return;
        };
        let camera_bind_group =
            self.camera_bind_group(device, ParticleShader::Depth, camera_uniform_buffer);
        let depth_bind_group = self.depth_bind_group(device, kind);
        let bound: Vec<_> = draws
            .iter()
            .map(|draw| {
                let texture_bind_group =
                    self.texture_bind_group(device, ParticleShader::Depth, &draw.texture);
                let (instances, count) = self.particle_systems[&draw.game_object].drawn(draw);
                (texture_bind_group, instances.clone(), count)
            })
            .collect();
        let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Particle Depth Pass"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_target.view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        render_pass.set_pipeline(&pipeline);
        render_pass.set_bind_group(0, &camera_bind_group, &[]);
        render_pass.set_bind_group(2, &depth_bind_group, &[]);
        render_pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        render_pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint16);
        for (texture_bind_group, instances, count) in &bound {
            render_pass.set_bind_group(1, texture_bind_group, &[]);
            render_pass.set_vertex_buffer(1, instances.slice(..));
            render_pass.draw_indexed(0..6, 0, 0..*count);
            RenderUtils::count_draw(counts, 6, *count);
        }
    }

    /// A texture like `depth_target` that it can be copied into, that depth
    /// can be drawn into and that post-processing can read.
    fn create_particle_depth(
        render_context: &Arc<RenderContext>,
        depth_target: &RenderTarget,
    ) -> RenderTarget {
        let descriptor = &depth_target.descriptor;
        RenderTarget::new(
            render_context.clone(),
            &wgpu::TextureDescriptor {
                label: Some("particle_depth"),
                size: descriptor.size,
                mip_level_count: 1,
                sample_count: descriptor.sample_count,
                dimension: wgpu::TextureDimension::D2,
                format: descriptor.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
        )
    }

    fn shader_of(&self, which: ParticleShader) -> &AssetHandle<Shader> {
        match which {
            ParticleShader::Color => &self.shader,
            ParticleShader::Depth => &self.depth_shader,
        }
    }

    fn camera_bind_group(
        &mut self,
        device: &wgpu::Device,
        which: ParticleShader,
        camera_uniform_buffer: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        let shader = self.shader_of(which).clone();
        let shader = shader.read();
        let layout = &shader.bind_group_layouts[0];
        self.camera_bind_groups
            .entry(which)
            .or_default()
            .get_or_create((layout.clone(), camera_uniform_buffer.clone()), || {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("particle_camera_bind_group"),
                    layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: camera_uniform_buffer.as_entire_binding(),
                    }],
                })
            })
            .clone()
    }

    fn depth_bind_group(&mut self, device: &wgpu::Device, kind: DepthTarget) -> wgpu::BindGroup {
        let shader = self.depth_shader.read();
        let layout = &shader.bind_group_layouts[2];
        let (buffer, bind_group) = &mut self.depth_uniforms[kind as usize];
        bind_group
            .get_or_create((layout.clone(), buffer.clone()), || {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("particle_depth_bind_group"),
                    layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    }],
                })
            })
            .clone()
    }

    fn view_kernels(&self) -> Option<ViewKernels> {
        let shader = self.kernels.read();
        Some(ViewKernels {
            evaluate: shader.compute_pipeline("evaluate_main")?,
            sort: shader.compute_pipeline("sort_main")?,
            gather: shader.compute_pipeline("gather_main")?,
        })
    }

    /// The game objects whose per-view state the renderer keeps.
    #[cfg(test)]
    pub(crate) fn tracked_systems(&self) -> HashSet<GameObject> {
        self.particle_systems.keys().copied().collect()
    }

    /// Reads back the instances drawn for `game_object`, a system of `blend_mode`, last frame,
    /// in draw order.
    #[cfg(test)]
    pub(crate) fn read_instances(
        &self,
        render_context: &RenderContext,
        game_object: GameObject,
        blend_mode: ParticleBlendMode,
    ) -> Vec<ParticleRenderInstance> {
        let view = &self.particle_systems[&game_object];
        let drawn = match blend_mode {
            ParticleBlendMode::Alpha => &view.instances,
            ParticleBlendMode::Additive => &view.evaluated,
        };
        let mut instances: Vec<ParticleRenderInstance> =
            crate::render::read_buffer(render_context, drawn);
        instances.truncate(view.slot_count as usize);
        instances
    }

    /// Returns the particle shader's pipeline for `blend_mode` and the given
    /// targets, or `None` when wgpu rejects it. The shader builds it on first use
    /// and drops it on hot reload.
    fn pipeline(
        &self,
        blend_mode: ParticleBlendMode,
        samples: u32,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> Option<wgpu::RenderPipeline> {
        self.shader.read().pipeline(&Self::pipeline_options(
            blend_mode,
            samples,
            color_format,
            depth_format,
        ))
    }

    /// The depth passes' pipeline: no colour, and a less-than test that
    /// writes depth.
    fn depth_pipeline_options(samples: u32, depth_format: wgpu::TextureFormat) -> PipelineOptions {
        PipelineOptions::builder()
            .samples(samples)
            .cull_mode(None)
            .depth_stencil(Some(RenderUtils::depth_default(depth_format)))
            .vertex_layouts(vec![
                VertexLayout::of::<ParticleVertex>(wgpu::VertexStepMode::Vertex),
                VertexLayout::of::<ParticleRenderInstance>(wgpu::VertexStepMode::Instance),
            ])
            .build()
    }

    fn pipeline_options(
        blend_mode: ParticleBlendMode,
        samples: u32,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> PipelineOptions {
        let mut depth_stencil = RenderUtils::depth_default(depth_format);
        depth_stencil.depth_write_enabled = false;
        let color_target = match blend_mode {
            ParticleBlendMode::Alpha => RenderUtils::color_alpha_blending(color_format),
            ParticleBlendMode::Additive => RenderUtils::color_additive_blending(color_format),
        };
        PipelineOptions::builder()
            .samples(samples)
            .cull_mode(None)
            .depth_stencil(Some(depth_stencil))
            .fragment_targets(vec![Some(color_target)])
            .vertex_layouts(vec![
                VertexLayout::of::<ParticleVertex>(wgpu::VertexStepMode::Vertex),
                VertexLayout::of::<ParticleRenderInstance>(wgpu::VertexStepMode::Instance),
            ])
            .build()
    }

    fn texture_bind_group(
        &mut self,
        device: &wgpu::Device,
        which: ParticleShader,
        texture_ref: &AssetHandle<Texture>,
    ) -> wgpu::BindGroup {
        let shader = self.shader_of(which).clone();
        let shader = shader.read();
        let texture = texture_ref.read();
        let layout = &shader.bind_group_layouts[1];
        let key = (
            layout.clone(),
            texture.view.clone(),
            texture.sampler.clone(),
        );
        self.texture_bind_groups
            .entry((texture_ref.id(), which))
            .or_default()
            .get_or_create(key, || {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("particle_texture_bind_group"),
                    layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&texture.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&texture.sampler),
                        },
                    ],
                })
            })
            .clone()
    }
}

#[cfg(test)]
mod tests;
