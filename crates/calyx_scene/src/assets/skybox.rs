use calyx_engine_derive::TypeUuid;
use eframe::wgpu::{self, CommandEncoder};
use std::path::Path;
use std::sync::{Arc, RwLockReadGuard};

use super::{error::AssetError, texture::Texture, Asset, LoadedAsset};
use crate::assets::AssetHandle;
use crate::registries::Registries;
use crate::{
    self as calyx_engine,
    render::{RenderContext, Shader},
};

/// Environment map asset with precomputed lighting textures.
#[derive(TypeUuid)]
#[uuid = "bdb5dd3a-cca4-453d-8260-ff2bdf2a05b2"]
pub struct Skybox {
    /// The panorama, an equirectangular image with its mips, drawn as the sky.
    pub texture: Texture,
    /// The panorama as a cubemap, which the lighting maps are computed from.
    pub cubemap: Texture,
    /// Irradiance cubemap for diffuse image-based lighting.
    pub irradiance_cubemap: Texture,
    /// Prefiltered cubemap for specular image-based lighting.
    pub prefilter_cubemap: Texture,
    /// BRDF integration lookup texture.
    pub brdf_map: Texture,
    /// Whether derived textures need to be regenerated.
    pub dirty: bool,
}

/// Shader set required to prepare a [`Skybox`] asset.
pub struct SkyboxShaders<'a> {
    /// Equirectangular-to-cubemap shader.
    pub cubemap_shader: &'a AssetHandle<Shader>,
    /// Irradiance convolution shader.
    pub irradiance_cubemap_shader: &'a AssetHandle<Shader>,
    /// Specular prefilter shader.
    pub prefilter_cubemap_shader: &'a AssetHandle<Shader>,
    /// BRDF integration shader.
    pub brdf_shader: &'a AssetHandle<Shader>,
    /// Cubemap mip generation shader.
    pub cubemap_mip_shader: &'a AssetHandle<Shader>,
}

impl Asset for Skybox {
    fn asset_name() -> &'static str
    where
        Self: Sized,
    {
        "Skybox"
    }

    fn file_extensions() -> &'static [&'static str] {
        &["exr", "hdr"]
    }

    fn from_file(game: &Registries, path: &Path) -> Result<LoadedAsset<Self>, AssetError> {
        let LoadedAsset { asset: texture, .. } = Texture::from_file(game, path)?;
        Ok(LoadedAsset::new(Self::new(game.render_context(), texture)))
    }
}

impl Skybox {
    const WORKGROUP_SIZE: f32 = 8.0;
    const NUM_ROUGHNESS_VALUES: u32 = 5;
    /// Edge length of the faces of the cubemap the lighting maps are computed
    /// from. The sky itself is drawn from the panorama, so this does not limit
    /// its sharpness.
    const LIGHTING_CUBEMAP_SIZE: u32 = 1024;
    /// Edge length of the irradiance cubemap's faces. Irradiance varies slowly
    /// with direction, so a small map sampled with linear filtering holds it,
    /// and each texel integrates about 15.8k environment samples: at 512 the
    /// pass cost most of a second of GPU time on the first frame.
    const IRRADIANCE_SIZE: u32 = 32;

