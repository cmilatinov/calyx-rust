use crate::render::RenderContext;
use crate::render::RenderTarget;
use egui_wgpu::wgpu;
use std::sync::Arc;

/// The textures one view renders its frame into, all at the view's size.
pub(super) struct SceneTargets {
    /// The post-processed scene color the view presents.
    pub(super) scene_texture: RenderTarget,
    /// The scene color the passes draw into, multisampled above one sample.
    pub(super) scene_texture_msaa: RenderTarget,
    /// The scene depth, at the scene color's sample count.
    pub(super) scene_depth_texture: RenderTarget,
    /// Single-sample resolve of `scene_texture_msaa`, the post-processing
    /// chain's input. `None` at one sample, where the scene target is
    /// single-sample and is the input itself.
    pub(super) hdr_resolved: Option<RenderTarget>,
    /// The object id of the object drawn at each pixel, which picking and
    /// the selection outline read.
    pub(super) scene_object_id_texture: RenderTarget,
    pub(super) scene_object_id_depth_texture: RenderTarget,
    /// At one sample, a copy of the scene depth taken right after the
    /// geometry pass, the G-buffer's depth before any forward draw, skybox or
    /// particle writes it. Kept only while the chain reads
    /// [`crate::render::postprocess::SceneInput::GBufferDepth`]; above one
    /// sample the G-buffer has a depth of its own.
    pub(super) gbuffer_depth_copy: Option<RenderTarget>,
}

impl SceneTargets {
    /// The targets of a `width` by `height` view drawn at `samples` samples.
    pub(super) fn new(
        render_context: Arc<RenderContext>,
        width: u32,
        height: u32,
        samples: u32,
    ) -> Self {
        let (
            scene_texture,
            scene_texture_msaa,
            scene_depth_texture,
            scene_object_id_texture,
            scene_object_id_depth_texture,
        ) = Self::create_textures(render_context.clone(), width, height, samples);
        Self {
            scene_texture,
            scene_texture_msaa,
            scene_depth_texture,
            hdr_resolved: Self::create_hdr_resolved(render_context, width, height, samples),
            scene_object_id_texture,
            scene_object_id_depth_texture,
            gbuffer_depth_copy: None,
        }
    }

    /// The pixel size of the targets.
    pub(super) fn size(&self) -> (u32, u32) {
        (
            self.scene_texture.descriptor.size.width,
            self.scene_texture.descriptor.size.height,
        )
    }

    fn create_textures(
        render_context: Arc<RenderContext>,
        width: u32,
        height: u32,
        samples: u32,
    ) -> (
        RenderTarget,
        RenderTarget,
        RenderTarget,
        RenderTarget,
        RenderTarget,
    ) {
        let scene_texture = RenderTarget::with_ui_texture(
            render_context.clone(),
            &wgpu::TextureDescriptor {
                label: Some("scene_texture"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::COPY_DST
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            &Default::default(),
        );
        let scene_texture_msaa = RenderTarget::new(
            render_context.clone(),
            &wgpu::TextureDescriptor {
                label: Some("scene_texture_msaa"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
        );
        let scene_depth_texture = RenderTarget::new(
            render_context.clone(),
            &wgpu::TextureDescriptor {
                label: Some("scene_depth_texture"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                // Post-processing passes that read depth bind it, and the
                // particle depth starts as a copy of it.
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            },
        );
        let scene_object_id_texture = RenderTarget::new(
            render_context.clone(),
            &wgpu::TextureDescriptor {
                label: Some("scene_object_id_texture"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R32Uint,
                usage: wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
        );
        let scene_object_id_depth_texture = RenderTarget::new(
            render_context.clone(),
            &wgpu::TextureDescriptor {
                label: Some("scene_object_id_depth_texture"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            },
        );
        (
            scene_texture,
            scene_texture_msaa,
            scene_depth_texture,
            scene_object_id_texture,
            scene_object_id_depth_texture,
        )
    }

    /// The single-sample resolve target of a `samples`-sample scene, or
    /// `None` at one sample, where the scene target is single-sample already.
    fn create_hdr_resolved(
        render_context: Arc<RenderContext>,
        width: u32,
        height: u32,
        samples: u32,
    ) -> Option<RenderTarget> {
        (samples > 1).then(|| {
            RenderTarget::new(
                render_context,
                &wgpu::TextureDescriptor {
                    label: Some("scene_hdr_resolved"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba16Float,
                    usage: wgpu::TextureUsages::COPY_SRC
                        | wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
            )
        })
    }

    /// `copy`, recreated when it is missing or no longer matches `depth`'s
    /// size: the single-sample texture the G-buffer's depth is copied into.
    pub(super) fn gbuffer_depth_copy<'a>(
        copy: &'a mut Option<RenderTarget>,
        render_context: &Arc<RenderContext>,
        depth: &RenderTarget,
    ) -> &'a RenderTarget {
        let size = depth.descriptor.size;
        if copy
            .as_ref()
            .is_none_or(|texture| texture.descriptor.size != size)
        {
            *copy = Some(RenderTarget::new(
                render_context.clone(),
                &wgpu::TextureDescriptor {
                    label: Some("gbuffer_depth_copy"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Depth32Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                },
            ));
        }
        copy.as_ref().expect("the copy was just created")
    }
}
