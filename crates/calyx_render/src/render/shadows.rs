//! Shadow maps for directional and spot lights.
//!
//! [`ShadowPlan`] chooses, each frame, which lights get a shadow and fits
//! their light-space projections to the camera: the first shadowed
//! directional light gets [`SHADOW_CASCADE_COUNT`] cascades, and up to
//! [`MAX_SPOT_SHADOWS`] shadowed spot lights, nearest the camera first, get a
//! tile of the spot atlas. [`ShadowRenderer`] renders the plan's depth maps
//! from the scene pass's draw list and owns what the lighting shaders bind
//! beside the lights, in `assets/engine/shaders/common/shadows.wgsl`.
//!
//! `docs/design/rendering/shadows.md` describes the design.

use crate::assets::AssetHandle;
use crate::assets::AssetId;
use crate::math::{self, Transform};
use crate::profiler::{GpuScope, RenderCounts};
use crate::registries::Registries;
use crate::render::asset_render_state::LockedAssetRenderState;
use crate::render::draw_collection::static_batch::{outside_view, Bounds};
use crate::render::scene_renderer::CameraUniform;
use crate::render::{
    CachedBindGroup, Camera, DrawBatch, MaterialBindGroups, PipelineOptions, RenderUtils,
    SceneRendererError, Shader, ViewInstances, FIRST_MATERIAL_GROUP,
};
use egui_wgpu::wgpu;
use nalgebra_glm as glm;
use nalgebra_glm::{Mat4, Vec3};
use std::collections::HashMap;

/// How many cascades the shadowed directional light splits its distance into.
pub const SHADOW_CASCADE_COUNT: usize = 4;
/// Width and height in texels of each cascade.
pub const SHADOW_CASCADE_RESOLUTION: u32 = 2048;
/// How many spot lights can cast shadows at once.
pub const MAX_SPOT_SHADOWS: usize = 8;
/// Width and height in texels of the spot shadow atlas.
pub const SHADOW_ATLAS_RESOLUTION: u32 = 4096;
/// Width and height in texels of one spot light's atlas tile.
pub const SHADOW_ATLAS_TILE: u32 = 1024;
/// Tiles per atlas row.
const ATLAS_COLUMNS: u32 = SHADOW_ATLAS_RESOLUTION / SHADOW_ATLAS_TILE;
/// The blend of the practical split scheme: 0 splits the distance evenly,
/// 1 logarithmically.
const CASCADE_SPLIT_LAMBDA: f32 = 0.75;
/// The fraction of each cascade's depth range, at its far end, over which it
/// blends into the next.
const CASCADE_BLEND: f32 = 0.1;
/// Cascade radii round up to this step, in world units, so a cascade keeps
/// its size, and its texel size, as the camera turns.
const CASCADE_RADIUS_STEP: f32 = 1.0 / 16.0;
/// Constant depth bias, in units of the depth format, per unit of a light's
/// `depth_bias`.
const DEPTH_BIAS_CONSTANT: f32 = 1000.0;
/// Slope-scaled depth bias per unit of a light's `depth_bias`.
const DEPTH_BIAS_SLOPE: f32 = 2.0;
/// Extra half-angle, in degrees, a spot light's shadow frustum opens past its
/// outer cone, so filtering at the cone's edge reads inside the tile.
const SPOT_FOV_MARGIN: f32 = 2.0;
/// The widest full field of view, in degrees, of a spot light's shadow.
const SPOT_MAX_FOV: f32 = 170.0;
/// The shadow depth format.
const SHADOW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// A shadowed light's shadow settings, from its component.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct ShadowSettings {
    /// For a directional light, the view depth its cascades cover; for a
    /// spot light, the distance from the camera within which it keeps its
    /// shadow.
    pub distance: f32,
    /// Scales the shadow pass's constant and slope-scaled depth bias.
    pub depth_bias: f32,
    /// The normal offset of a shadow lookup, in shadow texels.
    pub normal_bias: f32,
    /// The radius of the disc the light shines from, or 0 for hard shadows:
    /// in world units for a spot light, and per unit of distance from it for
    /// a directional light.
    pub source_radius: f32,
}

impl ShadowSettings {
    /// The depth bias the shadow pass's pipeline applies for these settings.
    fn depth_bias_state(&self) -> wgpu::DepthBiasState {
        let bias = self.depth_bias.max(0.0);
        wgpu::DepthBiasState {
            constant: (bias * DEPTH_BIAS_CONSTANT).round() as i32,
            slope_scale: bias * DEPTH_BIAS_SLOPE,
            clamp: 0.0,
        }
    }
}

