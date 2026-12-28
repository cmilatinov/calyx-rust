//! The scene renderer's frame graph: the passes one view records each frame,
//! from the shadow maps to the overlays, in [`SceneRenderer::render_scene_base`]
//! and [`SceneRenderer::finalize_scene`].

use super::RenderContext;
use crate::assets::mesh::Instance;
use crate::assets::{AssetId, AssetRegistry};
use crate::component::{
    AntiAliasingMethod, ComponentAmbientOcclusion, ComponentAntiAliasing, ComponentOutline,
    PostProcessSettings,
};
use crate::math::Transform;
use crate::profiler::{is_capturing, GpuScope, RenderCounts};
use crate::registries::Registries;
use crate::render::asset_render_state::{AssetRenderState, LockedAssetRenderState};
use crate::render::draw_collection::static_batch::outside_view;
use crate::render::draw_collection::{DrawCollection, DrawListElement};
use crate::render::lod::LodView;
use crate::render::mesh_cache::MeshCache;
use crate::render::overlay::{
    OverlayCompositor, OverlayContext, OverlayPass, SelectionOutlineRenderer, SilhouetteDraws,
};
use crate::render::postprocess::{
    drawn_outline_styles, BloomPass, CameraPlanes, ChainPlan, ChainTargets, ColorGradingPass,
    DepthOfFieldPass, FogPass, FxaaPass, InkOutlinePass, Jitter, PostProcessChain,
    PostProcessPassRegistration, SceneInput, TaaPass, TonemapPass,
};
use crate::render::RenderTarget;
use crate::render::{
    Camera, DeferredLightingRenderer, DrawBatch, GBufferRenderer, GBufferTargets, GBufferView,
    GizmoRenderer, GridRenderer, LightManager, MaterialCache, MeshRenderDefaults,
    MeshRenderTargets, MeshRenderer, MotionVectorInputs, MotionVectorRenderer, ParticleRenderer,
    ParticleSimulation, PipelineOptions, RenderUtils, SceneRendererError, ShadowCamera,
    ShadowFrameStats, ShadowRenderer, SkyboxRenderer, SsaoInputs, SsaoPass, TextureReadback,
    ViewInstances,
};
use crate::scene::Scene;
use egui_wgpu::wgpu;
use egui_wgpu::wgpu::util::DeviceExt;
use environment::select_sky;
pub use environment::SceneEnvironment;
use nalgebra_glm as glm;
use nalgebra_glm::Mat4;
use picking::ObjectPicker;
use rapier3d::pipeline::DebugRenderPipeline;
use std::default::Default;
use targets::SceneTargets;

use std::sync::Arc;
use uuid::Uuid;
pub use view::SceneView;

mod environment;
mod picking;
mod targets;
mod view;

#[repr(C)]
#[derive(Debug, Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct CameraUniform {
    pub projection: [[f32; 4]; 4],
    pub view: [[f32; 4]; 4],
    pub inverse_projection: [[f32; 4]; 4],
    pub inverse_view: [[f32; 4]; 4],
    pub near_plane: f32,
    pub far_plane: f32,
    pub viewport_size: [f32; 2],
}

impl CameraUniform {
    /// The uniform of a view through `projection` from `view` (world to view
    /// space), with its inverses, its clip planes and the size in pixels of
    /// the target it renders into.
    pub fn new(
        view: &Mat4,
        projection: &Mat4,
        near_plane: f32,
        far_plane: f32,
        viewport_size: [f32; 2],
    ) -> Self {
        Self {
            projection: (*projection).into(),
            view: (*view).into(),
            inverse_projection: glm::inverse(projection).into(),
            inverse_view: glm::inverse(view).into(),
            near_plane,
            far_plane,
            viewport_size,
        }
    }
}

impl Default for CameraUniform {
    fn default() -> Self {
        Self {
            projection: Mat4::identity().into(),
            view: Mat4::identity().into(),
            inverse_view: Mat4::identity().into(),
            inverse_projection: Mat4::identity().into(),
            near_plane: 0.0,
            far_plane: 0.0,
            viewport_size: [1.0, 1.0],
        }
    }
}

/// The settings a [`SceneRenderer`] is created with and keeps. What changes
/// from frame to frame is in the [`SceneView`] each render takes.
pub struct SceneRendererOptions {
    /// Whether to draw the editor grid.
    pub grid: bool,
    /// Mesh face-culling mode used for scene geometry.
    pub mesh_cull_mode: Option<wgpu::Face>,
    /// MSAA sample count used for offscreen scene rendering.
    ///
    /// Values above one must be supported by the adapter for `Rgba16Float`
    /// color and `Depth32Float` depth; WebGPU guarantees four.
    pub samples: u32,
    /// Whether lights that cast shadows get them. Off, no shadow pass runs
    /// and no shadow map is allocated, as thumbnails need.
    pub shadows: bool,
    /// The name this view's CPU scopes and GPU passes go under in the
    /// profiler.
    pub profile_name: &'static str,
    /// Whether the view draws the object id pass, which picking and the
    /// selection outline read. A view nobody picks in, as the player's, turns
    /// it off and saves the pass.
    pub object_ids: bool,
}

impl Default for SceneRendererOptions {
    fn default() -> Self {
        Self {
            grid: false,
            mesh_cull_mode: Some(wgpu::Face::Back),
            samples: 0,
            shadows: false,
            profile_name: "Scene renderer",
            object_ids: true,
        }
    }
}

