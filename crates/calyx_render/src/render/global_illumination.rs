//! The scene's bounced light: fills the probes of its global illumination
//! volume with pictures of the scene's fixed objects, a few probes a frame.
//!
//! `docs/design/rendering/global-illumination.md` describes the design.

use crate::assets::{AssetHandle, AssetId};
use crate::component::ComponentGlobalIlluminationVolume;
use crate::math::Transform;
use crate::profiler::GpuScope;
use crate::registries::Registries;
use crate::render::asset_render_state::LockedAssetRenderState;
use crate::render::draw_collection::static_batch::outside_view;
use crate::render::gbuffer::GEOMETRY_SHADERS;
use crate::render::scene_renderer::{build_draw_list, CameraUniform};
use crate::render::{
    Camera, DrawBatch, DrawCollection, GBufferTargets, Light, LightManager, MaterialBindGroups,
    MaterialCache, PipelineOptions, ProbeGrid, ProbeLayout, ProbePictureOptions, ProbePictures,
    ProbeRenderer, RenderContext, RenderUtils, SceneRendererError, Shader, ShadowCamera,
    ShadowRenderer, ViewInstances, FIRST_MATERIAL_GROUP,
};
use crate::scene::SceneId;
use egui_wgpu::wgpu;
use nalgebra_glm::{vec3, Vec3};
use std::num::NonZeroU64;
use subject::Subject;

mod subject;

/// How many probes a collection measures each time it collects.
const PROBES_PER_FRAME: u32 = 16;

/// How far outside the volume's box the sun's shadows reach in the pictures, in
/// world units. The probes see surfaces further away as sunlit.
const SHADOW_MARGIN: f32 = 50.0;

/// The scene's global illumination volume, as the draw collection reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LightVolume {
    pub layout: ProbeLayout,
    pub strength: f32,
}

impl LightVolume {
    /// The volume `component` describes on an object at `position`.
    pub fn new(component: &ComponentGlobalIlluminationVolume, position: Vec3) -> Self {
        let center = position + component.center;
        let half = component.size * 0.5;
        Self {
            layout: ProbeLayout::filling(
                [center - half, center + half],
                component.probe_spacing.max(0.25),
            ),
            strength: component.strength.max(0.0),
        }
    }
}

/// When the light of a volume is measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LightUpdates {
    /// All of it before the scene is first drawn, and not again until the scene
    /// or the volume's box or spacing changes. For a game that runs.
    BeforeTheFirstFrame,
    /// A few probes in each frame, and again after every edit. For a scene that
    /// is being edited.
    AfterEachEdit,
}

/// The light of a scene's global illumination volume, measured once for every
/// view that draws the scene.
#[derive(Default)]
pub(crate) struct GlobalIllumination {
    scene: Option<SceneId>,
    /// The light the views show, and what it was measured from.
    shown: Option<(Subject, ProbeGrid)>,
    /// The light that replaces it once every probe is measured.
    next: Option<(Subject, ProbeGrid)>,
    /// What the last update found, to tell when a drag has stopped.
    last: Option<Subject>,
    /// What the measuring draws with, dropped once it is done.
    pictures: Option<ScenePictures>,
}

impl GlobalIllumination {
    /// The measured light, once it is complete.
    pub fn light(&self) -> Option<&ProbeGrid> {
        self.shown.as_ref().map(|(_, grid)| grid)
    }

    /// Whether [`Self::light`] is not yet the light of the scene as the last
    /// update found it.
    pub fn is_outdated(&self) -> bool {
        self.last.as_ref() != self.shown.as_ref().map(|(subject, _)| subject)
    }

