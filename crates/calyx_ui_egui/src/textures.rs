use std::sync::Arc;

use egui::epaint;
use egui_wgpu::wgpu;

/// Registers texture views with the egui renderer that paints a UI, and
/// frees them.
pub trait UiTextureBackend: Send + Sync {
    /// Registers `view`, an `Rgba8UnormSrgb` view, and returns the egui id
    /// that paints it.
    fn register(&mut self, device: &wgpu::Device, view: &wgpu::TextureView) -> egui::TextureId;
    /// Frees a texture [`UiTextureBackend::register`] returned.
    fn free(&mut self, id: egui::TextureId);
}

/// The egui-wgpu renderer of the window or offscreen pass that paints the UI.
pub struct RendererTextures(pub Arc<epaint::mutex::RwLock<egui_wgpu::Renderer>>);

impl UiTextureBackend for RendererTextures {
    fn register(&mut self, device: &wgpu::Device, view: &wgpu::TextureView) -> egui::TextureId {
        self.0.write().register_native_texture_with_sampler_options(
            device,
            view,
            wgpu::SamplerDescriptor {
                label: Some("hud_image"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            },
        )
    }

    fn free(&mut self, id: egui::TextureId) {
        self.0.write().free_texture(&id);
    }
}
