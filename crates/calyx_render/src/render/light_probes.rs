//! Light probes: the light and the distance to the nearest surface in every
//! direction, measured at the points of a grid that fills a box.
//!
//! A [`ProbeGrid`] holds what the probes measured, and shaders read it through
//! `probe_light` in `assets/engine/shaders/common/light_probes.wgsl`. A
//! [`ProbeRenderer`] fills it: for each probe the caller draws its scene into
//! six small pictures, which are then folded into the probe's tiles. The caller
//! supplies the drawing and says how many probes to do at a time, so a renderer
//! other than the scene renderer can use probes for its own world.

use crate::assets::AssetHandle;
use crate::registries::Registries;
use crate::render::{RenderContext, SceneRendererError, Shader};
use egui_wgpu::wgpu;
use nalgebra_glm::{self as glm, vec3, Mat4, Vec3};

/// The most probes a grid has: as many as fit a texture of 8192 texels, the
/// size every device supports.
pub const MAX_PROBES: u32 = COLUMNS * (8192 / DISTANCE_TILE);

/// Probes in a row of the textures.
const COLUMNS: u32 = 128;
/// Side of a probe's tile in the light texture, border included.
const LIGHT_TILE: u32 = 8;
/// Side of a probe's tile in the distance texture, border included.
const DISTANCE_TILE: u32 = 16;
/// The pictures a probe takes, one for each side of a cube.
const FACES: u32 = 6;

/// Where a grid's probes are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProbeLayout {
    /// The box the grid lights, its least and greatest corners.
    pub bounds: [Vec3; 2],
    /// Probes along each axis, at least one.
    pub counts: [u32; 3],
}

impl ProbeLayout {
    /// The fewest probes that fill `bounds`, its least and greatest corners,
    /// no further than `spacing` apart, or further when that would take more
    /// than [`MAX_PROBES`].
    ///
    /// The box is divided into equal cells with a probe in the middle of each,
    /// so no probe is on a side of the box, where a room has its walls.
    pub fn filling(bounds: [Vec3; 2], spacing: f32) -> Self {
        let [min, max] = bounds;
        let bounds = [glm::min2(&min, &max), glm::max2(&min, &max)];
        let size = bounds[1] - bounds[0];
        let mut spacing = spacing.max(0.01);
        loop {
            // A little less than a whole cell more does not need another.
            let cells = size.map(|side| (side / spacing - 1e-3).ceil().max(1.0));
            if cells.iter().product::<f32>() <= MAX_PROBES as f32 {
                return Self {
                    bounds,
                    counts: [cells.x as u32, cells.y as u32, cells.z as u32],
                };
            }
            spacing *= 1.1;
        }
    }

    /// The number of probes.
    pub fn probes(&self) -> u32 {
        self.counts.iter().product()
    }

    /// The distance between neighbouring probes along each axis.
    pub fn spacing(&self) -> Vec3 {
        let [min, max] = self.bounds;
        let [x, y, z] = self.counts.map(|count| count as f32);
        // A flat box still has cells of some size to divide by.
        (max - min)
            .component_div(&vec3(x, y, z))
            .map(|side| side.max(1e-3))
    }

    /// The first probe's position.
    fn origin(&self) -> Vec3 {
        self.bounds[0] + self.spacing() * 0.5
    }

    /// The position of `probe`, counted along X, then Y, then Z.
    pub fn position(&self, probe: u32) -> Vec3 {
        let [x, y, _] = self.counts;
        let cell = vec3(
            (probe % x) as f32,
            (probe / x % y) as f32,
            (probe / (x * y)) as f32,
        );
        self.origin() + cell.component_mul(&self.spacing())
    }
}

/// `ProbeGrid` in `assets/engine/shaders/common/light_probes.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuProbeGrid {
    origin: [f32; 3],
    strength: f32,
    spacing: [f32; 3],
    columns: u32,
    counts: [u32; 3],
    _padding0: u32,
    box_min: [f32; 3],
    _padding1: u32,
    box_max: [f32; 3],
    _padding2: u32,
}

/// The light measured at a grid of probes.
pub struct ProbeGrid {
    layout: ProbeLayout,
    uniform: wgpu::Buffer,
    light: wgpu::TextureView,
    distance: wgpu::TextureView,
    sampler: wgpu::Sampler,
    /// The probes to measure, in order.
    order: Vec<u32>,
    /// `order` for the shader that folds the pictures.
    order_buffer: wgpu::Buffer,
    /// How many of `order` are measured.
    measured: u32,
}

impl ProbeGrid {
    /// A grid with nothing measured yet, whose light shaders multiply by
    /// `strength`.
    pub fn new(render_context: &RenderContext, layout: ProbeLayout, strength: f32) -> Self {
        Self::with_probes(
            render_context,
            layout,
            strength,
            (0..layout.probes()).collect(),
        )
    }

