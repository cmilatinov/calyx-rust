use std::path::PathBuf;

use calyx_editor::EditorApp;
use calyx_engine::logging::{DefaultLogger, Log};
use calyx_engine::runtime::{calyx_icon, set_window_icons, wgpu_configuration};
use eframe::{egui, NativeOptions};
#[cfg(unix)]
#[cfg(feature = "wayland")]
use winit::platform::wayland::EventLoopBuilderExtWayland;
#[cfg(windows)]
use winit::platform::windows::EventLoopBuilderExtWindows;
#[cfg(unix)]
#[cfg(feature = "x11")]
use winit::platform::x11::EventLoopBuilderExtX11;

/// Opens the editor on the project directory given as the only argument.
fn main() -> eframe::Result<()> {
    let log = Log::new(
        DefaultLogger::builder()
            .app_vendor("Calyx")
            .app_name("Editor")
            .build(),
    );
    let args: Vec<String> = std::env::args().collect();
    let Some(project_path) = args.get(1).cloned().map(PathBuf::from) else {
        log::error!("Expected 2 arguments, got {}", args.len());
        std::process::exit(1);
    };

    let icon = calyx_icon();
    let options = NativeOptions {
        viewport: egui::ViewportBuilder {
            inner_size: Some(egui::vec2(1600.0, 900.0)),
            min_inner_size: Some(egui::vec2(1600.0, 900.0)),
            decorations: Some(true),
            ..Default::default()
        }
        .with_icon(icon.clone()),
        persist_window: true,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: wgpu_configuration(),
        event_loop_builder: Some(Box::new(|builder| {
            builder.with_any_thread(true);
        })),
        ..Default::default()
    };
    eframe::run_native(
        "Calyx",
        options,
        Box::new(move |cc| {
            set_window_icons(cc, &icon);
            Ok(Box::new(EditorApp::new(cc, project_path, log)?))
        }),
    )
}