/// A light that may cast a shadow, as [`ShadowPlan::new`] reads it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) enum ShadowCaster {
    Directional {
        /// Unit world direction the light travels along.
        direction: Vec3,
        settings: ShadowSettings,
    },
    Spot {
        position: Vec3,
        /// Unit world direction the cone opens along.
        direction: Vec3,
        range: f32,
        /// The outer cone half-angle, in radians.
        outer_angle: f32,
        settings: ShadowSettings,
    },
}

/// The camera a frame's shadows are fitted to.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct ShadowCamera {
    /// Camera to world: the inverse of the scene camera's view, scale
    /// included, so a slice holds the view depths `directional_shadow`
    /// reads from that view.
    world: Mat4,
    position: Vec3,
    tan_half_fov_x: f32,
    tan_half_fov_y: f32,
    near: f32,
    far: f32,
}

impl ShadowCamera {
    pub fn new(camera: &Camera, transform: &Transform) -> Self {
        let world = transform.matrix();
        let fov_y = math::to_fov_y(camera.aspect, camera.fov_x);
        Self {
            world,
            position: transform.position,
            tan_half_fov_x: (camera.fov_x * 0.5).tan(),
            tan_half_fov_y: (fov_y * 0.5).tan(),
            near: camera.near_plane.max(1e-3),
            far: camera.far_plane,
        }
    }

    /// The world corners of the frustum slice between view depths `near`
    /// and `far`.
    fn slice_corners(&self, near: f32, far: f32) -> [Vec3; 8] {
        let mut corners = [Vec3::zeros(); 8];
        for (i, corner) in corners.iter_mut().enumerate() {
            let depth = if i < 4 { near } else { far };
            let x = if i & 1 == 0 { -1.0 } else { 1.0 };
            let y = if i & 2 == 0 { -1.0 } else { 1.0 };
            let local = glm::vec4(
                x * depth * self.tan_half_fov_x,
                y * depth * self.tan_half_fov_y,
                depth,
                1.0,
            );
            *corner = (self.world * local).xyz();
        }
        corners
    }
}

/// One view the shadow pass renders from: a cascade or a spot light.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct LightView {
    /// World to the light's view space.
    pub view: Mat4,
    /// The light's view space to clip space.
    pub projection: Mat4,
    /// The view-space depths of the projection's near and far planes.
    pub near: f32,
    pub far: f32,
}

impl LightView {
    /// World to the light's clip space.
    pub fn view_projection(&self) -> Mat4 {
        self.projection * self.view
    }

    /// The camera uniform the shadow pass binds to render this view into a
    /// map of `size` x `size` texels.
    fn camera_uniform(&self, size: u32) -> CameraUniform {
        CameraUniform::new(
            &self.view,
            &self.projection,
            self.near,
            self.far,
            [size as f32; 2],
        )
    }
}

/// The directional light's cascades.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CascadeShadow {
    /// Each cascade's view.
    pub views: [LightView; SHADOW_CASCADE_COUNT],
    /// View depth at which each cascade ends.
    pub split_far: [f32; SHADOW_CASCADE_COUNT],
    /// World size of one texel of each cascade.
    pub texel_size: [f32; SHADOW_CASCADE_COUNT],
    pub settings: ShadowSettings,
}

impl CascadeShadow {
    /// The radius of the penumbra in cascade `index`, in its UV, per unit of
    /// depth between the caster and the surface.
    fn penumbra_scale(&self, index: usize) -> f32 {
        let view = &self.views[index];
        let width = self.texel_size[index] * SHADOW_CASCADE_RESOLUTION as f32;
        self.settings.source_radius * (view.far - view.near) / width
    }
}

/// One spot light's shadow.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SpotShadowView {
    /// The light's view.
    pub view: LightView,
    /// The atlas tile it renders into, also its `shadow_index`.
    pub tile: u32,
    /// World size of one texel per unit of distance from the light.
    pub texel_scale: f32,
    pub settings: ShadowSettings,
}

impl SpotShadowView {
    /// The tile's top left texel in the atlas.
    pub fn tile_origin(&self) -> (u32, u32) {
        tile_origin(self.tile)
    }

    /// The radius of the light in atlas UV, as a map one unit of distance
    /// from it sees it.
    fn source_radius_uv(&self) -> f32 {
        self.settings.source_radius / (self.texel_scale * SHADOW_ATLAS_RESOLUTION as f32)
    }