/// High-level scene renderer that prepares assets and renders the scene into an
/// offscreen texture.
pub struct SceneRenderer {
    asset_context: Registries,
    options: SceneRendererOptions,
    targets: SceneTargets,
    mesh_renderer: MeshRenderer,
    grid_renderer: GridRenderer,
    skybox_renderer: SkyboxRenderer,
    /// The view's camera, which the object ids, the grid and the gizmos draw
    /// through.
    camera_uniform_buffer: wgpu::Buffer,
    /// The camera the scene draws through: the view's, with its projection
    /// jittered while TAA runs.
    scene_camera_buffer: wgpu::Buffer,
    /// The frames TAA has jittered, which picks the next one's jitter.
    jittered_frames: u32,
    light_manager: LightManager,
    shadow_renderer: ShadowRenderer,
    gbuffer_renderer: GBufferRenderer,
    /// Ambient occlusion from the G-buffer, read by the lighting pass.
    ssao: SsaoPass,
    deferred_lighting: DeferredLightingRenderer,
    /// The view's motion vectors, written only while a chain pass reads them.
    motion_vectors: MotionVectorRenderer,
    gizmo_renderer: GizmoRenderer,
    selection_outline: SelectionOutlineRenderer,
    particle_renderer: ParticleRenderer,
    /// What the view draws besides the draws: its sky's skyboxes.
    sky_assets: AssetRenderState,
    /// The uniform buffers and bind groups of the materials the view draws.
    materials: MaterialCache,
    /// The view's instance lists, by mesh, with their buffers.
    instances: ViewInstances,
    /// The draws [`Self::render_scene_base`] collects for this view alone,
    /// made on its first use: a view handed a shared [`DrawCollection`]
    /// never needs one.
    own_draws: Option<DrawCollection>,
    picker: ObjectPicker,
    selected_game_object: Option<Uuid>,
    hovered_game_object: Option<Uuid>,
    sky_light_intensity: f32,
    /// Whether the last rendered view shows gizmos, for
    /// [`Self::finalize_scene`].
    gizmos_shown: bool,
    /// The G-buffer target the last rendered view shows, for
    /// [`Self::finalize_scene`].
    gbuffer_view: Option<GBufferView>,
    post_process: PostProcessChain,
    post_process_settings: PostProcessSettings,
    last_post_process_plan: ChainPlan,
    /// Whether the chain holds the passes project code registered.
    /// [`Self::clear_post_process_settings`] drops them, and the next render
    /// adds them again.
    project_passes: bool,
    overlay: OverlayCompositor,
    /// What the current view has drawn, or `None` while the profiler does not
    /// record.
    counts: Option<RenderCounts>,
}

