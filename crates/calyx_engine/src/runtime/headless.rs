//! What the hosts without a window share, the headless player and the
//! headless editor: when they are asked for, the GPU they open, how large
//! their view is and how far a frame advances the game.

use std::ffi::OsStr;
use std::sync::Arc;

use calyx_project::WindowSettings;
use egui_wgpu::wgpu;

use super::device_descriptor;
use super::player::{window_pixels, WINDOW_ENV};
use crate::render::RenderContext;

/// Environment variable that, set to `1`, runs the player or the editor
/// without a window. Only remote control drives it then, so it needs
/// [`REMOTE_PORT_ENV`](crate::remote::REMOTE_PORT_ENV).
pub const HEADLESS_ENV: &str = "CALYX_HEADLESS";

/// The time every frame of a headless host advances the game by, in seconds.
pub const HEADLESS_STEP: f64 = 1.0 / 60.0;

/// Whether [`HEADLESS_ENV`] asks this process to run without a window.
pub fn headless_requested() -> bool {
    requested(std::env::var_os(HEADLESS_ENV).as_deref())
}

fn requested(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| !value.is_empty() && value != "0")
}

/// The size in pixels of a headless host's view: the one `CALYX_WINDOW`
/// names, or else that of the project's `window`.
pub fn headless_view_size(window: &WindowSettings) -> (u32, u32) {
    window_pixels(std::env::var_os(WINDOW_ENV).as_deref())
        .unwrap_or_else(|| window.size_or_default())
}

/// Opens the device a window would use, on an adapter of `instance`, for a
/// host without a window. The error says what the machine lacks.
pub fn headless_render_context(instance: &wgpu::Instance) -> Result<RenderContext, String> {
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

#[cfg(test)]
mod tests;