    /// The radius of the penumbra, in atlas UV, per unit of depth between
    /// the caster and the surface. The radius is `source_radius_uv` times the
    /// difference of the two inverse distances from the light, and the
    /// projection's depth is linear in the inverse distance.
    fn penumbra_scale(&self) -> f32 {
        let LightView { near, far, .. } = self.view;
        self.source_radius_uv() * (far - near) / (far * near)
    }
}

/// The top left texel of atlas tile `tile`, filled row by row.
pub(crate) fn tile_origin(tile: u32) -> (u32, u32) {
    (
        (tile % ATLAS_COLUMNS) * SHADOW_ATLAS_TILE,
        (tile / ATLAS_COLUMNS) * SHADOW_ATLAS_TILE,
    )
}

/// Which lights get a shadow this frame, and their light-space projections.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ShadowPlan {
    pub directional: Option<CascadeShadow>,
    pub spots: Vec<SpotShadowView>,
}

impl ShadowPlan {
    /// Plans the shadows of `casters`, fitted to `camera`, and returns each
    /// caster's shadow index, -1 for none, in `casters` order. `None` in
    /// `casters` marks a light that casts no shadow; without a camera no
    /// light gets one.
    ///
    /// The first directional caster gets the cascades, index 0. Spot casters
    /// within their shadow distance of the camera get atlas tiles, nearest
    /// first, up to [`MAX_SPOT_SHADOWS`]; the tile is the index.
    pub fn new(
        casters: &[Option<ShadowCaster>],
        camera: Option<&ShadowCamera>,
    ) -> (Self, Vec<i32>) {
        let mut indices = vec![-1; casters.len()];
        let Some(camera) = camera else {
            return (Self::default(), indices);
        };
        let mut plan = Self::default();

        if let Some((index, direction, settings)) =
            casters
                .iter()
                .enumerate()
                .find_map(|(index, caster)| match caster {
                    Some(ShadowCaster::Directional {
                        direction,
                        settings,
                    }) => Some((index, *direction, *settings)),
                    _ => None,
                })
        {
            plan.directional = Some(fit_cascades(camera, direction, settings));
            indices[index] = 0;
        }

        let mut spots: Vec<(usize, f32)> = casters
            .iter()
            .enumerate()
            .filter_map(|(index, caster)| match caster {
                Some(ShadowCaster::Spot {
                    position, settings, ..
                }) => {
                    let distance = (position - camera.position).norm();
                    (distance <= settings.distance).then_some((index, distance))
                }
                _ => None,
            })
            .collect();
        spots.sort_by(|a, b| a.1.total_cmp(&b.1));
        for (tile, (index, _)) in spots.into_iter().take(MAX_SPOT_SHADOWS).enumerate() {
            let Some(ShadowCaster::Spot {
                position,
                direction,
                range,
                outer_angle,
                settings,
            }) = casters[index]
            else {
                unreachable!("only spot casters were kept");
            };
            plan.spots.push(fit_spot(
                tile as u32,
                position,
                direction,
                range,
                outer_angle,
                settings,
            ));
            indices[index] = tile as i32;
        }
        (plan, indices)
    }

    /// Whether any light casts a shadow this frame.
    pub fn is_empty(&self) -> bool {
        self.directional.is_none() && self.spots.is_empty()
    }

    /// How many lights cast a shadow this frame.
    pub fn light_count(&self) -> u32 {
        u32::from(self.directional.is_some()) + self.spots.len() as u32
    }
}

/// The view depths at which each cascade ends, between `near` and `far`, by
/// the practical split scheme: a blend of even and logarithmic splits.
pub(crate) fn cascade_splits(near: f32, far: f32) -> [f32; SHADOW_CASCADE_COUNT] {
    let far = far.max(near * 1.001);
    std::array::from_fn(|i| {
        let fraction = (i + 1) as f32 / SHADOW_CASCADE_COUNT as f32;
        let logarithmic = near * (far / near).powf(fraction);
        let even = near + (far - near) * fraction;
        CASCADE_SPLIT_LAMBDA * logarithmic + (1.0 - CASCADE_SPLIT_LAMBDA) * even
    })
}

/// The view depth from which cascade `index` is fitted: the camera's `near`
/// plane for the first, and for the others where the previous cascade starts
/// blending into it. `directional_shadow` in `engine/shaders/common/shadows.wgsl`
/// blends over the last [`CASCADE_BLEND`] of a cascade's range, measured
/// from the split before it (0 for the first cascade), so the band reads both
/// maps.
fn cascade_fit_start(near: f32, splits: &[f32; SHADOW_CASCADE_COUNT], index: usize) -> f32 {
    if index == 0 {
        return near;
    }
    let far = splits[index - 1];
    let previous = if index >= 2 { splits[index - 2] } else { 0.0 };
    (far - (far - previous) * CASCADE_BLEND).max(near)
}