impl SceneRenderer {
    /// Creates a scene renderer for `context` with `options`.
    ///
    /// The renderer draws on `context`'s render context, headless or not. It
    /// fails when a shader, mesh or texture it draws with does not load.
    pub fn new(
        context: &Registries,
        mut options: SceneRendererOptions,
        initial_size: (u32, u32),
    ) -> Result<Self, SceneRendererError> {
        let device = context.render_context().device();
        let (width, height) = if initial_size.0 == 0 || initial_size.1 == 0 {
            log::warn!("SceneRenderer created before a valid render size was available; using 1x1 initial textures");
            (1, 1)
        } else {
            initial_size
        };
        options.samples = options.samples.max(1);
        log::info!(
            "Creating scene renderer: size={}x{}, samples={}, grid={}",
            width,
            height,
            options.samples,
            options.grid
        );

        // Textures
        let targets = SceneTargets::new(
            context.render_context().clone(),
            width,
            height,
            options.samples,
        );
        let picker = ObjectPicker::new(device);

        let mesh_renderer = MeshRenderer::new(context)?;
        let shadow_renderer = ShadowRenderer::new(context)?;
        let gbuffer_renderer = GBufferRenderer::new(context)?;
        let ssao = SsaoPass::new(context)?;
        let deferred_lighting = DeferredLightingRenderer::new(context)?;
        let motion_vectors = MotionVectorRenderer::new(context)?;
        let skybox_renderer = SkyboxRenderer::new(context)?;

        let [camera_uniform_buffer, scene_camera_buffer] =
            ["camera_uniform_buffer", "scene_camera_buffer"].map(|label| {
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: bytemuck::cast_slice(&[CameraUniform::default()]),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                })
            });

        let grid_renderer = GridRenderer::new(context, &camera_uniform_buffer)?;

        let gizmo_renderer = GizmoRenderer::new(context, &camera_uniform_buffer, options.samples)?;
        let selection_outline = SelectionOutlineRenderer::new(context)?;
        let particle_renderer = ParticleRenderer::new(context)?;
        let mut post_process = PostProcessChain::new(context)?;
        // Fog runs first in the Hdr stage, before depth of field and bloom,
        // which blur and spread the fogged light as a lens would see it. SSAO
        // is not a chain pass: the lighting pass applies it to the ambient
        // light, so occlusion never darkens the fog.
        post_process.push(Box::new(FogPass::new(context)?));
        post_process.push(Box::new(DepthOfFieldPass::new(context)?));
        post_process.push(Box::new(TonemapPass::new(context)?));
        post_process.push(Box::new(BloomPass::new(context)?));
        post_process.push(Box::new(ColorGradingPass::new(context)?));
        // Ink outlines draw on the graded image, so the ink shows as its
        // colour, and before FXAA or TAA, which smooths their stair steps. A
        // project's Ldr passes follow them, so theirs are smoothed too.
        post_process.push(Box::new(InkOutlinePass::new(context)?));
        post_process.push(Box::new(FxaaPass::new(context)?));
        post_process.push(Box::new(TaaPass::new(context)?));
        let overlay = OverlayCompositor::new(context)?;

        let mut renderer = Self {
            asset_context: context.clone(),
            options,
            targets,
            mesh_renderer,
            grid_renderer,
            skybox_renderer,
            camera_uniform_buffer,
            scene_camera_buffer,
            jittered_frames: 0,
            light_manager: Default::default(),
            shadow_renderer,
            gbuffer_renderer,
            ssao,
            deferred_lighting,
            motion_vectors,
            gizmo_renderer,
            selection_outline,
            particle_renderer,
            sky_assets: Default::default(),
            materials: Default::default(),
            instances: ViewInstances::new(context.render_context().device()),
            own_draws: None,
            picker,
            selected_game_object: None,
            hovered_game_object: None,
            sky_light_intensity: 0.0,
            gizmos_shown: false,
            gbuffer_view: None,
            post_process,
            post_process_settings: Default::default(),
            last_post_process_plan: Default::default(),
            project_passes: false,
            overlay,
            counts: None,
        };
        renderer.add_project_passes();
        Ok(renderer)
    }

    /// Adds the post-process passes project code registered
    /// ([`PostProcessPassRegistration`]) to the chain, unless they are there.
    /// A pass that fails to build is logged and left out.
    fn add_project_passes(&mut self) {
        if self.project_passes {
            return;
        }
        self.project_passes = true;
        let factories = self.asset_context.types().post_process_passes();
        for factory in factories {
            match factory(&self.asset_context) {
                Ok(pass) => self.post_process.push_project(pass),
                Err(error) => log::error!("A project post-process pass failed to build: {error}"),
            }
        }
    }

    /// Returns the particle renderer of this view.
    #[cfg(test)]
    pub(crate) fn particle_renderer(&self) -> &ParticleRenderer {
        &self.particle_renderer
    }

    /// What the last [`Self::render_scene_base`] drew into shadow maps.
    pub fn shadow_stats(&self) -> ShadowFrameStats {
        self.shadow_renderer.stats()
    }

    /// What the last render drew, up to its [`Self::finalize_scene`] once that
    /// ran. It covers every draw but those of the editor overlays: the shadow
    /// maps, the scene and the full-screen passes. `None` when the profiler did
    /// not record during that render, or it drew nothing.
    pub fn render_counts(&self) -> Option<RenderCounts> {
        self.counts
    }

    /// Whether the directional light's cascades and the spot light atlas
    /// are allocated. Each exists only while a light shadows into it.
    pub fn shadow_maps_allocated(&self) -> (bool, bool) {
        self.shadow_renderer.allocated()
    }

    /// The G-buffer the last [`Self::render_scene_base`] drew and shaded the
    /// PBR meshes from, or `None` before the first frame.
    pub fn gbuffer(&self) -> Option<&GBufferTargets> {
        self.gbuffer_renderer.targets()
    }

    /// Instances the last frame's geometry pass drew.
    pub fn gbuffer_drawn_instances(&self) -> u32 {
        self.gbuffer_renderer.drawn_instances()
    }

    /// Returns the options the renderer was created with.
    pub fn options(&self) -> &SceneRendererOptions {
        &self.options
    }

    /// Sets the game object the next render outlines as hovered.
    pub fn set_hovered_game_object(&mut self, hovered_game_object: Option<Uuid>) {
        self.hovered_game_object = hovered_game_object;
    }

    /// Sets the game object the next render outlines as selected.
    pub fn set_selected_game_object(&mut self, selected_game_object: Option<Uuid>) {
        self.selected_game_object = selected_game_object;
    }

    /// Renders the main scene content as `view` shows it into the internal
    /// MSAA scene textures, on the render context the renderer was created
    /// with.
    ///
    /// Particles are drawn from `particles` when it simulates `scene`; any
    /// other scene, or none, draws no particles.
    ///
    /// The renderer collects the scene's draws itself. Views that render the
    /// same scene in a frame share one collection through
    /// [`Self::render_scene_with`] instead.
    pub fn render_scene_base(
        &mut self,
        view: &SceneView,
        scene: &Scene,
        particles: Option<&ParticleSimulation>,
        physics_debug_pipeline: Option<&mut DebugRenderPipeline>,
    ) {
        self.render_scene(None, view, scene, particles, physics_debug_pipeline);
    }

    /// Renders `scene` as [`Self::render_scene_base`] does, drawing the draws
    /// `draws` collected from it, so views rendering the same scene collect
    /// its draws once. Collect `draws` after the last change to the scene
    /// before rendering it. Draws collected from another scene, or not yet
    /// collected, are not used: the renderer collects `scene`'s itself.
    pub fn render_scene_with(
        &mut self,
        draws: &DrawCollection,
        view: &SceneView,
        scene: &Scene,
        particles: Option<&ParticleSimulation>,
        physics_debug_pipeline: Option<&mut DebugRenderPipeline>,
    ) {
        let draws = (draws.scene() == Some(scene.id())).then_some(draws);
        self.render_scene(draws, view, scene, particles, physics_debug_pipeline);
    }

    /// The draws of the renderer's own collection, made when it has none.
    fn take_own_draws(&mut self) -> Result<DrawCollection, SceneRendererError> {
        match self.own_draws.take() {
            Some(draws) => Ok(draws),
            None => DrawCollection::new(&self.asset_context),
        }
    }

    fn render_scene(
        &mut self,
        shared_draws: Option<&DrawCollection>,
        view: &SceneView,
        scene: &Scene,
        particles: Option<&ParticleSimulation>,
        physics_debug_pipeline: Option<&mut DebugRenderPipeline>,
    ) {
        let profile_name = self.options.profile_name;
        crate::profile_scope!("Render scene", profile_name);
        self.counts = None;
        self.gizmos_shown = view.gizmos.is_some();
        self.gbuffer_view = view.gbuffer_view;
        let SceneView {
            camera,
            camera_transform,
            ..
        } = *view;
        self.add_project_passes();
        let own_draws = match shared_draws {
            Some(_) => None,
            None => {
                crate::profile_scope!("Draw collection");
                match self.take_own_draws() {
                    Ok(mut draws) => {
                        draws.collect(scene);
                        Some(draws)
                    }
                    Err(error) => {
                        log::error!("Skipping the scene render: {error}");
                        return;
                    }
                }
            }
        };
        let draws = shared_draws.or(own_draws.as_ref()).expect("draws");
        // The sky's environment maps fall back to black without a skybox.
        let registry = self.asset_context.assets();
        let black_texture_2d = registry.black_texture_2d();
        let Some(black_texture_cube) = registry.black_texture_cube() else {
            log::error!(
                "Skipping the scene render: the built-in `{}` was not created",
                AssetRegistry::BLACK_TEXTURE_CUBE
            );
            return;
        };
        let render_context = self.asset_context.render_context().clone();
        let queue = render_context.queue();
        let device = render_context.device();

        let camera_planes = CameraPlanes {
            near: camera.near_plane,
            far: camera.far_plane,
            tan_half_fov: CameraPlanes::tan_half_fov_of(&camera.projection),
        };
        self.post_process.set_camera(camera_planes);
        self.post_process.set_scene(draws.scene());

        self.counts = is_capturing().then(RenderCounts::default);
        let mut frame_encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("encoder"),
        });
        let mut encoder = GpuScope::new(&mut frame_encoder, profile_name);
        self.picker.finish_pending(&render_context, false);
        let options = PipelineOptions::builder()
            .samples(self.options.samples)
            .cull_mode(self.options.mesh_cull_mode)
            .fragment_targets(vec![Some(wgpu::ColorTargetState {
                format: self.targets.scene_texture_msaa.descriptor.format,
                blend: None,
                write_mask: Default::default(),
            })])
            .build();
        {
            crate::profile_scope!("View assets");
            self.prepare_view(draws, view.environment.as_ref());
        }
        {
            crate::profile_scope!("Post-process settings");
            self.post_process_settings.resolve_into(
                &draws.post_process,
                &self.asset_context.types(),
                &camera_transform.position,
            );
            for effect in view.effects_off {
                self.post_process_settings.switch_off(*effect);
            }
        }
        let jitter = self.prepare_jitter(view);
        self.load_camera_uniforms(queue, camera, camera_transform, jitter);
        self.post_process.set_view_to_world(match jitter {
            Some(jitter) => camera_transform.matrix() * jitter.remove_from_view(&camera_planes),
            None => camera_transform.matrix(),
        });
        if let Some(gizmo_options) = &view.gizmos {
            crate::profile_scope!("Gizmos");
            let picker = &mut self.picker;
            self.gizmo_renderer.draw_gizmos(
                device,
                queue,
                camera,
                camera_transform,
                [
                    self.targets.scene_texture_msaa.descriptor.size.width as f32,
                    self.targets.scene_texture_msaa.descriptor.size.height as f32,
                ],
                scene,
                gizmo_options,
                physics_debug_pipeline,
                |game_object_id| picker.register(&draws.object_ids, game_object_id),
            );
        }
        let lod_view = LodView::new(camera, camera_transform);
        let mut leveled_draws = pick_levels(&draws.draw_list, &lod_view, &draws.meshes);
        let draw_list = {
            crate::profile_scope!("Draw list");
            batch_levels(&mut leveled_draws);
            build_draw_list(&mut self.instances, &leveled_draws)
        };
        let blended = back_to_front(&draws.blended_draws, &camera_transform.inverse_matrix());
        let blended_draw_list = build_draw_list(
            &mut self.instances,
            &pick_levels(blended, &lod_view, &draws.meshes),
        );
        // The camera passes skip the static batches out of the view and what
        // shows only as a shadow; the shadow maps, which see what the camera
        // does not, draw them all.
        let view_draw_list = {
            crate::profile_scope!("Culling");
            let clip_from_world = camera.projection * camera_transform.inverse_matrix();
            draw_list
                .iter()
                .filter(|batch| !batch.shadow_only)
                .filter(|batch| {
                    draws
                        .batch_bounds
                        .get(&batch.mesh_id)
                        .is_none_or(|bounds| !outside_view(&clip_from_world, bounds))
                })
                .cloned()
                .collect::<Vec<_>>()
        };
        if let Some(counts) = &mut self.counts {
            let is_static = |batch: &&DrawBatch| draws.batch_bounds.contains_key(&batch.mesh_id);
            let all = draw_list.iter().filter(is_static).count() as u32;
            counts.static_batches_drawn = view_draw_list.iter().filter(is_static).count() as u32;
            counts.static_batches_culled = all - counts.static_batches_drawn;
        }
        {
            crate::profile_scope!("Mesh data");
            self.build_mesh_data(&render_context, draws);
        }
        {
            crate::profile_scope!("Lights");
            let shadow_camera = (self.options.shadows && view.shadows)
                .then(|| ShadowCamera::new(camera, camera_transform));
            self.light_manager.build_data(
                &render_context,
                &draws.lights,
                draws.ambient_light,
                shadow_camera.as_ref(),
            );
            if let Some(counts) = &mut self.counts {
                counts.shadow_lights = self.light_manager.shadow_plan().light_count();
            }
        }
        // Compute the skybox's environment maps before the meshes that are lit
        // by them and the skybox pass that draws its cubemap.
        {
            crate::profile_scope!("Skybox prepare");
            self.skybox_renderer.prepare(
                &render_context,
                &mut encoder.scope("Skybox prepare"),
                &self.sky_assets,
            );
        }
        let assets = draws.assets.lock_with(&self.sky_assets, &draws.meshes);
        if let Some(outline) = self.post_process_settings.get::<ComponentOutline>() {
            warn_unknown_outline_styles(
                &self.asset_context,
                &assets,
                &draw_list,
                self.gbuffer_renderer.pbr_shader_id(),
                drawn_outline_styles(outline).len(),
            );
        }
        let material_bind_groups = {
            crate::profile_scope!("Materials");
            self.materials.prepare(
                device,
                queue,
                &self.asset_context,
                draws.white_texture().clone(),
                &assets,
            )
        };
        // Shadow maps render before the scene pass that samples them.
        {
            crate::profile_scope!("Shadows");
            self.shadow_renderer.render(
                device,
                queue,
                &mut encoder,
                self.light_manager.shadow_plan(),
                &assets,
                &self.instances,
                &material_bind_groups,
                &draw_list,
                &draws.batch_bounds,
                &mut self.counts,
            );
        }
        let lighting = {
            crate::profile_scope!("Lighting bind groups");
            let black_texture_cube = black_texture_cube.read();
            let black_texture_2d = black_texture_2d.read();
            self.mesh_renderer.lighting_bind_groups(
                device,
                queue,
                &assets,
                MeshRenderDefaults {
                    black_texture_2d: &black_texture_2d,
                    black_texture_cube: &black_texture_cube,
                },
                &self.light_manager,
                &self.shadow_renderer.bindings(),
                draws.bounced_light(),
                &self.scene_camera_buffer,
                self.skybox_renderer.skybox_id(),
                self.sky_light_intensity,
                self.light_manager.ambient_light(),
                assets
                    .shader(self.gbuffer_renderer.grass_shader_id())
                    .map(|shader| crate::render::GrassSceneInputs {
                        layout: shader.bind_group_layouts[0].clone(),
                        field: self.gbuffer_renderer.grass_field_buffer(),
                    }),
            )
        };
        let mesh_targets = MeshRenderTargets {
            color: &self.targets.scene_texture_msaa,
            depth: &self.targets.scene_depth_texture,
        };
        // The geometry pass draws the PBR meshes and owns the depth, SSAO
        // measures their ambient occlusion, the lighting pass shades them,
        // and the forward pass draws every other mesh after them, against the
        // deferred depth.
        crate::profile_scope!("Record passes");
        let grass = crate::render::gbuffer::GrassFieldUniform {
            time: self.gbuffer_renderer.grass_time(),
            ..draws.grass
        };
        {
            crate::profile_scope!("G-buffer pass");
            self.gbuffer_renderer.render(
                &render_context,
                &mut encoder.scope("G-buffer"),
                &assets,
                &self.instances,
                &material_bind_groups,
                &view_draw_list,
                &self.scene_camera_buffer,
                &self.targets.scene_depth_texture,
                self.options.mesh_cull_mode,
                &grass,
                &mut self.counts,
            );
        }
        let gbuffer = self
            .gbuffer_renderer
            .targets()
            .expect("the geometry pass just drew the G-buffer");
        let gbuffer_depth = gbuffer
            .own_depth()
            .unwrap_or(&self.targets.scene_depth_texture);
        // At one sample the forward draws, the skybox and the particles write
        // into the G-buffer's depth next, so a chain pass that reads it gets
        // a copy taken now.
        let keep_gbuffer_depth = gbuffer.own_depth().is_none()
            && self
                .post_process
                .reads(&self.post_process_settings, SceneInput::GBufferDepth);
        if keep_gbuffer_depth {
            let copy = SceneTargets::gbuffer_depth_copy(
                &mut self.targets.gbuffer_depth_copy,
                &render_context,
                &self.targets.scene_depth_texture,
            );
            encoder.copy_texture_to_texture(
                self.targets.scene_depth_texture.texture.as_image_copy(),
                copy.texture.as_image_copy(),
                self.targets.scene_depth_texture.descriptor.size,
            );
        } else {
            self.targets.gbuffer_depth_copy = None;
        }
        // SSAO reads the G-buffer before anything else draws into its depth,
        // so the depth, normals and occlusion all describe the PBR surfaces.
        let occlusion = self.ssao.render(
            &render_context,
            &mut encoder,
            self.post_process_settings
                .get::<ComponentAmbientOcclusion>(),
            SsaoInputs {
                depth: gbuffer_depth,
                normals: &gbuffer.normals,
                camera: camera_planes,
            },
            &mut self.counts,
        );
        self.deferred_lighting.render(
            &render_context,
            &mut encoder.scope("Lighting"),
            gbuffer,
            gbuffer_depth,
            &lighting,
            occlusion,
            &self.targets.scene_texture_msaa,
            &self.targets.scene_depth_texture,
            camera.clear_color,
            &mut self.counts,
        );
        {
            crate::profile_scope!("Forward pass");
            self.mesh_renderer.render(
                &mut encoder.scope("Forward"),
                &assets,
                &self.instances,
                &material_bind_groups,
                &lighting,
                mesh_targets,
                &options,
                &view_draw_list,
                &self.gbuffer_renderer.deferred_shaders(),
                &mut self.counts,
            );
        }
        if grass.fades() {
            // The grass within the benders' fade radius, blended over
            // everything opaque.
            crate::profile_scope!("Transparent grass pass");
            self.mesh_renderer.render_grass(
                &render_context,
                &mut encoder.scope("Transparent grass"),
                &assets,
                &self.instances,
                &material_bind_groups,
                &lighting,
                MeshRenderTargets {
                    color: &self.targets.scene_texture_msaa,
                    depth: &self.targets.scene_depth_texture,
                },
                self.options.samples,
                self.options.mesh_cull_mode,
                &view_draw_list,
                self.gbuffer_renderer.grass_shader_id(),
                &mut self.counts,
            );
        }
        if self.options.object_ids {
            crate::profile_scope!("Object id pass");
            let object_draw_list = [view_draw_list.as_slice(), &blended_draw_list].concat();
            self.mesh_renderer.render_object_ids(
                device,
                &mut encoder.scope("Object ids"),
                &assets,
                &self.instances,
                MeshRenderTargets {
                    color: &self.targets.scene_object_id_texture,
                    depth: &self.targets.scene_object_id_depth_texture,
                },
                &self.camera_uniform_buffer,
                &object_draw_list,
                view.gizmos.is_some().then_some(&mut self.gizmo_renderer),
                &mut self.counts,
            );
            let object_id = |object| self.picker.object_id_for_game_object(object);
            let selected = object_id(self.selected_game_object);
            let hovered = object_id(self.hovered_game_object);
            self.selection_outline.set_selected_object_id(selected);
            self.selection_outline.set_hovered_object_id(hovered);
            self.selection_outline.render_silhouettes(
                &render_context,
                &mut encoder.scope("Outline silhouettes"),
                self.targets.scene_object_id_texture.descriptor.size,
                SilhouetteDraws {
                    assets: &assets,
                    view_instances: &self.instances,
                    camera_uniform_buffer: &self.camera_uniform_buffer,
                    draw_list: &object_draw_list,
                    gizmos: view.gizmos.is_some().then_some(&self.gizmo_renderer),
                },
                &mut self.counts,
            );
        }
        drop(assets);
        self.skybox_renderer.render(
            &render_context,
            &mut encoder.scope("Skybox"),
            &self.sky_assets,
            &self.targets.scene_texture_msaa,
            &self.targets.scene_depth_texture,
            &self.scene_camera_buffer,
            self.options.samples,
            &mut self.counts,
        );
        if !blended_draw_list.is_empty() {
            // The alpha-blended PBR meshes, back to front over everything
            // opaque and the sky, tested against the scene depth but not
            // written to it. Back faces are culled whatever the view's cull
            // mode, so a closed mesh never shows its far side through itself.
            crate::profile_scope!("Blended pass");
            let assets = draws.assets.lock_with(&self.sky_assets, &draws.meshes);
            self.mesh_renderer.render(
                &mut encoder.scope("Blended"),
                &assets,
                &self.instances,
                &material_bind_groups,
                &lighting,
                MeshRenderTargets {
                    color: &self.targets.scene_texture_msaa,
                    depth: &self.targets.scene_depth_texture,
                },
                &PipelineOptions::builder()
                    .samples(self.options.samples)
                    .fragment_targets(vec![Some(wgpu::ColorTargetState {
                        format: self.targets.scene_texture_msaa.descriptor.format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })])
                    .depth_stencil(Some(wgpu::DepthStencilState {
                        depth_write_enabled: false,
                        ..RenderUtils::depth_default(
                            self.targets.scene_depth_texture.descriptor.format,
                        )
                    }))
                    .build(),
                &blended_draw_list,
                &[],
                &mut self.counts,
            );
        }
        {
            crate::profile_scope!("Particle passes");
            self.particle_renderer.render(
                &render_context,
                &mut encoder.scope("Particles"),
                &self.asset_context,
                draws.scene(),
                &draws.particles,
                particles,
                &camera_transform.position,
                &self.scene_camera_buffer,
                &self.targets.scene_texture_msaa,
                &self.targets.scene_depth_texture,
                self.options.samples,
                self.post_process
                    .reads(&self.post_process_settings, SceneInput::ParticleDepth),
                &mut self.counts,
            );
        }
        // Last, so the vectors belong to the surfaces of the finished depth.
        if self
            .post_process
            .reads(&self.post_process_settings, SceneInput::Velocity)
        {
            crate::profile_scope!("Motion vectors");
            self.motion_vectors.render(
                &render_context,
                &mut encoder.scope("Motion vectors"),
                draws,
                &leveled_draws,
                &draw_list,
                &self.instances,
                MotionVectorInputs {
                    camera,
                    camera_transform,
                    camera_uniform_buffer: &self.scene_camera_buffer,
                    scene_depth: &self.targets.scene_depth_texture,
                    cull_mode: self.options.mesh_cull_mode,
                    sky_assets: &self.sky_assets,
                },
                &mut self.counts,
            );
        } else {
            self.motion_vectors.release();
        }
        drop(encoder);
        queue.submit(Some(frame_encoder.finish()));
        if own_draws.is_some() {
            self.own_draws = own_draws;
        }
    }

    /// Resolves the scene, runs the post-processing chain into the scene
    /// texture, then composites the editor overlays over it for
    /// presentation.
    ///
    /// It finishes the view the last [`Self::render_scene_base`] rendered, and
    /// the chain uses the settings that call resolved from its scene. The
    /// overlays (grid, gizmos, and the outline of the objects hovered and
    /// selected when that call rendered) draw after the whole chain, so post-processing never
    /// changes their colors. Call it once after each
    /// [`Self::render_scene_base`]: above one sample the resolve discards the
    /// multisampled surface.
    ///
    /// When that view shows a G-buffer target, the target replaces the
    /// post-processed image, and the chain does not run.
    ///
    /// [`SceneView::continuous`] says when TAA may run in it.
    pub fn finalize_scene(&mut self) {
        let profile_name = self.options.profile_name;
        crate::profile_scope!("Finalize scene", profile_name);
        let render_context = self.asset_context.render_context().clone();
        let device = render_context.device();
        let queue = render_context.queue();
        let mut finalize_encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("scene_finalize_encoder"),
        });
        let mut encoder =
            GpuScope::new_with(&mut finalize_encoder, || format!("{profile_name} finalize"));
        if let Some(view) = self.gbuffer_view {
            if self.gbuffer_renderer.render_view(
                &render_context,
                &mut encoder,
                view,
                &self.targets.scene_texture,
                &mut self.counts,
            ) {
                self.last_post_process_plan = Default::default();
                self.post_process.clear_targets();
                self.render_overlays(&render_context, &mut encoder.scope("Overlays"));
                drop(encoder);
                queue.submit(Some(finalize_encoder.finish()));
                return;
            }
        }
        let source = match &self.targets.hdr_resolved {
            Some(hdr_resolved) => {
                Self::resolve_scene_texture(
                    &self.targets.scene_texture_msaa,
                    hdr_resolved,
                    &mut encoder.scope("Resolve"),
                );
                hdr_resolved
            }
            None => &self.targets.scene_texture_msaa,
        };
        let mut post_process = encoder.scope("Post-process");
        // The G-buffer is single-sample at every sample count, so passes read
        // its targets as they are: nothing is resolved or copied for them.
        let gbuffer = self.gbuffer_renderer.targets();
        self.last_post_process_plan = self.post_process.run(
            &render_context,
            &mut post_process,
            &self.post_process_settings,
            &mut self.counts,
            ChainTargets {
                source,
                output: &self.targets.scene_texture,
                depth: &self.targets.scene_depth_texture,
                particle_depth: self.particle_renderer.particle_depth(),
                normals: gbuffer.map(|gbuffer| &gbuffer.normals),
                albedo: gbuffer.map(|gbuffer| &gbuffer.albedo),
                gbuffer_depth: gbuffer
                    .and_then(GBufferTargets::own_depth)
                    .or(self.targets.gbuffer_depth_copy.as_ref()),
                material: gbuffer.map(|gbuffer| &gbuffer.material),
                velocity: self.motion_vectors.target(),
            },
        );
        drop(post_process);
        self.render_overlays(&render_context, &mut encoder.scope("Overlays"));
        drop(encoder);
        queue.submit(Some(finalize_encoder.finish()));
    }

    /// Drops resolved effects, those of the renderer's own collection and
    /// the project's post-process passes before a reload replaces an assembly that
    /// may define them. The next render builds the passes again from the
    /// type registry published then. A shared [`DrawCollection`] clears its
    /// own effects with [`DrawCollection::clear_post_process_volumes`].
    pub fn clear_post_process_settings(&mut self) {
        self.post_process_settings.clear();
        self.post_process.clear_project_passes();
        self.project_passes = false;
        if let Some(draws) = &mut self.own_draws {
            draws.clear_post_process_volumes();
        }
    }

    /// Drops every asset the last render kept to draw again: the meshes,
    /// materials, textures, shaders and skyboxes it resolved, and the meshes
    /// and prefab parts of its own collection's terrain and foliage caches,
    /// and the material buffers and bind groups, which hold texture views.
    /// The next render resolves them again. A renderer that draws one scene
    /// once and is kept for the next, as the thumbnail generator's is, calls
    /// it after each render, so it holds none of the scene's assets in
    /// between. A shared [`DrawCollection`] releases its own.
    pub fn release_assets(&mut self) {
        self.sky_assets.clear();
        self.materials.clear();
        self.own_draws = None;
        self.skybox_renderer.set_skybox(None);
    }

    /// The settings resolved by the most recent scene render, without the effects its
    /// [`SceneView::effects_off`] turned off.
    pub fn post_process_settings(&self) -> &PostProcessSettings {
        &self.post_process_settings
    }

    /// The ambient occlusion pass, which runs before the lighting pass.
    pub fn ambient_occlusion(&self) -> &SsaoPass {
        &self.ssao
    }

    /// The post-processing chain this renderer runs.
    pub fn post_process(&self) -> &PostProcessChain {
        &self.post_process
    }

    /// The post-processing chain, to add a pass to it in tests.
    #[cfg(test)]
    pub(crate) fn post_process_mut(&mut self) -> &mut PostProcessChain {
        &mut self.post_process
    }

    /// The plan the last [`Self::finalize_scene`] ran.
    pub fn last_post_process_plan(&self) -> &ChainPlan {
        &self.last_post_process_plan
    }

    /// Draws the enabled overlays, in order grid, gizmos, outline, over the
    /// post-processed scene texture, depth-tested against the multisampled
    /// scene depth.
    fn render_overlays(
        &mut self,
        render_context: &Arc<RenderContext>,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        let context = OverlayContext {
            render_context,
            grid: self.options.grid,
            gizmos: self.gizmos_shown,
            format: OverlayCompositor::FORMAT,
            samples: self.options.samples,
            object_ids: &self.targets.scene_object_id_texture,
        };
        let overlays: &mut [&mut dyn OverlayPass] = &mut [
            &mut self.grid_renderer,
            &mut self.gizmo_renderer,
            &mut self.selection_outline,
        ];
        self.overlay.run(
            encoder,
            overlays,
            &context,
            &self.targets.scene_depth_texture,
            &self.targets.scene_texture,
        );
    }

    /// The overlay compositor, whose target exists only while an overlay is
    /// enabled.
    pub fn overlay(&self) -> &OverlayCompositor {
        &self.overlay
    }

    /// Collects `scene`'s draws into the renderer's own collection and
    /// prepares this view to draw them, as a render without shared draws
    /// does.
    #[cfg(test)]
    fn build_asset_data(&mut self, scene: &Scene) {
        let mut draws = self.take_own_draws().expect("the white texture loads");
        draws.collect(scene);
        self.prepare_view(&draws, None);
        self.own_draws = Some(draws);
    }

    /// Batches the draws of the renderer's own collection.
    #[cfg(test)]
    fn build_own_draw_list(&mut self) -> Vec<DrawBatch> {
        let draws = self
            .own_draws
            .as_ref()
            .expect("the renderer collected its draws");
        let draws: Vec<_> = draws.draw_list.iter().map(|draw| (draw, 0)).collect();
        build_draw_list(&mut self.instances, &draws)
    }

    /// The draws of the renderer's own collection.
    #[cfg(test)]
    fn draws(&self) -> &DrawCollection {
        self.own_draws
            .as_ref()
            .expect("the renderer collected its draws")
    }

    /// Prepares this view to draw `draws`: takes their object ids and
    /// selects the view's own sky, `environment` when it has one.
    fn prepare_view(&mut self, draws: &DrawCollection, environment: Option<&SceneEnvironment>) {
        self.sky_assets.clear();
        self.picker.begin_frame(draws);
        let sky = select_sky(
            &draws.sky_lights,
            environment,
            &self.asset_context,
            &mut self.sky_assets,
        );
        self.skybox_renderer.set_skybox(sky.skybox);
        self.skybox_renderer.set_visible(sky.visible);
        self.sky_light_intensity = sky.intensity;
        // The view batches the draws into its instance lists again.
        self.instances.begin_frame();
    }

    /// Uploads the view's instances and the collection's bone palettes.
    fn build_mesh_data(&mut self, render_context: &RenderContext, draws: &DrawCollection) {
        let device = render_context.device();
        let mesh_ids: Vec<_> = self.instances.mesh_ids().collect();
        for mesh_id in mesh_ids {
            let num_bones = draws
                .assets
                .mesh(mesh_id)
                .map_or(0, |mesh| mesh.read().bones.len() as u32);
            let palettes = draws
                .bone_palettes
                .get(&mesh_id)
                .map_or(&[][..], Vec::as_slice);
            self.instances
                .upload(device, render_context.queue(), mesh_id, num_bones, palettes);
        }
    }

    /// Returns the resolved scene color texture.
    pub fn scene_texture(&self) -> &RenderTarget {
        &self.targets.scene_texture
    }

    /// Returns the egui texture that shows the scene color texture, when
    /// available.
    pub fn scene_ui_texture_id(&self) -> Option<egui::TextureId> {
        self.targets.scene_texture.ui_texture_id
    }

    /// Returns the current pixel size of the scene render target.
    pub fn scene_texture_size(&self) -> (u32, u32) {
        self.targets.size()
    }

    /// Requests an object-id readback for the scene-texture pixel and returns
    /// the latest completed value while keeping one readback in flight.
    pub fn request_pick_game_object(&mut self, x: u32, y: u32) -> Option<Uuid> {
        let render_context = &self.asset_context.render_context();
        self.picker.finish_pending(render_context, false);

        let (width, height) = self.scene_texture_size();
        if x >= width || y >= height {
            return None;
        }

        self.picker
            .request_pick(render_context, &self.targets.scene_object_id_texture, x, y)
    }

    /// Returns the rendered game object under the given scene-texture pixel.
    ///
    /// This waits for the readback to complete, so use it for authoritative
    /// click selection rather than per-frame hover updates.
    pub fn pick_game_object(&mut self, x: u32, y: u32) -> Option<Uuid> {
        let (width, height) = self.scene_texture_size();
        if x >= width || y >= height {
            return None;
        }

        self.picker.pick(
            self.asset_context.render_context(),
            &self.targets.scene_object_id_texture,
            x,
            y,
        )
    }

    /// Submits an asynchronous copy of the resolved scene color texture into a
    /// CPU-readable buffer, or `None` when the texture has no size yet.
    ///
    /// Poll the returned [`TextureReadback`] with
    /// [`TextureReadback::try_finish`] on subsequent frames.
    pub fn submit_scene_texture_readback(&self) -> Option<TextureReadback> {
        TextureReadback::submit(
            self.asset_context.render_context(),
            &self.targets.scene_texture,
        )
    }

    /// The jitter of the frame that draws `view`, or `None` when its settings
    /// do not ask for TAA. Where they do and the view cannot blend frames,
    /// this turns them to FXAA.
    fn prepare_jitter(&mut self, view: &SceneView) -> Option<Jitter> {
        let anti_aliasing = self
            .post_process_settings
            .get_mut::<ComponentAntiAliasing>()
            .filter(|settings| settings.method == AntiAliasingMethod::Taa)?;
        if !view.continuous || view.gbuffer_view.is_some() {
            anti_aliasing.method = AntiAliasingMethod::Fxaa;
            return None;
        }
        let jitter = Jitter::of_frame(self.jittered_frames, self.targets.size());
        self.jittered_frames = self.jittered_frames.wrapping_add(1);
        Some(jitter)
    }

    /// Uploads the view's camera, and the one the scene draws through, which
    /// is the same but for `jitter`.
    fn load_camera_uniforms(
        &self,
        queue: &wgpu::Queue,
        camera: &Camera,
        camera_transform: &Transform,
        jitter: Option<Jitter>,
    ) {
        let (width, height) = self.targets.size();
        let load = |buffer: &wgpu::Buffer, projection: &Mat4| {
            let camera_uniform = CameraUniform::new(
                &camera_transform.inverse_matrix(),
                projection,
                camera.near_plane,
                camera.far_plane,
                [width as f32, height as f32],
            );
            queue.write_buffer(buffer, 0, bytemuck::cast_slice(&[camera_uniform]));
        };
        load(&self.camera_uniform_buffer, &camera.projection);
        load(
            &self.scene_camera_buffer,
            &jitter.map_or(camera.projection, |jitter| {
                jitter.apply_to(&camera.projection)
            }),
        );
    }

    /// Resolves the multisampled scene color into the single-sample
    /// `hdr_resolved`, through a render pass whose resolve target it is: a
    /// multisampled texture cannot be the source of a texture copy.
    fn resolve_scene_texture(
        scene_texture_msaa: &RenderTarget,
        hdr_resolved: &RenderTarget,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Scene Resolve"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &scene_texture_msaa.view,
                resolve_target: Some(&hdr_resolved.view),
                // This is the multisampled surface's last use: the next
                // `render_scene_base` clears it, so only the resolve is kept.
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
    }

    /// Resizes the internal scene color and depth textures.
    pub fn resize_textures(&mut self, width: u32, height: u32) {
        let (current_width, current_height) = self.targets.size();
        if current_width == width && current_height == height {
            return;
        }
        log::trace!(
            "Resizing scene renderer textures from {}x{} to {}x{}",
            current_width,
            current_height,
            width,
            height
        );
        self.picker.cancel_pending();
        self.targets = SceneTargets::new(
            self.asset_context.render_context().clone(),
            width,
            height,
            self.options.samples,
        );
        self.gbuffer_renderer
            .resize(self.asset_context.render_context(), (width, height));
        self.ssao.release_targets();
        self.post_process.clear_targets();
        self.overlay.clear_targets();
    }
}

