use egui_wgpu::wgpu;
use egui_wgpu::wgpu::util::DeviceExt;
use egui_wgpu::wgpu::BufferUsages;
use image::{imageops, RgbaImage};
use legion::storage::ComponentTypeId;
use legion::{Entity, IntoQuery};
use nalgebra_glm::{vec3, vec4, Mat4, Vec3};
use rapier3d::pipeline::DebugRenderPipeline;
use std::collections::HashMap;
use std::default::Default;
use std::path::Path;
use uuid::Uuid;

use crate::assets::mesh::{Mesh, Vertex};
use crate::assets::Asset;
use crate::component::{ComponentReadContext, ReflectComponentGizmos};
use crate::math::Transform;
use crate::physics::PhysicsDebugRenderer;
use crate::registries::Registries;
use crate::render::mesh_cache::GpuMesh;
use crate::render::overlay::{OverlayContext, OverlayPass};
use crate::render::{GizmoCategory, GizmoInstance, GizmoOptions, Gizmos, RenderUtils};
use crate::scene::{HierarchyVisibility, Scene};

use super::buffer::wgpu_buffer_init_desc;
use super::{Camera, PipelineOptions, SceneRendererError, Shader};

const HIDDEN_GIZMO_OPACITY: f32 = 0.35;
/// Gizmo instances one instance uniform buffer holds: `MAX_INSTANCES` in
/// `engine/shaders/editor/gizmos.wgsl`.
const MAX_GIZMO_INSTANCES: usize = 30;
const PHOSPHOR_ICON_ATLAS_PNG: &[u8] =
    include_bytes!("../../../../resources/icons/phosphor_regular.png");
const PHOSPHOR_CAMERA_FILL_RECT: (u32, u32, u32, u32) = (4622, 794, 128, 128);
const PHOSPHOR_LIGHTBULB_FILL_RECT: (u32, u32, u32, u32) = (1850, 2774, 128, 128);

/// Collects and renders debug gizmos for scenes and physics.
pub struct GizmoRenderer {
    registries: Registries,

    samples: u32,
    circle_list: Vec<GizmoInstance>,
    cube_list: Vec<GizmoInstance>,

    wire_circle_mesh: GpuMesh,
    wire_cube_mesh: GpuMesh,
    lines_mesh: Mesh,
    points_mesh: Mesh,
    icons_mesh: Mesh,
    lines_gpu: UploadedMesh,
    points_gpu: UploadedMesh,
    icons_gpu: UploadedMesh,

    shader: Shader,
    icon_shader: Shader,
    icon_object_id_shader: Shader,
    icon_silhouette_shader: Shader,
    gizmo_bind_group: wgpu::BindGroup,
    icon_texture: IconTexture,
    lines_bind_group: wgpu::BindGroup,
    points_bind_group: wgpu::BindGroup,

    circle_instances: InstanceChunks,
    cube_instances: InstanceChunks,
}

/// Instance uniform buffers holding at most `MAX_GIZMO_INSTANCES` gizmo
/// instances each, so lists beyond the cap are drawn in further batches.
struct InstanceChunks {
    label: &'static str,
    chunks: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
}

impl InstanceChunks {
    fn new(label: &'static str) -> Self {
        Self {
            label,
            chunks: Vec::new(),
        }
    }

    /// Uploads `instances` split into cap-sized chunks, growing buffers as needed.
    fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        instances: &[GizmoInstance],
    ) {
        for (index, batch) in instances.chunks(MAX_GIZMO_INSTANCES).enumerate() {
            if index >= self.chunks.len() {
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(self.label),
                    size: (size_of::<GizmoInstance>() * MAX_GIZMO_INSTANCES) as u64,
                    usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(self.label),
                    layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    }],
                });
                self.chunks.push((buffer, bind_group));
            }
            queue.write_buffer(
                &self.chunks[index].0,
                0 as wgpu::BufferAddress,
                bytemuck::cast_slice(batch),
            );
        }
    }
}

struct IconTexture {
    _texture: wgpu::Texture,
    _view: wgpu::TextureView,
    _sampler: wgpu::Sampler,
    bind_group: wgpu::BindGroup,
    object_id_bind_group: wgpu::BindGroup,
}