/// An up axis that is never parallel to `direction`.
fn up_for(direction: &Vec3) -> Vec3 {
    if direction.y.abs() > 0.99 {
        Vec3::z()
    } else {
        Vec3::y()
    }
}

fn fit_cascades(camera: &ShadowCamera, direction: Vec3, settings: ShadowSettings) -> CascadeShadow {
    let direction = direction.try_normalize(f32::EPSILON).unwrap_or(-Vec3::y());
    let far = settings.distance.max(camera.near * 2.0).min(camera.far);
    let split_far = cascade_splits(camera.near, far);
    // The light's rotation, about the world origin: snapping in this space
    // moves a cascade only in whole texels.
    let light_view = glm::look_at_lh(&Vec3::zeros(), &direction, &up_for(&direction));
    let mut views = [LightView {
        view: light_view,
        projection: Mat4::identity(),
        near: 0.0,
        far: 1.0,
    }; SHADOW_CASCADE_COUNT];
    let mut texel_size = [0.0; SHADOW_CASCADE_COUNT];
    for i in 0..SHADOW_CASCADE_COUNT {
        let corners =
            camera.slice_corners(cascade_fit_start(camera.near, &split_far, i), split_far[i]);
        let center = corners.iter().sum::<Vec3>() / corners.len() as f32;
        let radius = corners
            .iter()
            .map(|corner| (corner - center).norm())
            .fold(0.0f32, f32::max);
        // The slice's shape is fixed relative to the camera, so its bounding
        // sphere's radius is too; rounding hides float noise.
        let radius = ((radius / CASCADE_RADIUS_STEP).ceil() * CASCADE_RADIUS_STEP).max(0.01);
        // The map spans the sphere plus a texel each side, which snapping
        // the center to a texel may take up.
        let texel = 2.0 * radius / (SHADOW_CASCADE_RESOLUTION - 2) as f32;
        let half = radius + texel;
        let center = light_view * glm::vec4(center.x, center.y, center.z, 1.0);
        let x = (center.x / texel).floor() * texel;
        let y = (center.y / texel).floor() * texel;
        // Casters up to the shadow distance towards the light, outside the
        // sphere, still draw into the cascade.
        let (z_near, z_far) = (center.z - radius - far, center.z + radius);
        views[i] = LightView {
            view: light_view,
            projection: glm::ortho_lh_zo(x - half, x + half, y - half, y + half, z_near, z_far),
            near: z_near,
            far: z_far,
        };
        texel_size[i] = texel;
    }
    CascadeShadow {
        views,
        split_far,
        texel_size,
        settings,
    }
}

fn fit_spot(
    tile: u32,
    position: Vec3,
    direction: Vec3,
    range: f32,
    outer_angle: f32,
    settings: ShadowSettings,
) -> SpotShadowView {
    let direction = direction.try_normalize(f32::EPSILON).unwrap_or(Vec3::z());
    let fov =
        (2.0 * outer_angle + 2.0 * SPOT_FOV_MARGIN.to_radians()).min(SPOT_MAX_FOV.to_radians());
    let far = range.max(0.1);
    let near = (far * 0.01).clamp(0.02, 0.5);
    let view = glm::look_at_lh(&position, &(position + direction), &up_for(&direction));
    let projection = glm::perspective_lh_zo(1.0, fov, near, far);
    SpotShadowView {
        view: LightView {
            view,
            projection,
            near,
            far,
        },
        tile,
        texel_scale: 2.0 * (fov * 0.5).tan() / SHADOW_ATLAS_TILE as f32,
        settings,
    }
}

/// One cascade as `ShadowCascade` in `assets/engine/shaders/common/shadows.wgsl`
/// reads it.
#[repr(C)]
#[derive(Default, Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuShadowCascade {
    view_projection: [[f32; 4]; 4],
    split_far: f32,
    texel_size: f32,
    penumbra_scale: f32,
    _padding: f32,
}

/// One spot shadow as `SpotShadow` in `assets/engine/shaders/common/shadows.wgsl`
/// reads it.
#[repr(C)]
#[derive(Default, Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuSpotShadow {
    view_projection: [[f32; 4]; 4],
    tile_offset: [f32; 2],
    texel_scale: f32,
    normal_bias: f32,
    penumbra_scale: f32,
    source_radius: f32,
    _padding: [f32; 2],
}