/// `draws`, farthest first, by the depth of each object's origin along the
/// view of `view` (world to view space, looking down +Z). Objects at one
/// depth keep the order they were collected in.
fn back_to_front<'a>(draws: &'a [DrawListElement], view: &Mat4) -> Vec<&'a DrawListElement> {
    let depth = |draw: &DrawListElement| (view * Mat4::from(draw.transform).column(3)).z;
    let mut sorted: Vec<_> = draws.iter().collect();
    sorted.sort_by(|a, b| depth(b).total_cmp(&depth(a)));
    sorted
}

/// A draw with the level of detail a view draws it with.
pub(crate) type LeveledDraw<'a> = (&'a DrawListElement, usize);

/// `draws`, in their order, each with the level of detail that `view` draws it
/// with.
fn pick_levels<'a>(
    draws: impl IntoIterator<Item = &'a DrawListElement>,
    view: &LodView,
    meshes: &MeshCache,
) -> Vec<LeveledDraw<'a>> {
    draws
        .into_iter()
        .map(|draw| {
            let mesh = draw.has_lods.then(|| meshes.get(draw.mesh_id)).flatten();
            let level = mesh.map_or(0, |mesh| mesh.level_in(view, &draw.transform));
            (draw, level)
        })
        .collect()
}

/// Orders each run of `draws` that could share a batch by level, so it makes
/// one batch per level.
fn batch_levels(draws: &mut [LeveledDraw]) {
    let key = |draw: &DrawListElement| {
        (
            draw.shader_id,
            draw.mat_id,
            draw.mesh_id,
            draw.cast_shadows,
            draw.shadow_only,
        )
    };
    for run in draws.chunk_by_mut(|(a, _), (b, _)| key(a) == key(b)) {
        run.sort_by_key(|(_, level)| *level);
    }
}