impl GizmoRenderer {
    /// Creates a gizmo renderer bound to `camera_uniform_buffer`.
    pub fn new(
        game: &Registries,
        camera_uniform_buffer: &wgpu::Buffer,
        samples: u32,
    ) -> Result<Self, SceneRendererError> {
        let device = game.render_context().device();
        let queue = game.render_context().queue();

        let single_instance_buffer = device.create_buffer_init(&wgpu_buffer_init_desc(
            BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            &[GizmoInstance {
                transform: Mat4::identity().into(),
                color: [1.0; 4],
                enable_normals: 0,
                use_uv_colors: 1,
                on_top: 0,
                _padding: Default::default(),
            }; MAX_GIZMO_INSTANCES],
        ));

        let shader = Self::load_shader(game, Path::new("engine/shaders/editor/gizmos.wgsl"))?;
        let icon_shader =
            Self::load_shader(game, Path::new("engine/shaders/editor/gizmo_icons.wgsl"))?;
        let icon_object_id_shader = Self::load_shader(
            game,
            Path::new("engine/shaders/editor/gizmo_icon_object_id.wgsl"),
        )?;
        let icon_silhouette_shader = Self::load_shader(
            game,
            Path::new("engine/shaders/editor/gizmo_icon_silhouette.wgsl"),
        )?;

        let gizmo_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gizmo_bind_group"),
            layout: &shader.bind_group_layouts[0],
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_uniform_buffer.as_entire_binding(),
            }],
        });

        let lines_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lines_bind_group"),
            layout: &shader.bind_group_layouts[1],
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: single_instance_buffer.as_entire_binding(),
            }],
        });

        let points_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("points_bind_group"),
            layout: &shader.bind_group_layouts[1],
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: single_instance_buffer.as_entire_binding(),
            }],
        });

        let icon_texture = Self::create_icon_texture(
            device,
            queue,
            &icon_shader.bind_group_layouts[1],
            &icon_object_id_shader.bind_group_layouts[1],
        );

        Ok(Self {
            samples,
            circle_list: Vec::new(),
            cube_list: Vec::new(),

            wire_circle_mesh: GpuMesh::new(device, &wire_circle()),
            wire_cube_mesh: GpuMesh::new(device, &wire_cube()),
            lines_mesh: Mesh::new(),
            points_mesh: Mesh::new(),
            icons_mesh: Mesh::new(),
            lines_gpu: Default::default(),
            points_gpu: Default::default(),
            icons_gpu: Default::default(),

            shader,
            icon_shader,
            icon_object_id_shader,
            icon_silhouette_shader,
            gizmo_bind_group,
            icon_texture,
            lines_bind_group,
            points_bind_group,

            circle_instances: InstanceChunks::new("circle_instance_buffer"),
            cube_instances: InstanceChunks::new("cube_instance_buffer"),

            registries: game.clone(),
        })
    }

    fn pipeline_options(
        &self,
        topology: wgpu::PrimitiveTopology,
        target_format: wgpu::TextureFormat,
        samples: u32,
    ) -> PipelineOptions {
        PipelineOptions::builder()
            .samples(samples)
            .primitive_topology(topology)
            .fragment_targets(vec![Some(RenderUtils::color_alpha_blending(target_format))])
            .build()
    }

    fn clear(&mut self) {
        self.circle_list.clear();
        self.cube_list.clear();
        self.lines_mesh.clear();
        self.points_mesh.clear();
        self.icons_mesh.clear();
    }

    fn load_buffers(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.circle_instances.upload(
            device,
            queue,
            &self.shader.bind_group_layouts[1],
            &self.circle_list,
        );
        self.cube_instances.upload(
            device,
            queue,
            &self.shader.bind_group_layouts[1],
            &self.cube_list,
        );
        // The gizmos are drawn again every frame, but in a still scene they
        // come out the same: keep the buffers that already hold them.
        self.lines_gpu.upload(device, &self.lines_mesh);
        self.points_gpu.upload(device, &self.points_mesh);
        self.icons_gpu.upload(device, &self.icons_mesh);
    }

    /// Returns a gizmo command recorder for the current frame, telling the
    /// gizmos what `gizmo_options` says about the view.
    pub fn gizmos<'a>(
        &'a mut self,
        camera: &'a Camera,
        camera_transform: &'a Transform,
        viewport_size: [f32; 2],
        gizmo_options: &GizmoOptions,
    ) -> Gizmos<'a> {
        self.clear();
        Gizmos {
            camera,
            camera_transform,
            viewport_size,
            options: *gizmo_options,
            object_id: 0,
            color: vec4(1.0, 1.0, 1.0, 1.0),
            opacity: 1.0,
            depth_test_enabled: true,
            circle_list: &mut self.circle_list,
            cube_list: &mut self.cube_list,
            lines_mesh: &mut self.lines_mesh,
            points_mesh: &mut self.points_mesh,
            icons_mesh: &mut self.icons_mesh,
        }
    }

    /// Collects gizmos from components and optional physics debug rendering.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_gizmos(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        camera: &Camera,
        camera_transform: &Transform,
        viewport_size: [f32; 2],
        scene: &Scene,
        gizmo_options: &GizmoOptions,
        physics_debug_pipeline: Option<&mut DebugRenderPipeline>,
        mut object_id_for_game_object: impl FnMut(Uuid) -> u32,
    ) {
        {
            let mut gizmos;
            {
                crate::profile_scope!("Component gizmos");
                let registry = self.registries.components();
                gizmos = self.gizmos(camera, camera_transform, viewport_size, gizmo_options);
                // Only the registered types that draw gizmos are asked, and
                // only on the objects holding one of them: an archetype
                // without such a type is skipped whole, so the meshes and
                // colliders that make up most of a scene cost nothing here.
                let hooks: HashMap<ComponentTypeId, &ReflectComponentGizmos> = registry
                    .components_with_gizmos()
                    .filter(|(_, hook)| gizmo_options.categories.contains(hook.category()))
                    .filter_map(|(type_uuid, hook)| {
                        let prototype = registry.component(type_uuid)?;
                        Some((prototype.component_type_id(), hook))
                    })
                    .collect();
                let mut visibility = HierarchyVisibility::default();
                let mut drawers = Vec::new();
                let mut query = <Entity>::query();
                for chunk in query.iter_chunks(scene.world()) {
                    drawers.clear();
                    drawers.extend(
                        chunk
                            .archetype()
                            .layout()
                            .component_types()
                            .iter()
                            .filter_map(|type_id| hooks.get(type_id).copied()),
                    );
                    if drawers.is_empty() {
                        continue;
                    }
                    for entity in chunk {
                        let Some(game_object) = scene.game_object_from_entity(*entity) else {
                            continue;
                        };
                        gizmos.set_object_id(object_id_for_game_object(scene.uuid(game_object)));
                        let opacity = if visibility.is_visible(scene, game_object) {
                            1.0
                        } else {
                            HIDDEN_GIZMO_OPACITY
                        };
                        gizmos.set_opacity(opacity);
                        let ctx = ComponentReadContext {
                            registries: scene.registries(),
                            scene,
                            game_object,
                        };
                        for hook in &drawers {
                            hook.draw_gizmos(ctx, &mut gizmos);
                        }
                    }
                }
            }
            let shows_colliders = gizmo_options.categories.contains(GizmoCategory::Colliders);
            if let Some(physics_debug_pipeline) = physics_debug_pipeline.filter(|_| shows_colliders)
            {
                crate::profile_scope!("Physics debug");
                gizmos.set_object_id(0);
                gizmos.set_opacity(1.0);
                let mut physics_debug_render: PhysicsDebugRenderer = gizmos.into();
                physics_debug_pipeline.render(
                    &mut physics_debug_render,
                    &scene.physics().bodies,
                    &scene.physics().colliders,
                    &scene.physics().impulse_joints,
                    &scene.physics().multibody_joints,
                    &scene.physics().narrow_phase,
                );
            }
        }
        crate::profile_scope!("Gizmo buffers");
        self.load_buffers(device, queue);
    }

    /// Renders all collected gizmos into the current render pass.
    pub fn render_gizmos(
        &mut self,
        target_format: wgpu::TextureFormat,
        render_pass: &mut wgpu::RenderPass<'_>,
    ) {
        let circle_options = self.pipeline_options(
            wgpu::PrimitiveTopology::LineStrip,
            target_format,
            self.samples,
        );
        let cube_options = self.pipeline_options(
            wgpu::PrimitiveTopology::LineList,
            target_format,
            self.samples,
        );
        let line_options = self.pipeline_options(
            wgpu::PrimitiveTopology::LineList,
            target_format,
            self.samples,
        );
        let point_options = self.pipeline_options(
            wgpu::PrimitiveTopology::PointList,
            target_format,
            self.samples,
        );
        let mut icon_depth = RenderUtils::depth_default(wgpu::TextureFormat::Depth32Float);
        icon_depth.depth_write_enabled = false;
        let icon_options = PipelineOptions::builder()
            .samples(self.samples)
            .cull_mode(None)
            .depth_stencil(Some(icon_depth))
            .fragment_targets(vec![Some(RenderUtils::color_alpha_blending(target_format))])
            .build();
        let pipeline = (!self.circle_list.is_empty())
            .then(|| self.shader.pipeline(&circle_options))
            .flatten();
        if let Some(pipeline) = pipeline {
            render_pass.set_pipeline(&pipeline);
            render_pass.set_bind_group(0, &self.gizmo_bind_group, &[]);

            self.wire_circle_mesh.bind(render_pass);
            for (batch, (_, bind_group)) in self
                .circle_list
                .chunks(MAX_GIZMO_INSTANCES)
                .zip(&self.circle_instances.chunks)
            {
                render_pass.set_bind_group(1, bind_group, &[]);
                render_pass.draw(
                    0..self.wire_circle_mesh.vertex_count(),
                    0..(batch.len() as u32),
                );
            }
        }

        let pipeline = (!self.cube_list.is_empty())
            .then(|| self.shader.pipeline(&cube_options))
            .flatten();
        if let Some(pipeline) = pipeline {
            render_pass.set_pipeline(&pipeline);
            render_pass.set_bind_group(0, &self.gizmo_bind_group, &[]);

            self.wire_cube_mesh.bind(render_pass);
            for (batch, (_, bind_group)) in self
                .cube_list
                .chunks(MAX_GIZMO_INSTANCES)
                .zip(&self.cube_instances.chunks)
            {
                render_pass.set_bind_group(1, bind_group, &[]);
                render_pass.draw_indexed(
                    0..self.wire_cube_mesh.index_count(),
                    0,
                    0..(batch.len() as u32),
                );
            }
        }

        let pipeline = (!self.lines_mesh.vertices.is_empty())
            .then(|| self.shader.pipeline(&line_options))
            .flatten();
        if let Some(pipeline) = pipeline {
            render_pass.set_pipeline(&pipeline);
            render_pass.set_bind_group(0, &self.gizmo_bind_group, &[]);

            self.lines_gpu.bind(render_pass);
            render_pass.set_bind_group(1, &self.lines_bind_group, &[]);
            render_pass.draw(0..(self.lines_mesh.vertices.len() as u32), 0..1);
        }

        let pipeline = (!self.points_mesh.vertices.is_empty())
            .then(|| self.shader.pipeline(&point_options))
            .flatten();
        if let Some(pipeline) = pipeline {
            render_pass.set_pipeline(&pipeline);
            render_pass.set_bind_group(0, &self.gizmo_bind_group, &[]);

            self.points_gpu.bind(render_pass);
            render_pass.set_bind_group(1, &self.points_bind_group, &[]);
            render_pass.draw(0..(self.points_mesh.vertices.len() as u32), 0..1);
        }

        let pipeline = (!self.icons_mesh.indices.is_empty())
            .then(|| self.icon_shader.pipeline(&icon_options))
            .flatten();
        if let Some(pipeline) = pipeline {
            render_pass.set_pipeline(&pipeline);
            render_pass.set_bind_group(0, &self.gizmo_bind_group, &[]);
            render_pass.set_bind_group(1, &self.icon_texture.bind_group, &[]);

            self.icons_gpu.bind(render_pass);
            render_pass.draw_indexed(0..(self.icons_mesh.indices.len() as u32), 0, 0..1);
        }
    }

    /// Renders icon gizmos into the object-id target so editor picks can select
    /// objects represented only by gizmo icons.
    pub fn render_icon_object_ids(
        &mut self,
        target_format: wgpu::TextureFormat,
        render_pass: &mut wgpu::RenderPass<'_>,
    ) {
        if self.icons_mesh.indices.is_empty() {
            return;
        }

        let mut depth = RenderUtils::depth_default(wgpu::TextureFormat::Depth32Float);
        depth.depth_write_enabled = false;
        let options = PipelineOptions::builder()
            .samples(1)
            .cull_mode(None)
            .depth_stencil(Some(depth))
            .fragment_targets(vec![Some(wgpu::ColorTargetState {
                format: target_format,
                blend: None,
                write_mask: wgpu::ColorWrites::RED,
            })])
            .build();
        let Some(pipeline) = self.icon_object_id_shader.pipeline(&options) else {
            return;
        };
        render_pass.set_pipeline(&pipeline);
        render_pass.set_bind_group(0, &self.gizmo_bind_group, &[]);
        render_pass.set_bind_group(1, &self.icon_texture.object_id_bind_group, &[]);
        self.icons_gpu.bind(render_pass);
        render_pass.draw_indexed(0..(self.icons_mesh.indices.len() as u32), 0, 0..1);
    }

    /// Draws the icons of the outlined objects into their silhouettes, for
    /// objects that have only an icon. `outline_targets` names the objects.
    pub(crate) fn render_icon_silhouettes(
        &self,
        target: wgpu::ColorTargetState,
        outline_targets: &wgpu::BindGroup,
        render_pass: &mut wgpu::RenderPass<'_>,
    ) {
        if self.icons_mesh.indices.is_empty() {
            return;
        }
        let options = PipelineOptions::builder()
            .cull_mode(None)
            .depth_stencil(None)
            .fragment_targets(vec![Some(target)])
            .build();
        let Some(pipeline) = self.icon_silhouette_shader.pipeline(&options) else {
            return;
        };
        render_pass.set_pipeline(&pipeline);
        render_pass.set_bind_group(0, &self.gizmo_bind_group, &[]);
        render_pass.set_bind_group(1, &self.icon_texture.object_id_bind_group, &[]);
        render_pass.set_bind_group(2, outline_targets, &[]);
        self.icons_gpu.bind(render_pass);
        render_pass.draw_indexed(0..(self.icons_mesh.indices.len() as u32), 0, 0..1);
    }

    fn create_icon_texture(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        object_id_layout: &wgpu::BindGroupLayout,
    ) -> IconTexture {
        let (pixels, width, height) = Self::icon_atlas_pixels();
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gizmo_icon_atlas"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("gizmo_icon_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&Default::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gizmo_icon_texture_bind_group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let object_id_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gizmo_icon_object_id_texture_bind_group"),
            layout: object_id_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        IconTexture {
            _texture: texture,
            _view: view,
            _sampler: sampler,
            bind_group,
            object_id_bind_group,
        }
    }

    fn icon_atlas_pixels() -> (Vec<u8>, u32, u32) {
        let atlas = image::load_from_memory(PHOSPHOR_ICON_ATLAS_PNG)
            .unwrap_or_else(|err| panic!("failed to decode Phosphor gizmo icon atlas: {err}"))
            .to_rgba8();
        let camera = Self::crop_icon(&atlas, PHOSPHOR_CAMERA_FILL_RECT);
        let light = Self::crop_icon(&atlas, PHOSPHOR_LIGHTBULB_FILL_RECT);
        let width = camera.width() + light.width();
        let height = camera.height().max(light.height());
        let mut pixels = vec![0; (width * height * 4) as usize];
        Self::copy_icon(&mut pixels, width, &camera, 0, 0);
        Self::copy_icon(&mut pixels, width, &light, camera.width(), 0);
        (pixels, width, height)
    }

    fn crop_icon(atlas: &RgbaImage, rect: (u32, u32, u32, u32)) -> RgbaImage {
        let (x, y, width, height) = rect;
        imageops::crop_imm(atlas, x, y, width, height).to_image()
    }

    fn copy_icon(
        pixels: &mut [u8],
        atlas_width: u32,
        icon: &RgbaImage,
        x_offset: u32,
        y_offset: u32,
    ) {
        for y in 0..icon.height() {
            for x in 0..icon.width() {
                let src = icon.get_pixel(x, y).0;
                let dst = (((y + y_offset) * atlas_width + x + x_offset) * 4) as usize;
                pixels[dst..dst + 4].copy_from_slice(&src);
            }
        }
    }

    fn load_shader(game: &Registries, relative_path: &Path) -> Result<Shader, SceneRendererError> {
        let name = || relative_path.display().to_string();
        let asset_paths = game.assets().asset_paths().clone();
        let path = asset_paths
            .iter()
            .map(|asset_path| asset_path.join(relative_path))
            .find(|path| game.assets().source().resolve(path).is_some())
            .ok_or_else(|| SceneRendererError::MissingAsset { name: name() })?;
        Shader::from_file(game, &path)
            .map(|loaded| loaded.asset)
            .map_err(|error| SceneRendererError::AssetLoad {
                name: name(),
                error,
            })
    }
}