/// `ShadowData` in `assets/engine/shaders/common/shadows.wgsl`.
#[repr(C)]
#[derive(Default, Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuShadowData {
    cascades: [GpuShadowCascade; SHADOW_CASCADE_COUNT],
    spots: [GpuSpotShadow; MAX_SPOT_SHADOWS],
    cascade_blend: f32,
    directional_normal_bias: f32,
    atlas_tile_size: f32,
    atlas_texel: f32,
    cascade_texel: f32,
    _padding: [f32; 3],
}

impl From<&ShadowPlan> for GpuShadowData {
    fn from(plan: &ShadowPlan) -> Self {
        let mut data = GpuShadowData {
            cascade_blend: CASCADE_BLEND,
            atlas_tile_size: SHADOW_ATLAS_TILE as f32 / SHADOW_ATLAS_RESOLUTION as f32,
            atlas_texel: 1.0 / SHADOW_ATLAS_RESOLUTION as f32,
            cascade_texel: 1.0 / SHADOW_CASCADE_RESOLUTION as f32,
            ..Default::default()
        };
        if let Some(cascades) = &plan.directional {
            data.directional_normal_bias = cascades.settings.normal_bias.max(0.0);
            for (i, cascade) in data.cascades.iter_mut().enumerate() {
                *cascade = GpuShadowCascade {
                    view_projection: cascades.views[i].view_projection().into(),
                    split_far: cascades.split_far[i],
                    texel_size: cascades.texel_size[i],
                    penumbra_scale: cascades.penumbra_scale(i),
                    _padding: 0.0,
                };
            }
        }
        for spot in &plan.spots {
            let (x, y) = spot.tile_origin();
            data.spots[spot.tile as usize] = GpuSpotShadow {
                view_projection: spot.view.view_projection().into(),
                tile_offset: [
                    x as f32 / SHADOW_ATLAS_RESOLUTION as f32,
                    y as f32 / SHADOW_ATLAS_RESOLUTION as f32,
                ],
                texel_scale: spot.texel_scale,
                normal_bias: spot.settings.normal_bias.max(0.0),
                penumbra_scale: spot.penumbra_scale(),
                source_radius: spot.source_radius_uv(),
                _padding: [0.0; 2],
            };
        }
        data
    }
}

/// A depth texture shadows render into, with the views the passes and the
/// lighting bind.
struct ShadowTexture {
    _texture: wgpu::Texture,
    /// The view the lighting shaders sample.
    sample_view: wgpu::TextureView,
    /// One render-attachment view per layer.
    layer_views: Vec<wgpu::TextureView>,
}

impl ShadowTexture {
    fn new(device: &wgpu::Device, label: &str, size: u32, layers: u32, array: bool) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: layers,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SHADOW_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let sample_view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some(label),
            dimension: Some(if array {
                wgpu::TextureViewDimension::D2Array
            } else {
                wgpu::TextureViewDimension::D2
            }),
            ..Default::default()
        });
        let layer_views = (0..layers)
            .map(|layer| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    label: Some(label),
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: layer,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        Self {
            _texture: texture,
            sample_view,
            layer_views,
        }
    }
}

/// What the last [`ShadowRenderer::render`] drew, for tests and diagnostics.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ShadowFrameStats {
    /// Cascades rendered for the directional light.
    pub cascades: usize,
    /// Spot light tiles rendered into the atlas.
    pub spot_tiles: usize,
    /// Mesh instances drawn, summed over every cascade and tile.
    pub caster_instances: u32,
}

/// The shadow resources the lighting shaders bind in group 2, after the
/// light storage buffer.
pub(crate) struct ShadowBindings<'a> {
    pub data: &'a wgpu::Buffer,
    pub cascades: &'a wgpu::TextureView,
    pub atlas: &'a wgpu::TextureView,
    pub sampler: &'a wgpu::Sampler,
}