/// Batches the frame's draw-list elements, in their order, appending their instances to
/// the view's instance list of each mesh. A batch is a run of one shader,
/// material, mesh and level of detail that all cast shadows or all do not, and
/// that all show or all do not, so each pass can skip whole batches.
pub(crate) fn build_draw_list(
    view_instances: &mut ViewInstances,
    draws: &[LeveledDraw],
) -> Vec<DrawBatch> {
    let mut draw_list: Vec<DrawBatch> = Default::default();
    for &(
        &DrawListElement {
            shader_id,
            mat_id,
            mesh_id,
            bone_transform_index,
            object_id,
            transform,
            cast_shadows,
            shadow_only,
            has_lods: _,
            fixed: _,
        },
        level,
    ) in draws
    {
        let index = view_instances.push(
            mesh_id,
            Instance {
                bone_transform_index,
                object_id,
                _padding: Default::default(),
                transform,
            },
        );
        match draw_list.last_mut() {
            Some(batch)
                if (
                    batch.shader_id,
                    batch.mat_id,
                    batch.mesh_id,
                    batch.level,
                    batch.cast_shadows,
                    batch.shadow_only,
                ) == (shader_id, mat_id, mesh_id, level, cast_shadows, shadow_only)
                    && batch.instances.end == index =>
            {
                batch.instances.end += 1;
            }
            _ => draw_list.push(DrawBatch {
                shader_id,
                mat_id,
                mesh_id,
                level,
                instances: index..index + 1,
                cast_shadows,
                shadow_only,
            }),
        }
    }
    draw_list
}

/// Warns, once per material and style, about each PBR material drawn this
/// frame whose `outline_style` is past the end of the Outline effect's
/// `count` styles: its surfaces draw no ink.
fn warn_unknown_outline_styles(
    context: &Registries,
    assets: &LockedAssetRenderState<'_>,
    draw_list: &[DrawBatch],
    pbr_shader_id: AssetId,
    count: usize,
) {
    for batch in draw_list
        .iter()
        .filter(|batch| batch.shader_id == pbr_shader_id)
    {
        let Some(material) = assets.material(batch.mat_id) else {
            continue;
        };
        let style = material.outline_style();
        if style as usize > count {
            crate::logging::warn_once(format!("outline-style:{}:{style}", batch.mat_id), || {
                format!(
                        "Material `{}` uses outline style {style}, but the Outline effect has {count}                          styles; it draws no outline",
                        context.assets().asset_name(batch.mat_id)
                    )
            });
        }
    }
}

#[cfg(test)]
mod tests;
