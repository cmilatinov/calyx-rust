use crate::render::buffer::ResizableBuffer;
use crate::render::{
    ProbeGrid, RenderContext, Shader, ShadowBindings, ShadowCamera, ShadowCaster, ShadowPlan,
    ShadowSettings,
};
use egui_wgpu::wgpu;
use std::mem::size_of;

/// An enabled light the draw collection gathered from the scene, before it
/// is packed for the GPU.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) enum Light {
    Directional {
        /// World direction the light travels along.
        direction: [f32; 3],
        color: [f32; 3],
        intensity: f32,
        /// Its shadow settings when it casts shadows.
        shadow: Option<ShadowSettings>,
    },
    Point {
        position: [f32; 3],
        range: f32,
        color: [f32; 3],
        intensity: f32,
    },
    Spot {
        position: [f32; 3],
        /// Unit world direction the cone opens along.
        direction: [f32; 3],
        range: f32,
        /// Cosines of the inner and outer cone half-angles, with
        /// `cos_inner >= cos_outer`, so the shader never takes a cosine per
        /// pixel.
        cos_inner: f32,
        cos_outer: f32,
        color: [f32; 3],
        intensity: f32,
        /// Its shadow settings when it casts shadows.
        shadow: Option<ShadowSettings>,
    },
}

impl Light {
    /// The kind's place in the light storage buffer: every directional
    /// light, then every point light, then every spot light.
    fn upload_order(&self) -> usize {
        match self {
            Light::Directional { .. } => 0,
            Light::Point { .. } => 1,
            Light::Spot { .. } => 2,
        }
    }

    /// The light with its shadow, if it casts one, whatever the distance.
    pub fn with_unlimited_shadow(mut self) -> Self {
        if let Light::Directional {
            shadow: Some(settings),
            ..
        }
        | Light::Spot {
            shadow: Some(settings),
            ..
        } = &mut self
        {
            settings.distance = f32::INFINITY;
        }
        self
    }

    /// The light as a shadow caster, or `None` when it casts no shadow.
    fn shadow_caster(&self) -> Option<ShadowCaster> {
        match *self {
            Light::Directional {
                direction,
                shadow: Some(settings),
                ..
            } => Some(ShadowCaster::Directional {
                direction: direction.into(),
                settings,
            }),
            Light::Spot {
                position,
                direction,
                range,
                cos_outer,
                shadow: Some(settings),
                ..
            } => Some(ShadowCaster::Spot {
                position: position.into(),
                direction: direction.into(),
                range,
                outer_angle: cos_outer.clamp(-1.0, 1.0).acos(),
                settings,
            }),
            _ => None,
        }
    }
}

/// A light as `Light` in `assets/engine/shaders/common/lights.wgsl` reads it. Every
/// kind shares this one layout; a kind reads only its own fields, and the
/// others are zero.
#[repr(C)]
#[derive(Default, Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuLight {
    position: [f32; 3],
    range: f32,
    direction: [f32; 3],
    cos_inner: f32,
    color: [f32; 3],
    intensity: f32,
    cos_outer: f32,
    /// The light's shadow, or -1 for none: the cascades of a directional
    /// light, or the atlas tile of a spot light (see [`ShadowPlan`]).
    shadow_index: i32,
    _padding: [f32; 2],
}

impl From<Light> for GpuLight {
    fn from(light: Light) -> Self {
        let unused = GpuLight {
            shadow_index: -1,
            ..Default::default()
        };
        match light {
            Light::Directional {
                direction,
                color,
                intensity,
                ..
            } => GpuLight {
                direction,
                color,
                intensity,
                ..unused
            },
            Light::Point {
                position,
                range,
                color,
                intensity,
            } => GpuLight {
                position,
                range,
                color,
                intensity,
                ..unused
            },
            Light::Spot {
                position,
                direction,
                range,
                cos_inner,
                cos_outer,
                color,
                intensity,
                ..
            } => GpuLight {
                position,
                range,
                direction,
                cos_inner,
                color,
                intensity,
                cos_outer,
                ..unused
            },
        }
    }
}

/// The header of `LightStorage` in `assets/engine/shaders/common/lights.wgsl`: how
/// many lights of each kind follow it, padded to the light array's 16-byte
/// alignment.
#[repr(C)]
#[derive(Default, Copy, Clone, Debug, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
struct LightStorageHeader {
    directional_count: u32,
    point_count: u32,
    spot_count: u32,
    _padding: u32,
}

/// The contents of the light storage buffer: the header, then the lights
/// grouped by kind in the header's order. The range a light sits in is its
/// kind, so the shader runs one loop per kind. Each light carries
/// its index into `shadows`.
#[derive(Debug, Default, PartialEq)]
struct PackedLights {
    header: LightStorageHeader,
    lights: Vec<GpuLight>,
    shadows: ShadowPlan,
}

