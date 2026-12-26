//! How the editor's window presents frames.
//!
//! With vertical sync the editor waits for the display, and the waits are
//! uneven: frames start 5 ms and 15 ms apart in turn, which makes camera
//! movement judder. With mailbox the display takes the newest finished frame
//! and the editor never waits. Some graphics drivers do not have it, and
//! configuring the window for a mode the driver lacks is a fatal wgpu error.
//! eframe takes the mode before the window exists, and only the window can
//! tell which modes there are. So the first start asks for mailbox and stops
//! while it picks the GPU when that GPU does not have it.

use std::sync::Arc;

use calyx_engine::runtime::wgpu_configuration;
use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup};
use eframe::wgpu::{Adapter, DeviceType, PresentMode, Surface};

/// Starts the editor with mailbox presentation, or with vertical sync when the
/// first start ended before `app` was taken, as it does without mailbox.
///
/// `start` opens the window with the configuration it gets, and takes `app`
/// when the window is up.
pub(crate) fn start_with_mailbox<T>(
    app: T,
    mut start: impl FnMut(WgpuConfiguration, &mut Option<T>) -> eframe::Result<()>,
) -> eframe::Result<()> {
    let mut app = Some(app);
    let result = start(mailbox_configuration(), &mut app);
    match result {
        Err(error) if app.is_some() => {
            log::info!("Starting with vertical sync: {error}");
            start(wgpu_configuration(), &mut app)
        }
        result => result,
    }
}

fn mailbox_configuration() -> WgpuConfiguration {
    let mut configuration = wgpu_configuration();
    configuration.present_mode = PresentMode::Mailbox;
    if let WgpuSetup::CreateNew(setup) = &mut configuration.wgpu_setup {
        setup.native_adapter_selector = Some(Arc::new(adapter_with_mailbox));
    }
    configuration
}

/// The adapter wgpu itself would pick for high performance, or an error when
/// it cannot present to `surface` with mailbox.
fn adapter_with_mailbox(
    adapters: &[Adapter],
    surface: Option<&Surface<'_>>,
) -> Result<Adapter, String> {
    let surface = surface.ok_or("there is no window to present to")?;
    let adapter = adapters
        .iter()
        .filter(|adapter| adapter.is_surface_supported(surface))
        .min_by_key(|adapter| performance_order(adapter.get_info().device_type))
        .ok_or("no GPU can present to the window")?;
    let modes = surface.get_capabilities(adapter).present_modes;
    if !modes.contains(&PresentMode::Mailbox) {
        let name = adapter.get_info().name;
        return Err(format!(
            "{name} has no mailbox presentation, only {modes:?}"
        ));
    }
    Ok(adapter.clone())
}

/// The order wgpu tries GPUs in for `PowerPreference::HighPerformance`.
fn performance_order(device_type: DeviceType) -> u8 {
    match device_type {
        DeviceType::DiscreteGpu => 0,
        DeviceType::IntegratedGpu => 1,
        DeviceType::Other => 2,
        DeviceType::VirtualGpu => 3,
        DeviceType::Cpu => 4,
    }
}

#[cfg(test)]
mod tests;