/// Renders a frame's [`ShadowPlan`] into the cascade array and the spot
/// atlas, and owns what the lighting shaders bind to read them. Each scene
/// renderer has its own, since cascades follow its camera.
pub(crate) struct ShadowRenderer {
    shader: AssetHandle<Shader>,
    /// The shadow pass of alpha-masked PBR materials, which discards where
    /// the scene pass does.
    masked_shader: AssetHandle<Shader>,
    /// The PBR shader, whose materials' bind groups the masked pass binds.
    pbr_shader_id: AssetId,
    data_buffer: wgpu::Buffer,
    /// One camera uniform per cascade, then per atlas tile.
    view_buffers: Vec<wgpu::Buffer>,
    view_bind_groups: Vec<CachedBindGroup<(wgpu::BindGroupLayout, wgpu::Buffer)>>,
    /// Whether the device clamps depth (`DEPTH_CLIP_CONTROL`), so the
    /// cascades flatten casters past their near plane onto it.
    clamp_cascade_depth: bool,
    /// Allocated only while the directional light casts a shadow.
    cascades: Option<ShadowTexture>,
    /// Allocated only while a spot light casts a shadow.
    atlas: Option<ShadowTexture>,
    /// 1x1 stand-ins bound while a map is not allocated; nothing samples
    /// them, since no light then has a shadow index into them.
    fallback_cascades: ShadowTexture,
    fallback_atlas: ShadowTexture,
    sampler: wgpu::Sampler,
    stats: ShadowFrameStats,
}

