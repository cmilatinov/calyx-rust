use crate::assets::skybox::Skybox;
use crate::assets::skybox::SkyboxShaders;
use crate::assets::AssetHandle;
use crate::assets::{AssetId, AssetRegistry};
use crate::profiler::RenderCounts;
use crate::registries::Registries;
use crate::render::asset_render_state::AssetRenderState;
use crate::render::mesh_cache::GpuMesh;
use crate::render::render_utils::RenderUtils;
use crate::render::RenderTarget;
use crate::render::{CachedBindGroup, PipelineOptions, RenderContext, SceneRendererError, Shader};
use egui_wgpu::wgpu;
use uuid::Uuid;

pub struct SkyboxRenderer {
    skybox: Option<Uuid>,
    /// Whether the selected skybox is drawn as the sky, or only lights.
    visible: bool,
    skybox_shader: AssetHandle<Shader>,
    skybox_cubemap_shader: AssetHandle<Shader>,
    skybox_irradiance_cubemap_shader: AssetHandle<Shader>,
    skybox_prefilter_cubemap_shader: AssetHandle<Shader>,
    skybox_brdf_shader: AssetHandle<Shader>,
    skybox_cubemap_mip_shader: AssetHandle<Shader>,
    /// The built-in cube the sky draws on.
    cube_mesh: GpuMesh,
    panorama_bind_group: CachedBindGroup<(wgpu::BindGroupLayout, wgpu::TextureView, wgpu::Sampler)>,
    /// The camera uniform as the skybox shader's group 0.
    camera_bind_group: CachedBindGroup<(wgpu::BindGroupLayout, wgpu::Buffer)>,
}

impl SkyboxRenderer {
    pub fn new(context: &Registries) -> Result<Self, SceneRendererError> {
        let load = |name| SceneRendererError::load::<Shader>(context, name);
        let cube = SceneRendererError::builtin(context.assets().cube(), AssetRegistry::CUBE_MESH)?;
        let cube_mesh = GpuMesh::new(context.render_context().device(), &cube.read());
        Ok(Self {
            skybox: None,
            visible: true,
            skybox_shader: load("engine/shaders/environment/skybox")?,
            skybox_cubemap_shader: load("engine/shaders/environment/cubemap")?,
            skybox_irradiance_cubemap_shader: load("engine/shaders/environment/irradiance")?,
            skybox_prefilter_cubemap_shader: load("engine/shaders/environment/prefilter")?,
            skybox_brdf_shader: load("engine/shaders/environment/brdf")?,
            skybox_cubemap_mip_shader: load("engine/shaders/utility/mip_generator_cube")?,
            cube_mesh,
            panorama_bind_group: Default::default(),
            camera_bind_group: Default::default(),
        })
    }

    pub fn skybox_id(&self) -> Option<AssetId> {
        self.skybox
    }

    pub fn set_skybox(&mut self, skybox: Option<Uuid>) {
        self.skybox = skybox;
    }

    /// Sets whether [`Self::render`] draws the selected skybox. A hidden
    /// skybox still lights the scene.
    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    fn selected_skybox_ref(
        skybox: Option<Uuid>,
        assets: &AssetRenderState,
    ) -> Option<&AssetHandle<Skybox>> {
        skybox.and_then(|id| assets.skybox(id))
    }

    /// Records the selected skybox's environment-map passes into `encoder`
    /// the first time it is used. Call it before anything in the frame draws
    /// with the skybox, so its maps are computed before they are read.
    pub fn prepare(
        &self,
        render_context: &RenderContext,
        encoder: &mut wgpu::CommandEncoder,
        assets: &AssetRenderState,
    ) {
        if let Some(skybox_ref) = Self::selected_skybox_ref(self.skybox, assets) {
            skybox_ref.write().prepare(
                SkyboxShaders {
                    cubemap_shader: &self.skybox_cubemap_shader,
                    irradiance_cubemap_shader: &self.skybox_irradiance_cubemap_shader,
                    prefilter_cubemap_shader: &self.skybox_prefilter_cubemap_shader,
                    brdf_shader: &self.skybox_brdf_shader,
                    cubemap_mip_shader: &self.skybox_cubemap_mip_shader,
                },
                render_context,
                encoder,
            );
        }
    }

    /// Draws the selected skybox once [`Self::prepare`] has computed its maps.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        render_context: &RenderContext,
        encoder: &mut wgpu::CommandEncoder,
        assets: &AssetRenderState,
        scene_texture_msaa: &RenderTarget,
        scene_depth_texture: &RenderTarget,
        camera_uniform_buffer: &wgpu::Buffer,
        samples: u32,
        counts: &mut Option<RenderCounts>,
    ) {
        let skybox = Self::selected_skybox_ref(self.skybox, assets)
            .filter(|_| self.visible)
            .map(|skybox_ref| skybox_ref.read())
            .filter(|skybox| skybox.environment_maps().is_some());
        if let Some(skybox) = skybox {
            let device = render_context.device();
            let shader = self.skybox_shader.read();
            let camera_layout = &shader.bind_group_layouts[0];
            let camera_bind_group = self
                .camera_bind_group
                .get_or_create(
                    (camera_layout.clone(), camera_uniform_buffer.clone()),
                    || {
                        device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("skybox_camera_bind_group"),
                            layout: camera_layout,
                            entries: &[wgpu::BindGroupEntry {
                                binding: 0,
                                resource: camera_uniform_buffer.as_entire_binding(),
                            }],
                        })
                    },
                )
                .clone();
            let layout = &shader.bind_group_layouts[1];
            let panorama = &skybox.texture;
            let bind_group = self.panorama_bind_group.get_or_create(
                (
                    layout.clone(),
                    panorama.view.clone(),
                    panorama.sampler.clone(),
                ),
                || {
                    device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("skybox_panorama_bind_group"),
                        layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(&panorama.view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Sampler(&panorama.sampler),
                            },
                        ],
                    })
                },
            );
            let mut render_pass = RenderUtils::overlay_pass(
                encoder,
                &scene_texture_msaa.view,
                Some(&scene_depth_texture.view),
                "Skybox",
            );
            let options = PipelineOptions::builder()
                .fragment_targets(vec![Some(wgpu::ColorTargetState {
                    format: scene_texture_msaa.descriptor.format,
                    blend: None,
                    write_mask: Default::default(),
                })])
                .samples(samples)
                .cull_mode(Some(wgpu::Face::Front))
                .build();
            let Some(pipeline) = shader.pipeline(&options) else {
                return;
            };
            render_pass.set_pipeline(&pipeline);
            render_pass.set_bind_group(0, &camera_bind_group, &[]);
            render_pass.set_bind_group(1, bind_group, &[]);
            self.cube_mesh.bind(&mut render_pass);
            self.cube_mesh
                .draw_instanced(&mut render_pass, 0..1, counts);
        } else {
            // Release the panorama of a skybox no longer drawn.
            self.panorama_bind_group.clear();
        }
    }
}

#[cfg(test)]
mod tests;
