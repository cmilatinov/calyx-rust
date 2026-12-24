//! Game runtime setup shared by the standalone player and the editor: the
//! GPU device both open and per-frame bookkeeping. Both read the project's
//! runtime settings through [`calyx_project::Project`]. [`run_player`] hosts
//! a linked project in the standalone player.

mod console;
mod host_command;
mod icon;
mod player;

pub use host_command::{HostCommand, HostCommands};
pub use icon::{
    calyx_icon, decode_icon, player_icon, set_window_icons, CALYX_ICON_PNG, CALYX_ICON_SIZE,
};
pub use player::run_player;

use std::sync::Arc;

use egui_wgpu::{wgpu, SurfaceErrorAction, WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};

use crate::core::Time;
use crate::render::RenderContext;

/// Name of the [`Time`] timer that [`FrameCounter`] measures seconds with.
const FPS_TIMER: &str = "fps";

/// Describes the GPU device the player and the editor both request: the
/// shared features and limits, plus the optional features `adapter` has.
pub fn device_descriptor(adapter: &wgpu::Adapter) -> wgpu::DeviceDescriptor<'static> {
    let mut descriptor = shared_device_descriptor();
    descriptor.required_features |= OPTIONAL_FEATURES & adapter.features();
    descriptor
}

/// Features used when the adapter has them, with a fallback otherwise:
/// `DEPTH_CLIP_CONTROL` lets the shadow cascades clamp casters past their
/// near plane instead of clipping them, and the timestamp queries give the
/// profiler GPU timings per pass (see [`crate::profiler::gpu`]), which it
/// reports as unavailable without them.
const OPTIONAL_FEATURES: wgpu::Features = wgpu::Features::DEPTH_CLIP_CONTROL
    .union(wgpu::Features::TIMESTAMP_QUERY)
    .union(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS)
    .union(wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES);

fn shared_device_descriptor() -> wgpu::DeviceDescriptor<'static> {
    wgpu::DeviceDescriptor {
        required_features: wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
            | wgpu::Features::POLYGON_MODE_LINE
            | wgpu::Features::CLEAR_TEXTURE
            | wgpu::Features::FLOAT32_FILTERABLE
            | wgpu::Features::DEPTH32FLOAT_STENCIL8
            | wgpu::Features::BUFFER_BINDING_ARRAY
            | wgpu::Features::TEXTURE_BINDING_ARRAY
            | wgpu::Features::STORAGE_RESOURCE_BINDING_ARRAY
            | wgpu::Features::UNIFORM_BUFFER_AND_STORAGE_TEXTURE_ARRAY_NON_UNIFORM_INDEXING,
        required_limits: wgpu::Limits {
            max_storage_textures_per_shader_stage: 5,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Returns the eframe wgpu configuration that opens [`device_descriptor`] on a
/// high-performance adapter and skips frames on surface errors.
pub fn wgpu_configuration() -> WgpuConfiguration {
    WgpuConfiguration {
        present_mode: Default::default(),
        desired_maximum_frame_latency: None,
        on_surface_error: Arc::new(|_| SurfaceErrorAction::SkipFrame),
        wgpu_setup: WgpuSetup::CreateNew(WgpuSetupCreateNew {
            instance_descriptor: Default::default(),
            power_preference: wgpu::PowerPreference::HighPerformance,
            native_adapter_selector: None,
            device_descriptor: Arc::new(device_descriptor),
            trace_path: None,
        }),
    }
}

/// Opens the device a window would use, on an adapter of `instance`, for a
/// host without a window. The error says what the machine lacks.
fn headless_render_context(instance: &wgpu::Instance) -> Result<RenderContext, String> {
    let options = wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    };
    let adapter = pollster::block_on(instance.request_adapter(&options))
        .ok_or("no usable GPU: this machine has no graphics adapter the engine can use")?;
    let name = adapter.get_info().name;
    let (device, queue) =
        pollster::block_on(adapter.request_device(&device_descriptor(&adapter), None))
            .map_err(|error| format!("no usable GPU: {name} cannot run the engine: {error}"))?;
    log::info!("Rendering without a window on {name}");
    Ok(RenderContext::headless(Arc::new(device), Arc::new(queue)))
}

/// Returns the window's inner size in physical pixels, used to size render
/// targets before the first frame lays out. It is `(0, 0)` while the size is
/// unknown.
pub fn initial_render_size(ctx: &egui::Context) -> (u32, u32) {
    let Some(window_size) = ctx.input(|input| input.viewport().inner_rect) else {
        return (0, 0);
    };
    physical_size(window_size.size(), ctx.pixels_per_point())
}

fn physical_size(size: egui::Vec2, pixels_per_point: f32) -> (u32, u32) {
    (
        (size.x * pixels_per_point) as u32,
        (size.y * pixels_per_point) as u32,
    )
}

/// Counts presented frames and reports how many were drawn over the last
/// whole second.
#[derive(Clone, Debug, Default)]
pub struct FrameCounter {
    frames: usize,
    fps: usize,
}

impl FrameCounter {
    /// Records one frame, measuring the second with the runtime's clock.
    pub fn tick(&mut self, time: &Time) {
        if self.record_frame(time.timer(FPS_TIMER)) {
            time.reset_timer(FPS_TIMER);
        }
    }

    /// Records one frame `elapsed` seconds into the current second. Returns
    /// true when that second is over and its timer should restart.
    fn record_frame(&mut self, elapsed: f32) -> bool {
        self.frames += 1;
        if elapsed < 1.0 {
            return false;
        }
        self.fps = self.frames;
        self.frames = 0;
        true
    }

    /// Returns the frame count of the last whole second, or 0 before one has
    /// passed.
    pub fn fps(&self) -> usize {
        self.fps
    }
}

#[cfg(test)]
mod tests;
