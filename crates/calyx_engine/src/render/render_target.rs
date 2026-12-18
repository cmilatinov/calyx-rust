use egui_wgpu::wgpu;
use std::sync::Arc;

use crate::render::RenderContext;

/// A texture the renderer allocates to draw into or to hold an intermediate image: an
/// attachment, a resolve or copy target, or a post-processing image. Unlike a
/// [`crate::assets::texture::Texture`] it is never loaded from a file, and it is the only kind
/// of texture an egui image can show.
pub struct RenderTarget {
    render_context: Arc<RenderContext>,
    /// Backing wgpu texture.
    pub texture: wgpu::Texture,
    /// The view the target is drawn into and sampled through.
    pub view: wgpu::TextureView,
    /// A linear, edge-clamped sampler for passes that sample the target.
    pub sampler: wgpu::Sampler,
    /// The egui handle that shows the target in the UI, for a target made with
    /// [`RenderTarget::with_ui_handle`].
    pub handle: Option<egui::TextureHandle>,
    /// The target's descriptor, without its label.
    pub descriptor: wgpu::TextureDescriptor<'static>,
}

impl RenderTarget {
    /// Creates a target from `descriptor`, viewed as a whole.
    pub fn new(render_context: Arc<RenderContext>, descriptor: &wgpu::TextureDescriptor) -> Self {
        Self::create(render_context, descriptor, &Default::default(), false)
    }

    /// Creates a target from `descriptor`, viewed through `view_descriptor`, with an egui handle
    /// for that view so the UI can show it. A headless context makes no handle.
    pub fn with_ui_handle(
        render_context: Arc<RenderContext>,
        descriptor: &wgpu::TextureDescriptor,
        view_descriptor: &wgpu::TextureViewDescriptor,
    ) -> Self {
        Self::create(render_context, descriptor, view_descriptor, true)
    }

    fn create(
        render_context: Arc<RenderContext>,
        descriptor: &wgpu::TextureDescriptor,
        view_descriptor: &wgpu::TextureViewDescriptor,
        create_handle: bool,
    ) -> Self {
        let device = render_context.device();
        let texture = device.create_texture(descriptor);
        let view = texture.create_view(view_descriptor);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: descriptor.label,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let handle = (create_handle && !render_context.is_headless()).then(|| {
            let texture_id = render_context.renderer().write().register_native_texture(
                device,
                &view,
                wgpu::FilterMode::Linear,
            );
            egui::TextureHandle::new(render_context.texture_manager(), texture_id)
        });
        Self {
            texture,
            view,
            sampler,
            handle,
            descriptor: wgpu::TextureDescriptor {
                label: None,
                size: descriptor.size,
                mip_level_count: descriptor.mip_level_count,
                sample_count: descriptor.sample_count,
                dimension: descriptor.dimension,
                format: descriptor.format,
                usage: descriptor.usage,
                view_formats: &[],
            },
            render_context,
        }
    }
}

impl Drop for RenderTarget {
    fn drop(&mut self) {
        if let Some(handle) = &self.handle {
            self.render_context
                .renderer()
                .write()
                .free_texture(&handle.id());
        }
    }
}