    /// [`Self::new`] for a caller that knows which probes matter: only
    /// `order` is measured, numbers as [`ProbeLayout::position`] takes them,
    /// first to last. The others light nothing, like probes inside an object.
    pub fn with_probes(
        render_context: &RenderContext,
        layout: ProbeLayout,
        strength: f32,
        mut order: Vec<u32>,
    ) -> Self {
        order.retain(|probe| *probe < layout.probes());
        let device = render_context.device();
        let probes = layout.probes();
        let columns = probes.min(COLUMNS);
        let texture = |label, tile| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: columns * tile,
                        height: probes.div_ceil(columns) * tile,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba16Float,
                    usage: wgpu::TextureUsages::STORAGE_BINDING
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let grid = Self {
            layout,
            uniform: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("probe_grid"),
                size: size_of::<GpuProbeGrid>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            light: texture("probe_light", LIGHT_TILE),
            distance: texture("probe_distance", DISTANCE_TILE),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("probe_sampler"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            order_buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("probe_order"),
                // A binding has at least one element.
                size: order.len().max(1) as u64 * 4,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            order,
            measured: 0,
        };
        render_context.queue().write_buffer(
            &grid.order_buffer,
            0,
            bytemuck::cast_slice(&grid.order),
        );
        grid.set_strength(render_context.queue(), strength);
        grid
    }

    /// A grid that lights nothing, to bind where there is no other.
    pub fn off(render_context: &RenderContext) -> Self {
        // No point is above the least corner and below the greatest.
        let nowhere = ProbeLayout {
            bounds: [Vec3::repeat(1.0), Vec3::repeat(-1.0)],
            counts: [1; 3],
        };
        Self::new(render_context, nowhere, 0.0)
    }

    /// Where the probes are.
    pub fn layout(&self) -> &ProbeLayout {
        &self.layout
    }

    /// Sets what shaders multiply the light by. It leaves the open sky as it
    /// is.
    pub fn set_strength(&self, queue: &wgpu::Queue, strength: f32) {
        let [min, max] = self.layout.bounds;
        let grid = GpuProbeGrid {
            origin: self.layout.origin().into(),
            strength,
            spacing: self.layout.spacing().into(),
            columns: self.layout.probes().min(COLUMNS),
            counts: self.layout.counts,
            _padding0: 0,
            box_min: min.into(),
            _padding1: 0,
            box_max: max.into(),
            _padding2: 0,
        };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&grid));
    }

    /// Whether every probe that is to be measured is. Until then the light is
    /// missing in parts of the box.
    pub fn is_complete(&self) -> bool {
        self.measured as usize == self.order.len()
    }

    /// The `ProbeGrid` uniform.
    pub fn uniform(&self) -> &wgpu::Buffer {
        &self.uniform
    }

    /// The light texture, `light_texture` of `probe_light`.
    pub fn light(&self) -> &wgpu::TextureView {
        &self.light
    }

    /// The distance texture, `distance_texture` of `probe_light`.
    pub fn distance(&self) -> &wgpu::TextureView {
        &self.distance
    }

    /// The sampler both textures are read with.
    pub fn sampler(&self) -> &wgpu::Sampler {
        &self.sampler
    }
}

/// `ProbeBatch` in `assets/engine/shaders/common/probe_pictures.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuProbeBatch {
    first: u32,
    size: u32,
    near: f32,
    far: f32,
}

/// One picture for the caller to draw.
#[derive(Clone, Copy, Debug)]
pub struct ProbePicture {
    /// The probe it is taken from.
    pub position: Vec3,
    /// World to view space, which looks down +Z.
    pub view: Mat4,
    /// View to clip space, with depth from 0 to 1.
    pub projection: Mat4,
    /// The picture's top left pixel in the target.
    pub corner: [u32; 2],
}

/// The pictures of one batch of probes, side by side in one target. The caller
/// draws all of them, each in the square of [`Self::size`] pixels at its
/// [`ProbePicture::corner`].
///
/// A pixel of [`Self::color`] holds the linear radiance that arrives from there
/// in RGB and the distance to the surface in A. The distance is negative where
/// the probe sees the back of a surface, so that a probe inside an object is
/// left out, and [`Self::SKY_DISTANCE`] where there is no surface. Those pixels
/// are the open sky that `ProbeLight` in `light_probes.wgsl` gives shares of.
///
/// The view matrices are left-handed, as the engine's world is. In a
/// right-handed world the pictures are mirrored, so triangles wind the other
/// way.
pub struct ProbePictures<'a> {
    pub pictures: &'a [ProbePicture],
    /// The side of a picture in pixels.
    pub size: u32,
    /// The size of the target in pixels.
    pub target_size: [u32; 2],
    /// The target, of [`Self::COLOR_FORMAT`].
    pub color: &'a wgpu::TextureView,
    /// A depth texture of the target's size, of [`Self::DEPTH_FORMAT`], which
    /// a shader can also read.
    pub depth: &'a wgpu::TextureView,
    /// The `ProbeBatch` uniform, for shaders that include `probe_pictures.wgsl`.
    pub batch: &'a wgpu::Buffer,
}

impl ProbePictures<'_> {
    pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
    pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
    /// The distance a pixel without a surface holds.
    pub const SKY_DISTANCE: f32 = 60000.0;
}