/// Gizmos the scene collected in [`GizmoRenderer::draw_gizmos`], drawn over
/// the post-processed scene.
impl OverlayPass for GizmoRenderer {
    fn name(&self) -> &str {
        "gizmos"
    }

    fn enabled(&self, context: &OverlayContext) -> bool {
        context.gizmos
    }

    fn prepare(&mut self, _context: &OverlayContext) {}

    fn record(&mut self, context: &OverlayContext, render_pass: &mut wgpu::RenderPass<'_>) {
        self.render_gizmos(context.format, render_pass);
    }
}

/// A gizmo mesh's GPU copy. The gizmos are recorded on the CPU every frame,
/// but in a still scene they come out the same, so it is uploaded again only
/// when it changed.
#[derive(Default)]
struct UploadedMesh {
    gpu: Option<GpuMesh>,
    /// The interleaved vertices and the indices `gpu` holds.
    uploaded: (Vec<Vertex>, Vec<u32>),
}

impl UploadedMesh {
    fn upload(&mut self, device: &wgpu::Device, mesh: &Mesh) {
        let vertices = mesh.interleaved_vertices();
        let (uploaded_vertices, uploaded_indices) = &self.uploaded;
        let unchanged = self.gpu.is_some()
            && bytemuck::cast_slice::<_, u8>(uploaded_vertices)
                == bytemuck::cast_slice::<_, u8>(&vertices)
            && *uploaded_indices == mesh.indices;
        if unchanged {
            return;
        }
        self.gpu = Some(GpuMesh::from_vertices(device, &vertices, &mesh.indices));
        self.uploaded = (vertices, mesh.indices.clone());
    }