impl PackedLights {
    /// Packs `lights`, giving shadows fitted to `camera` to those that cast
    /// them; without a camera no light has a shadow.
    fn new(mut lights: Vec<Light>, camera: Option<&ShadowCamera>) -> Self {
        // A stable sort keeps the scene's order within each kind, so the
        // first shadowed directional light is the scene's first.
        lights.sort_by_key(Light::upload_order);
        let casters: Vec<Option<ShadowCaster>> = lights.iter().map(Light::shadow_caster).collect();
        let (shadows, shadow_indices) = ShadowPlan::new(&casters, camera);
        let count = |order: usize| {
            lights
                .iter()
                .filter(|light| light.upload_order() == order)
                .count() as u32
        };
        Self {
            header: LightStorageHeader {
                directional_count: count(0),
                point_count: count(1),
                spot_count: count(2),
                _padding: 0,
            },
            lights: lights
                .into_iter()
                .zip(shadow_indices)
                .map(|(light, shadow_index)| GpuLight {
                    shadow_index,
                    ..GpuLight::from(light)
                })
                .collect(),
            shadows,
        }
    }
}

pub struct LightManager {
    light_storage_buffer: ResizableBuffer,
    ambient_light: [f32; 4],
    shadow_plan: ShadowPlan,
}

impl Default for LightManager {
    fn default() -> Self {
        Self {
            light_storage_buffer: ResizableBuffer::new(
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            ),
            ambient_light: [0.0, 0.0, 0.0, 1.0],
            shadow_plan: Default::default(),
        }
    }
}

impl LightManager {
    /// Packs and uploads `lights`, and takes `ambient_light`, both as the
    /// draw collection gathered them. With a camera, the lights that cast
    /// shadows get them, fitted to it; see [`Self::shadow_plan`].
    pub fn build_data(
        &mut self,
        render_context: &RenderContext,
        lights: &[Light],
        ambient_light: [f32; 4],
        shadow_camera: Option<&ShadowCamera>,
    ) {
        let device = render_context.device();
        let queue = render_context.queue();

        let packed = PackedLights::new(lights.to_vec(), shadow_camera);
        let header_size = size_of::<LightStorageHeader>();
        // The buffer holds room for at least one light, even with none to light.
        let size = (header_size + packed.lights.len().max(1) * size_of::<GpuLight>()) as u64;
        self.light_storage_buffer.resize(device, size);
        self.light_storage_buffer
            .write_buffer(device, queue, &[packed.header], None);
        if !packed.lights.is_empty() {
            self.light_storage_buffer.write_buffer(
                device,
                queue,
                packed.lights.as_slice(),
                Some(header_size as u64),
            );
        }

        self.ambient_light = ambient_light;
        self.shadow_plan = packed.shadows;
    }

    /// The shadows the last [`Self::build_data`] gave its lights.
    pub fn shadow_plan(&self) -> &ShadowPlan {
        &self.shadow_plan
    }

    pub fn ambient_light(&self) -> [f32; 4] {
        self.ambient_light
    }

    /// The light storage buffer the storage bind group binds.
    pub fn storage_buffer(&self) -> wgpu::Buffer {
        self.light_storage_buffer.get_wgpu_buffer().clone()
    }

    /// The group 2 bind group of `scene_shader`: the light storage buffer,
    /// then the shadow data, maps and sampler of
    /// `assets/engine/shaders/common/shadows.wgsl`, then the light probes of
    /// `assets/engine/shaders/common/pbr_lighting.wgsl`, for a shader that
    /// reads them.
    pub fn storage_bind_group(
        &self,
        device: &wgpu::Device,
        scene_shader: &Shader,
        shadows: &ShadowBindings<'_>,
        probes: Option<&ProbeGrid>,
    ) -> wgpu::BindGroup {
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: self
                    .light_storage_buffer
                    .get_wgpu_buffer()
                    .as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: shadows.data.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(shadows.cascades),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(shadows.atlas),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(shadows.sampler),
            },
        ];
        if let Some(probes) = probes {
            let resources = [
                probes.uniform().as_entire_binding(),
                wgpu::BindingResource::TextureView(probes.light()),
                wgpu::BindingResource::TextureView(probes.distance()),
                wgpu::BindingResource::Sampler(probes.sampler()),
            ];
            entries.extend(
                resources
                    .into_iter()
                    .zip(5..)
                    .map(|(resource, binding)| wgpu::BindGroupEntry { binding, resource }),
            );
        }
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("light_storage_bind_group"),
            layout: &scene_shader.bind_group_layouts[2],
            entries: &entries,
        })
    }
}

#[cfg(test)]
mod tests;