impl ShadowRenderer {
    pub fn new(context: &Registries) -> Result<Self, SceneRendererError> {
        let device = context.render_context().device();
        let shader = SceneRendererError::load::<Shader>(context, "engine/shaders/mesh/shadow")?;
        let masked_shader =
            SceneRendererError::load::<Shader>(context, "engine/shaders/mesh/shadow_masked")?;
        let pbr_shader_id =
            SceneRendererError::load::<Shader>(context, "engine/shaders/mesh/pbr")?.id();
        let uniform = |label: &str, size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let views = SHADOW_CASCADE_COUNT + MAX_SPOT_SHADOWS;
        let clamp_cascade_depth = device
            .features()
            .contains(wgpu::Features::DEPTH_CLIP_CONTROL);
        if !clamp_cascade_depth {
            log::warn!(
                "The device cannot clamp depth (DEPTH_CLIP_CONTROL): directional shadows clip                  casters further towards the light than their shadow distance"
            );
        }
        Ok(Self {
            shader,
            masked_shader,
            pbr_shader_id,
            data_buffer: uniform("shadow_data", size_of::<GpuShadowData>()),
            view_buffers: (0..views)
                .map(|_| uniform("shadow_view", size_of::<CameraUniform>()))
                .collect(),
            view_bind_groups: (0..views).map(|_| Default::default()).collect(),
            clamp_cascade_depth,
            cascades: None,
            atlas: None,
            fallback_cascades: ShadowTexture::new(device, "shadow_cascades_fallback", 1, 1, true),
            fallback_atlas: ShadowTexture::new(device, "shadow_atlas_fallback", 1, 1, false),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("shadow_sampler"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::FilterMode::Nearest,
                compare: Some(wgpu::CompareFunction::LessEqual),
                ..Default::default()
            }),
            stats: Default::default(),
        })
    }

    /// What the last frame drew.
    pub fn stats(&self) -> ShadowFrameStats {
        self.stats
    }

    /// Whether the cascade array and the spot atlas are allocated.
    pub fn allocated(&self) -> (bool, bool) {
        (self.cascades.is_some(), self.atlas.is_some())
    }

    /// What the lighting shaders bind to read this frame's shadows.
    pub fn bindings(&self) -> ShadowBindings<'_> {
        ShadowBindings {
            data: &self.data_buffer,
            cascades: &self
                .cascades
                .as_ref()
                .unwrap_or(&self.fallback_cascades)
                .sample_view,
            atlas: &self
                .atlas
                .as_ref()
                .unwrap_or(&self.fallback_atlas)
                .sample_view,
            sampler: &self.sampler,
        }
    }

    /// Uploads `plan` and renders its shadow maps, before the scene pass that
    /// samples them. Each map draws every batch of `draw_list` that casts
    /// shadows, the scene pass's own list, so a mesh the scene skips casts
    /// no shadow. A map no light needs is released.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        plan: &ShadowPlan,
        assets: &LockedAssetRenderState,
        view_instances: &ViewInstances,
        material_bind_groups: &MaterialBindGroups,
        draw_list: &[DrawBatch],
        batch_bounds: &HashMap<AssetId, Bounds>,
        counts: &mut Option<RenderCounts>,
    ) {
        self.stats = Default::default();
        queue.write_buffer(
            &self.data_buffer,
            0,
            bytemuck::cast_slice(&[GpuShadowData::from(plan)]),
        );
        if plan.directional.is_none() {
            self.cascades = None;
        }
        if plan.spots.is_empty() {
            self.atlas = None;
        }
        if plan.is_empty() {
            return;
        }
        // Only a frame with shadows shows them in the profile.
        let mut encoder = GpuScope::new(encoder, "Shadows");

        let shader = self.shader.read();
        let masked_shader = self.masked_shader.read();
        let masking = assets
            .shader(self.pbr_shader_id)
            .is_some_and(|pbr| masked_shader.shares_material_group(2, pbr, FIRST_MATERIAL_GROUP));
        let casters = Casters {
            assets,
            view_instances,
            material_bind_groups,
            pbr_shader_id: self.pbr_shader_id,
            masking,
            draw_list,
            batch_bounds,
        };
        let pipelines = |settings: &ShadowSettings, clamp_depth: bool| {
            let options = Self::pipeline_options(settings, clamp_depth);
            CasterPipelines {
                plain: shader.pipeline(&options),
                masked: masked_shader.pipeline(&options),
            }
        };
        let layout = shader.bind_group_layouts[0].clone();
        let mut view_bind_group = |index: usize, uniform: CameraUniform| {
            queue.write_buffer(
                &self.view_buffers[index],
                0,
                bytemuck::cast_slice(&[uniform]),
            );
            let buffer = &self.view_buffers[index];
            self.view_bind_groups[index]
                .get_or_create((layout.clone(), buffer.clone()), || {
                    device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("shadow_view_bind_group"),
                        layout: &layout,
                        entries: &[wgpu::BindGroupEntry {
                            binding: 0,
                            resource: buffer.as_entire_binding(),
                        }],
                    })
                })
                .clone()
        };

        if let Some(cascade_plan) = &plan.directional {
            let cascades = self.cascades.get_or_insert_with(|| {
                log::info!(
                    "Allocating {SHADOW_CASCADE_COUNT} shadow cascades of \
                     {SHADOW_CASCADE_RESOLUTION}x{SHADOW_CASCADE_RESOLUTION}"
                );
                ShadowTexture::new(
                    device,
                    "shadow_cascades",
                    SHADOW_CASCADE_RESOLUTION,
                    SHADOW_CASCADE_COUNT as u32,
                    true,
                )
            });
            let pipelines = pipelines(&cascade_plan.settings, self.clamp_cascade_depth);
            for (i, view) in cascade_plan.views.iter().enumerate() {
                let bind_group = view_bind_group(i, view.camera_uniform(SHADOW_CASCADE_RESOLUTION));
                let mut encoder = GpuScope::new_with(&mut encoder, || format!("Cascade {i}"));
                let mut pass =
                    Self::begin_pass(&mut encoder, &cascades.layer_views[i], "Shadow Cascade");
                pass.set_bind_group(0, &bind_group, &[]);
                self.stats.caster_instances +=
                    casters.draw(&mut pass, &pipelines, &view.view_projection(), counts);
                self.stats.cascades += 1;
            }
        }

        if !plan.spots.is_empty() {
            let atlas = self.atlas.get_or_insert_with(|| {
                log::info!(
                    "Allocating the {SHADOW_ATLAS_RESOLUTION}x{SHADOW_ATLAS_RESOLUTION} spot \
                     shadow atlas"
                );
                ShadowTexture::new(device, "shadow_atlas", SHADOW_ATLAS_RESOLUTION, 1, false)
            });
            let bind_groups: Vec<_> = plan
                .spots
                .iter()
                .map(|spot| {
                    view_bind_group(
                        SHADOW_CASCADE_COUNT + spot.tile as usize,
                        spot.view.camera_uniform(SHADOW_ATLAS_TILE),
                    )
                })
                .collect();
            let mut encoder = GpuScope::new(&mut encoder, "Spot atlas");
            let mut pass =
                Self::begin_pass(&mut encoder, &atlas.layer_views[0], "Spot Shadow Atlas");
            for (spot, bind_group) in plan.spots.iter().zip(&bind_groups) {
                let (x, y) = spot.tile_origin();
                let tile = SHADOW_ATLAS_TILE;
                pass.set_viewport(x as f32, y as f32, tile as f32, tile as f32, 0.0, 1.0);
                pass.set_scissor_rect(x, y, tile, tile);
                pass.set_bind_group(0, bind_group, &[]);
                self.stats.caster_instances += casters.draw(
                    &mut pass,
                    &pipelines(&spot.settings, false),
                    &spot.view.view_projection(),
                    counts,
                );
                self.stats.spot_tiles += 1;
            }
        }
    }

    /// The depth-only pipeline of a light with `settings`: single-sample, no
    /// color, both faces drawn so open meshes such as planes still cast, and
    /// the light's depth bias. With `clamp_depth`, a caster past the near
    /// plane is flattened onto it rather than clipped, so it still casts.
    fn pipeline_options(settings: &ShadowSettings, clamp_depth: bool) -> PipelineOptions {
        PipelineOptions::builder()
            .samples(1)
            .cull_mode(None)
            .unclipped_depth(clamp_depth)
            .fragment_targets(vec![])
            .depth_stencil(Some(wgpu::DepthStencilState {
                bias: settings.depth_bias_state(),
                ..RenderUtils::depth_default(SHADOW_FORMAT)
            }))
            .build()
    }

    fn begin_pass<'e>(
        encoder: &'e mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        label: &str,
    ) -> wgpu::RenderPass<'e> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[],
            depth_stencil_attachment: Some(RenderUtils::depth_stencil_attachment(view, 1.0, None)),
            timestamp_writes: None,
            occlusion_query_set: None,
        })
    }
}