    /// Brings the light up to date with `volume`, the volume of the scene
    /// `draws` was collected from. `fixed_lights` gives the lights that do not
    /// move.
    pub fn update(
        &mut self,
        context: &Registries,
        draws: &DrawCollection,
        volume: Option<LightVolume>,
        updates: LightUpdates,
        fixed_lights: impl FnOnce() -> Vec<Light>,
    ) {
        let Some(volume) = volume else {
            *self = Self::default();
            return;
        };
        let is_same_scene = self.scene == draws.scene();
        self.scene = draws.scene();
        let is_measured = self
            .shown
            .as_ref()
            .is_some_and(|(subject, _)| subject.layout() == volume.layout);
        let keeps_its_light =
            updates == LightUpdates::BeforeTheFirstFrame && is_same_scene && is_measured;
        if !keeps_its_light {
            let subject = Subject::new(context, draws, volume.layout, fixed_lights());
            if !is_same_scene {
                self.enter_scene(&subject);
            }
            self.follow(context, subject, updates);
            self.measure(context, draws, updates);
        }
        let queue = context.render_context().queue();
        for (_, grid) in self.shown.iter().chain(&self.next) {
            grid.set_strength(queue, volume.strength);
        }
    }

    /// Keeps the light in a scene other than the last one only when it looks
    /// like that one, as the copy that Play runs does.
    fn enter_scene(&mut self, subject: &Subject) {
        self.next = None;
        self.shown = self
            .shown
            .take()
            .filter(|(shown, _)| shown.looks_like(subject))
            .map(|(_, grid)| (subject.clone(), grid));
    }

    /// Starts to measure the light of `subject` when neither the light shown
    /// nor the next one is of it.
    fn follow(&mut self, context: &Registries, subject: Subject, updates: LightUpdates) {
        let is_of = |light: &Option<(Subject, ProbeGrid)>| {
            light.as_ref().is_some_and(|(other, _)| *other == subject)
        };
        if is_of(&self.shown) {
            self.next = None;
            self.pictures = None;
        } else if !is_of(&self.next) {
            self.next = None;
            // Something dragged changes in every frame, so a new measurement
            // waits until it stands still, unless there is no light at all.
            let is_still = updates == LightUpdates::BeforeTheFirstFrame
                || self.shown.is_none()
                || self.last.as_ref() == Some(&subject);
            if is_still {
                self.start(context, subject.clone());
            }
        }
        self.last = Some(subject);
    }

    fn start(&mut self, context: &Registries, subject: Subject) {
        let render_context = context.render_context();
        match &mut self.pictures {
            Some(pictures) => pictures.shadows_drawn = false,
            None => match ScenePictures::new(context) {
                Ok(pictures) => self.pictures = Some(pictures),
                Err(error) => {
                    log::error!("No global illumination: {error}");
                    self.shown = Some((subject, ProbeGrid::off(render_context)));
                    return;
                }
            },
        }
        let grid = ProbeGrid::new(render_context, subject.layout(), 0.0);
        self.next = Some((subject, grid));
    }

    /// Measures the next probes, or all of them before the first frame, and
    /// shows the light once it is complete.
    fn measure(&mut self, context: &Registries, draws: &DrawCollection, updates: LightUpdates) {
        let (Some((subject, grid)), Some(pictures)) = (&mut self.next, &mut self.pictures) else {
            return;
        };
        loop {
            pictures.measure(context, draws, grid, subject.lights());
            if grid.is_complete() {
                self.shown = self.next.take();
                self.pictures = None;
                return;
            }
            if updates == LightUpdates::AfterEachEdit {
                return;
            }
        }
    }
}

/// One kind of surface the pictures show: the draws whose material shader is
/// `material_shader`, drawn with `shader` through the camera of each picture.
struct PictureShader {
    shader: AssetHandle<Shader>,
    material_shader: AssetId,
    cameras: Vec<wgpu::BindGroup>,
}