/// What a [`ProbeRenderer`] takes its pictures with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProbePictureOptions {
    /// The side of a picture in pixels. A lamp much smaller than a pixel can
    /// be missed.
    pub size: u32,
    /// The most probes measured in one [`ProbeRenderer::measure`].
    pub batch: u32,
    /// The distances at which the pictures start and end.
    pub near: f32,
    pub far: f32,
}

impl Default for ProbePictureOptions {
    fn default() -> Self {
        Self {
            size: 16,
            batch: 16,
            near: 0.05,
            far: 1000.0,
        }
    }
}

/// Measures the light at a grid's probes from pictures its caller draws.
pub struct ProbeRenderer {
    options: ProbePictureOptions,
    /// `engine/shaders/global_illumination/fold.wgsl`.
    fold_shader: AssetHandle<Shader>,
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    batch: wgpu::Buffer,
}

impl ProbeRenderer {
    pub fn new(
        context: &Registries,
        options: ProbePictureOptions,
    ) -> Result<Self, SceneRendererError> {
        let device = context.render_context().device();
        let [width, height] = Self::target_size(&options);
        let texture = |label, format| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        Ok(Self {
            options,
            fold_shader: SceneRendererError::load::<Shader>(
                context,
                "engine/shaders/global_illumination/fold",
            )?,
            color: texture("probe_pictures", ProbePictures::COLOR_FORMAT),
            depth: texture("probe_pictures_depth", ProbePictures::DEPTH_FORMAT),
            batch: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("probe_batch"),
                size: size_of::<GpuProbeBatch>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        })
    }

    fn target_size(options: &ProbePictureOptions) -> [u32; 2] {
        [FACES * options.size, options.batch * options.size]
    }

    /// Records into `encoder` the measuring of `grid`'s next `probes` probes,
    /// or as many as are left or fit a batch. `draw` records the drawing of
    /// their pictures. Does nothing once the grid is complete.
    ///
    /// Submit `encoder` before the next call, which uses the same target and
    /// uniform again.
    pub fn measure(
        &self,
        render_context: &RenderContext,
        encoder: &mut wgpu::CommandEncoder,
        grid: &mut ProbeGrid,
        probes: u32,
        draw: impl FnOnce(&mut wgpu::CommandEncoder, &ProbePictures),
    ) {
        let ProbePictureOptions {
            size,
            batch,
            near,
            far,
        } = self.options;
        let first = grid.measured;
        let probes = probes.min(batch).min(grid.order.len() as u32 - first);
        if probes == 0 {
            return;
        }
        render_context.queue().write_buffer(
            &self.batch,
            0,
            bytemuck::bytes_of(&GpuProbeBatch {
                first,
                size,
                near,
                far,
            }),
        );
        let projection = glm::perspective_lh_zo(1.0, 90f32.to_radians(), near, far);
        let pictures: Vec<_> = (0..probes)
            .flat_map(|row| {
                let position = grid.layout.position(grid.order[(first + row) as usize]);
                (0..FACES).map(move |face| ProbePicture {
                    position,
                    view: face_view(position, face),
                    projection,
                    corner: [face * size, row * size],
                })
            })
            .collect();
        draw(
            encoder,
            &ProbePictures {
                pictures: &pictures,
                size,
                target_size: Self::target_size(&self.options),
                color: &self.color,
                depth: &self.depth,
                batch: &self.batch,
            },
        );
        self.fold(render_context, encoder, grid, probes);
        grid.measured += probes;
    }

    /// Folds the pictures of `probes` probes into their tiles.
    fn fold(
        &self,
        render_context: &RenderContext,
        encoder: &mut wgpu::CommandEncoder,
        grid: &ProbeGrid,
        probes: u32,
    ) {
        let shader = self.fold_shader.read();
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Fold Probe Pictures"),
            timestamp_writes: None,
        });
        for (entry_point, binding, tiles) in [
            ("fold_light", 3, &grid.light),
            ("fold_distance", 4, &grid.distance),
        ] {
            // The shader logs why a kernel did not build.
            let Some(kernel) = shader.compute_pipeline(entry_point) else {
                continue;
            };
            let bind_group =
                render_context
                    .device()
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some(entry_point),
                        layout: &kernel.bind_group_layouts[0],
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: grid.uniform.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: self.batch.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::TextureView(&self.color),
                            },
                            wgpu::BindGroupEntry {
                                binding,
                                resource: wgpu::BindingResource::TextureView(tiles),
                            },
                            wgpu::BindGroupEntry {
                                binding: 5,
                                resource: grid.order_buffer.as_entire_binding(),
                            },
                        ],
                    });
            pass.set_pipeline(&kernel.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(1, 1, probes);
        }
    }
}

/// World to view space of the picture `face` taken from `position`: +X, -X, +Y,
/// -Y, +Z and -Z, as `picture_axes` in `probe_pictures.wgsl` has them.
fn face_view(position: Vec3, face: u32) -> Mat4 {
    let mut forward = Vec3::zeros();
    forward[face as usize / 2] = if face % 2 == 0 { 1.0 } else { -1.0 };
    let up = if face / 2 == 1 { Vec3::z() } else { Vec3::y() };
    glm::look_at_lh(&position, &(position + forward), &up)
}

#[cfg(test)]
mod tests;