/// The shadow pipelines of one light's depth bias.
struct CasterPipelines {
    /// `engine/shaders/mesh/shadow.wgsl`, for every caster but masked ones.
    plain: Option<wgpu::RenderPipeline>,
    /// `engine/shaders/mesh/shadow_masked.wgsl`, for PBR materials with an
    /// `alpha_cutoff`.
    masked: Option<wgpu::RenderPipeline>,
}

/// What every cascade and tile draws: the shadow-casting batches of the
/// scene pass's draw list that can fall in its view.
struct Casters<'a> {
    assets: &'a LockedAssetRenderState<'a>,
    view_instances: &'a ViewInstances,
    material_bind_groups: &'a MaterialBindGroups,
    pbr_shader_id: AssetId,
    /// Whether the masked shader's group 2 binds the PBR materials' group:
    /// a hot reload of one of the two shaders can change it until the other
    /// follows, and masked casters then cast unmasked shadows.
    masking: bool,
    draw_list: &'a [DrawBatch],
    /// The world bounds of the static batches, by merged mesh. A batch
    /// whose bounds lie outside a cascade's or tile's view casts nothing
    /// into it and is skipped there; batches without bounds always draw.
    batch_bounds: &'a HashMap<AssetId, Bounds>,
}

impl Casters<'_> {
    /// The material bind group a batch's masked shadow binds as group 2, or
    /// `None` when the batch draws without masking: its shader is not the
    /// PBR shader, whose material layout the masked shader shares, or its
    /// material never discards.
    fn mask(&self, batch: &DrawBatch) -> Option<&wgpu::BindGroup> {
        if !self.masking || batch.shader_id != self.pbr_shader_id {
            return None;
        }
        let material = self.assets.material(batch.mat_id)?;
        if material.alpha_cutoff() <= 0.0 {
            return None;
        }
        self.material_bind_groups.get(&batch.mat_id)?.get(&3)
    }

    /// Draws every shadow-casting batch that can fall in the light view
    /// `clip_from_world` into `pass`, whose group 0 is bound to that view,
    /// and returns how many instances it drew. A batch whose pipeline failed
    /// to build is skipped.
    ///
    /// Only the view's side planes cull: a caster between the light and
    /// the view's near plane still casts, its depth clamped onto the plane.
    fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        pipelines: &CasterPipelines,
        clip_from_world: &Mat4,
        counts: &mut Option<RenderCounts>,
    ) -> u32 {
        let mut drawn = 0;
        let mut masked_bound = None;
        let in_view = |batch: &&DrawBatch| {
            self.batch_bounds
                .get(&batch.mesh_id)
                .is_none_or(|bounds| !outside_view(clip_from_world, bounds))
        };
        for batch in self
            .draw_list
            .iter()
            .filter(|batch| batch.cast_shadows)
            .filter(in_view)
        {
            let Some(mesh) = self.assets.mesh(batch.mesh_id) else {
                continue;
            };
            let Some(instance_group) = self.view_instances.bind_group(batch.mesh_id) else {
                continue;
            };
            let mask = self.mask(batch);
            let Some(pipeline) = (match mask {
                Some(_) => &pipelines.masked,
                None => &pipelines.plain,
            }) else {
                continue;
            };
            if masked_bound != Some(mask.is_some()) {
                pass.set_pipeline(pipeline);
                masked_bound = Some(mask.is_some());
            }
            if let Some(material_group) = mask {
                pass.set_bind_group(2, material_group, &[]);
            }
            pass.set_bind_group(1, instance_group, &[]);
            mesh.bind(pass);
            mesh.draw_instanced(pass, batch.level, batch.instances.clone(), counts);
            drawn += batch.instances.len() as u32;
        }
        drawn
    }
}

#[cfg(test)]
mod tests;