    /// Creates a skybox for the lat-long `texture`, with derived maps that
    /// [`Self::prepare`] fills in before the skybox is used.
    pub fn new(render_context: &Arc<RenderContext>, mut texture: Texture) -> Self {
        texture.set_sampler(&Self::panorama_sampler());
        let cubemap = Texture::new(
            render_context.clone(),
            &wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: Self::LIGHTING_CUBEMAP_SIZE,
                    height: Self::LIGHTING_CUBEMAP_SIZE,
                    depth_or_array_layers: 6,
                },
                mip_level_count: Self::NUM_ROUGHNESS_VALUES,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            None,
            Some(wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::Cube),
                ..Default::default()
            }),
        );
        let irradiance_cubemap = Texture::new(
            render_context.clone(),
            &wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: Self::IRRADIANCE_SIZE,
                    height: Self::IRRADIANCE_SIZE,
                    depth_or_array_layers: 6,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            None,
            Some(wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::Cube),
                ..Default::default()
            }),
        );
        let prefilter_cubemap = Texture::new(
            render_context.clone(),
            &wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: 256,
                    height: 256,
                    depth_or_array_layers: 6,
                },
                mip_level_count: Self::NUM_ROUGHNESS_VALUES,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            None,
            Some(wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::Cube),
                ..Default::default()
            }),
        );
        let brdf_map = Texture::new(
            render_context.clone(),
            &wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: 512,
                    height: 512,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rg32Float,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            None,
            None,
        );
        Self {
            texture,
            cubemap,
            irradiance_cubemap,
            prefilter_cubemap,
            brdf_map,
            dirty: true,
        }
    }

    /// Samples a panorama across the seam where its left and right edges meet.
    fn panorama_sampler() -> wgpu::SamplerDescriptor<'static> {
        wgpu::SamplerDescriptor {
            label: Some("panorama"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        }
    }

    /// The irradiance, prefilter and BRDF maps for image-based lighting, or
    /// `None` until [`Self::prepare`] has computed them.
    pub fn environment_maps(&self) -> Option<(&Texture, &Texture, &Texture)> {
        (!self.dirty).then_some((
            &self.irradiance_cubemap,
            &self.prefilter_cubemap,
            &self.brdf_map,
        ))
    }

    fn num_workgroups_xy(texture_size: u32) -> u32 {
        (texture_size as f32 / Self::WORKGROUP_SIZE).ceil() as u32
    }

    fn create_src_dst_bind_group(
        device: &wgpu::Device,
        shader: &Shader,
        src: &Texture,
        dst: &Texture,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &shader.bind_group_layouts[0],
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&src.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&src.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(
                        &dst.create_cubemap_array_view(None),
                    ),
                },
            ],
        })
    }

    fn create_src_dst_array_bind_group(
        device: &wgpu::Device,
        shader: &Shader,
        src: &Texture,
        dst: &Texture,
        dst_mips: u32,
    ) -> wgpu::BindGroup {
        let views = (0..dst_mips)
            .map(|mip| dst.create_cubemap_array_view(Some(mip)))
            .collect::<Vec<_>>();
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &shader.bind_group_layouts[0],
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&src.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&src.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureViewArray(
                        views.iter().collect::<Vec<_>>().as_slice(),
                    ),
                },
            ],
        })
    }

    fn create_dst_bind_group(
        device: &wgpu::Device,
        shader: &Shader,
        dst: &Texture,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &shader.bind_group_layouts[0],
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&dst.view),
            }],
        })
    }

    fn prepare_step(
        &self,
        shader: &RwLockReadGuard<Shader>,
        encoder: &mut CommandEncoder,
        bind_group: &wgpu::BindGroup,
        num_workgroups_xy: u32,
        num_workgroups_z: Option<u32>,
    ) {
        let mut compute_pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: None,
            timestamp_writes: None,
        });
        if let Some(kernel) = shader.compute_pipeline("compute_main") {
            compute_pass.set_pipeline(&kernel.pipeline);
            compute_pass.set_bind_group(0, bind_group, &[]);
            compute_pass.dispatch_workgroups(
                num_workgroups_xy,
                num_workgroups_xy,
                num_workgroups_z.unwrap_or(6),
            );
        }
    }

    #[doc(hidden)]
    pub fn prepare(
        &mut self,
        shaders: SkyboxShaders,
        render_context: &RenderContext,
        encoder: &mut CommandEncoder,
    ) {
        if !self.dirty {
            return;
        }
        {
            let shader = shaders.cubemap_shader.read();
            let bind_group = Self::create_src_dst_bind_group(
                render_context.device(),
                &shader,
                &self.texture,
                &self.cubemap,
            );
            self.prepare_step(
                &shader,
                encoder,
                &bind_group,
                Self::num_workgroups_xy(self.cubemap.descriptor.size.width),
                None,
            );
        }
        self.cubemap
            .generate_cubemap_mips(render_context, encoder, shaders.cubemap_mip_shader);
        {
            let shader = shaders.irradiance_cubemap_shader.read();
            let bind_group = Self::create_src_dst_bind_group(
                render_context.device(),
                &shader,
                &self.cubemap,
                &self.irradiance_cubemap,
            );
            self.prepare_step(
                &shader,
                encoder,
                &bind_group,
                Self::num_workgroups_xy(self.irradiance_cubemap.descriptor.size.width),
                None,
            );
        }
        {
            let shader = shaders.prefilter_cubemap_shader.read();
            let bind_group = Self::create_src_dst_array_bind_group(
                render_context.device(),
                &shader,
                &self.cubemap,
                &self.prefilter_cubemap,
                self.prefilter_cubemap.descriptor.mip_level_count,
            );
            self.prepare_step(
                &shader,
                encoder,
                &bind_group,
                Self::num_workgroups_xy(self.prefilter_cubemap.descriptor.size.width),
                Some(Self::NUM_ROUGHNESS_VALUES * 6),
            );
        }
        {
            let shader = shaders.brdf_shader.read();
            let bind_group =
                Self::create_dst_bind_group(render_context.device(), &shader, &self.brdf_map);
            self.prepare_step(
                &shader,
                encoder,
                &bind_group,
                Self::num_workgroups_xy(self.brdf_map.descriptor.size.width),
                Some(1),
            );
        }
        self.dirty = false;
        // self.prepare_step(
        //     shaders.cubemap_shader,
        //     render_state,
        //     encoder,
        //     Some(&self.texture),
        //     &self.cubemap,
        //     true,
        //     None,
        //     None,
        // );
        // self.cubemap.generate_mips(render_state, encoder);
        // self.prepare_step(
        //     shaders.irradiance_cubemap_shader,
        //     render_state,
        //     encoder,
        //     Some(&self.cubemap),
        //     &self.irradiance_cubemap,
        //     true,
        //     None,
        //     None,
        // );
        // for i in 0..Self::NUM_ROUGHNESS_VALUES {
        //     self.prepare_step(
        //         shaders.prefilter_cubemap_shader,
        //         render_state,
        //         encoder,
        //         Some(&self.cubemap),
        //         &self.prefilter_cubemap,
        //         true,
        //         Some(i as u32),
        //         Some(i..i + 1),
        //     );
        // }
        // self.prepare_step(
        //     shaders.brdf_shader,
        //     render_state,
        //     encoder,
        //     None,
        //     &self.brdf_map,
        //     false,
        //     None,
        //     None,
        // );
        // self.dirty = false;
    }
}