    /// Binds the uploaded mesh, once uploaded.
    fn bind(&self, render_pass: &mut wgpu::RenderPass<'_>) {
        if let Some(gpu) = &self.gpu {
            gpu.bind(render_pass);
        }
    }
}

/// The unit circle in the XY plane as a line strip, its normals pointing
/// outward, which the circle gizmos draw instanced.
fn wire_circle() -> Mesh {
    const RESOLUTION: usize = 72;
    let mut circle = Mesh::new();
    circle.vertices.resize(RESOLUTION + 1, Vec3::zeros());
    circle.normals.resize(RESOLUTION + 1, Vec3::zeros());
    for i in 0..RESOLUTION {
        let angle = (i as f32) * 360.0 / (RESOLUTION as f32);
        let vertex = vec3(angle.to_radians().cos(), angle.to_radians().sin(), 0.0);
        circle.vertices[i] = vertex;
        circle.normals[i] = vertex;
    }
    circle.vertices[RESOLUTION] = circle.vertices[0];
    circle.normals[RESOLUTION] = circle.normals[0];
    circle
}

/// The edges of the unit cube centred on the origin as a line list, which
/// the cube gizmos draw instanced.
fn wire_cube() -> Mesh {
    Mesh {
        indices: vec![
            0, 1, 1, 2, 2, 3, 3, 0, 4, 5, 5, 6, 6, 7, 7, 4, 0, 4, 1, 5, 2, 6, 3, 7,
        ],
        vertices: vec![
            vec3(-0.5, -0.5, -0.5),
            vec3(-0.5, 0.5, -0.5),
            vec3(0.5, 0.5, -0.5),
            vec3(0.5, -0.5, -0.5),
            vec3(-0.5, -0.5, 0.5),
            vec3(-0.5, 0.5, 0.5),
            vec3(0.5, 0.5, 0.5),
            vec3(0.5, -0.5, 0.5),
        ],
        normals: vec![Vec3::zeros(); 8],
        ..Mesh::new()
    }
}

#[cfg(test)]
mod tests;