/// Draws the scene's fixed objects into the probes' pictures: the G-buffer's
/// geometry shaders draw the surfaces, then one full-screen pass lights them.
struct ScenePictures {
    probes: ProbeRenderer,
    geometry: Vec<PictureShader>,
    /// `engine/shaders/global_illumination/light_pictures.wgsl`.
    light_shader: AssetHandle<Shader>,
    /// A camera uniform for each picture of a batch, [`CAMERA_STRIDE`] apart.
    cameras: wgpu::Buffer,
    /// The camera the shadow maps are fitted to.
    volume_camera: wgpu::Buffer,
    surfaces: Option<GBufferTargets>,
    materials: MaterialCache,
    instances: ViewInstances,
    lights: LightManager,
    shadows: ShadowRenderer,
    /// Whether [`Self::shadows`] holds the fixed objects' shadows.
    shadows_drawn: bool,
}

/// The distance between two camera uniforms in one buffer, a multiple of the
/// 256 bytes a uniform binding's offset is aligned to.
const CAMERA_STRIDE: u64 = 512;

impl ScenePictures {
    fn new(context: &Registries) -> Result<Self, SceneRendererError> {
        let device = context.render_context().device();
        let options = ProbePictureOptions {
            batch: PROBES_PER_FRAME,
            ..Default::default()
        };
        let uniform = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let pictures = u64::from(options.batch) * 6;
        let camera_size = size_of::<CameraUniform>() as u64;
        let cameras = uniform("probe_picture_cameras", pictures * CAMERA_STRIDE);
        let geometry = GEOMETRY_SHADERS
            .iter()
            .map(|(shader, material_shader)| {
                let shader = SceneRendererError::load::<Shader>(context, shader)?;
                let layout = shader.read().bind_group_layouts[0].clone();
                Ok(PictureShader {
                    shader,
                    material_shader: SceneRendererError::load::<Shader>(context, material_shader)?
                        .id(),
                    cameras: (0..pictures)
                        .map(|picture| {
                            device.create_bind_group(&wgpu::BindGroupDescriptor {
                                label: Some("probe_picture_camera"),
                                layout: &layout,
                                entries: &[wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                        buffer: &cameras,
                                        offset: picture * CAMERA_STRIDE,
                                        size: NonZeroU64::new(camera_size),
                                    }),
                                }],
                            })
                        })
                        .collect(),
                })
            })
            .collect::<Result<_, SceneRendererError>>()?;
        Ok(Self {
            probes: ProbeRenderer::new(context, options)?,
            geometry,
            light_shader: SceneRendererError::load::<Shader>(
                context,
                "engine/shaders/global_illumination/light_pictures",
            )?,
            cameras,
            volume_camera: uniform("probe_volume_camera", camera_size),
            surfaces: None,
            materials: Default::default(),
            instances: ViewInstances::new(device),
            lights: Default::default(),
            shadows: ShadowRenderer::new(context)?,
            shadows_drawn: false,
        })
    }

    /// Measures the next probes of `grid` from `draws`.
    fn measure(
        &mut self,
        context: &Registries,
        draws: &DrawCollection,
        grid: &mut ProbeGrid,
        fixed_lights: &[Light],
    ) {
        crate::profile_scope!("Global illumination");
        let render_context = context.render_context();
        let (device, queue) = (render_context.device(), render_context.queue());
        let assets = draws.assets.lock(&draws.meshes);
        let material_bind_groups = self.materials.prepare(
            device,
            queue,
            context,
            draws.white_texture().clone(),
            &assets,
        );
        self.instances.begin_frame();
        let fixed: Vec<_> = draws
            .draw_list
            .iter()
            .filter(|draw| draw.fixed)
            .map(|draw| (draw, 0))
            .collect();
        let draw_list = build_draw_list(&mut self.instances, &fixed);
        let mesh_ids: Vec<_> = self.instances.mesh_ids().collect();
        for mesh_id in mesh_ids {
            self.instances.upload(device, queue, mesh_id, 0, &[]);
        }

        let mut frame_encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("global_illumination"),
        });
        let mut encoder = GpuScope::new(&mut frame_encoder, "Global illumination");
        if !self.shadows_drawn {
            self.shadows_drawn = true;
            let (camera, transform) = volume_camera(grid.layout());
            self.lights.build_data(
                render_context,
                &fixed_lights
                    .iter()
                    .copied()
                    .map(Light::with_unlimited_shadow)
                    .collect::<Vec<_>>(),
                draws.ambient_light,
                Some(&ShadowCamera::new(&camera, &transform)),
            );
            queue.write_buffer(
                &self.volume_camera,
                0,
                bytemuck::bytes_of(&CameraUniform::new(
                    &transform.inverse_matrix(),
                    &camera.projection,
                    camera.near_plane,
                    camera.far_plane,
                    [1.0; 2],
                )),
            );
            self.shadows.render(
                device,
                queue,
                &mut encoder,
                self.lights.shadow_plan(),
                &assets,
                &self.instances,
                &material_bind_groups,
                &draw_list,
                &draws.batch_bounds,
                &mut None,
            );
        }

        let uniform = grid.uniform().clone();
        let mut surfaces = self.surfaces.take();
        self.probes.measure(
            render_context,
            &mut encoder,
            grid,
            PROBES_PER_FRAME,
            |encoder, pictures| {
                let [width, height] = pictures.target_size;
                let surfaces = surfaces.get_or_insert_with(|| {
                    GBufferTargets::new(render_context, (width, height), false)
                });
                self.write_cameras(queue, pictures);
                self.draw_surfaces(
                    encoder,
                    pictures,
                    surfaces,
                    draws,
                    &assets,
                    &material_bind_groups,
                    &draw_list,
                );
                self.light_surfaces(render_context, encoder, pictures, surfaces, &uniform);
            },
        );
        self.surfaces = surfaces;
        drop(encoder);
        queue.submit(Some(frame_encoder.finish()));
    }

    fn write_cameras(&self, queue: &wgpu::Queue, pictures: &ProbePictures) {
        for (index, picture) in pictures.pictures.iter().enumerate() {
            let camera = CameraUniform::new(
                &picture.view,
                &picture.projection,
                0.0,
                0.0,
                [pictures.size as f32; 2],
            );
            queue.write_buffer(
                &self.cameras,
                index as u64 * CAMERA_STRIDE,
                bytemuck::bytes_of(&camera),
            );
        }
    }

    /// Draws `draw_list` into `surfaces`, once for each picture. Both sides of
    /// a surface draw, so a probe inside an object sees that it is.
    #[allow(clippy::too_many_arguments)]
    fn draw_surfaces(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pictures: &ProbePictures,
        surfaces: &GBufferTargets,
        draws: &DrawCollection,
        assets: &LockedAssetRenderState,
        material_bind_groups: &MaterialBindGroups,
        draw_list: &[DrawBatch],
    ) {
        let targets = surfaces.color_targets();
        let options = PipelineOptions::builder()
            .cull_mode(None)
            .fragment_targets(
                targets
                    .map(|target| Some(RenderUtils::color_default(target.descriptor.format)))
                    .to_vec(),
            )
            .depth_stencil(Some(RenderUtils::depth_default(
                ProbePictures::DEPTH_FORMAT,
            )))
            .build();
        let color_attachments = targets.map(|target| {
            Some(wgpu::RenderPassColorAttachment {
                view: &target.view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Probe Pictures"),
            color_attachments: &color_attachments,
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: pictures.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        for geometry in &self.geometry {
            let shader = geometry.shader.read();
            // A hot reload can leave the two shaders' material groups apart
            // until the other follows.
            let binds_materials = assets
                .shader(geometry.material_shader)
                .is_some_and(|material| {
                    shader.shares_material_group(2, material, FIRST_MATERIAL_GROUP)
                });
            let Some(pipeline) = shader.pipeline(&options).filter(|_| binds_materials) else {
                continue;
            };
            pass.set_pipeline(&pipeline);
            for (picture, camera) in pictures.pictures.iter().zip(&geometry.cameras) {
                let [x, y] = picture.corner;
                let size = pictures.size;
                pass.set_viewport(x as f32, y as f32, size as f32, size as f32, 0.0, 1.0);
                pass.set_scissor_rect(x, y, size, size);
                pass.set_bind_group(0, camera, &[]);
                let clip_from_world = picture.projection * picture.view;
                for batch in draw_list
                    .iter()
                    .filter(|batch| batch.shader_id == geometry.material_shader)
                {
                    let culled = draws
                        .batch_bounds
                        .get(&batch.mesh_id)
                        .is_some_and(|bounds| outside_view(&clip_from_world, bounds));
                    if culled {
                        continue;
                    }
                    let (Some(mesh), Some(material), Some(instances)) = (
                        assets.mesh(batch.mesh_id),
                        material_bind_groups
                            .get(&batch.mat_id)
                            .and_then(|groups| groups.get(&FIRST_MATERIAL_GROUP)),
                        self.instances.bind_group(batch.mesh_id),
                    ) else {
                        continue;
                    };
                    pass.set_bind_group(1, instances, &[]);
                    pass.set_bind_group(2, material, &[]);
                    mesh.bind(&mut pass);
                    mesh.draw_instanced(&mut pass, batch.level, batch.instances.clone(), &mut None);
                }
            }
        }
    }

    /// Writes the light that leaves `surfaces` into the pictures.
    fn light_surfaces(
        &self,
        render_context: &RenderContext,
        encoder: &mut wgpu::CommandEncoder,
        pictures: &ProbePictures,
        surfaces: &GBufferTargets,
        grid: &wgpu::Buffer,
    ) {
        let shader = self.light_shader.read();
        let options = PipelineOptions::fullscreen_builder()
            .target(RenderUtils::color_default(ProbePictures::COLOR_FORMAT))
            .build();
        let view = |view| wgpu::BindingResource::TextureView(view);
        let camera = shader.create_bind_group(
            0,
            Some("probe_volume_camera"),
            &[("camera", self.volume_camera.as_entire_binding())],
        );
        let surfaces = shader.create_bind_group(
            1,
            Some("probe_picture_surfaces"),
            &[
                ("albedo_texture", view(&surfaces.albedo.view)),
                ("normals_texture", view(&surfaces.normals.view)),
                ("emissive_texture", view(&surfaces.emissive.view)),
                ("depth_texture", view(pictures.depth)),
                ("grid", grid.as_entire_binding()),
                ("batch", pictures.batch.as_entire_binding()),
            ],
        );
        let lights = self.lights.storage_bind_group(
            render_context.device(),
            &shader,
            &self.shadows.bindings(),
            None,
        );
        let (Some(pipeline), Some(camera), Some(surfaces)) =
            (shader.pipeline(&options), camera, surfaces)
        else {
            return;
        };
        let mut pass =
            RenderUtils::fullscreen_pass(encoder, pictures.color, "Light Probe Pictures");
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &camera, &[]);
        pass.set_bind_group(1, &surfaces, &[]);
        pass.set_bind_group(2, &lights, &[]);
        RenderUtils::draw_fullscreen(&mut pass);
    }
}

/// A camera that sees all of `layout`'s box and [`SHADOW_MARGIN`] around it, for
/// the shadow maps to be fitted to: it looks along +Z from outside the sphere
/// around them.
fn volume_camera(layout: &ProbeLayout) -> (Camera, Transform) {
    let [min, max] = layout.bounds;
    let radius = (max - min).norm() * 0.5 + SHADOW_MARGIN;
    // At twice the radius the sphere fills a cone of 60 degrees.
    let position = (min + max) * 0.5 - vec3(0.0, 0.0, 2.0 * radius);
    (
        Camera::new(1.0, 60f32.to_radians(), radius, 3.0 * radius),
        Transform::from_xyz(position.x, position.y, position.z),
    )
}
