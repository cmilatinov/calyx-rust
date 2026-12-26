//! Starting the editor: the `calyx_editor` binary and a project's own editor
//! binary both start here.
//!
//! A project outside this workspace runs the editor from a binary in its own
//! workspace, so the editor and the project assembly link one engine build
//! (see `docs/design/project/project-assembly.md`). That binary's `main` is
//! `calyx_editor::run_from_args()`.

use std::path::PathBuf;
use std::process::ExitCode;

use calyx_engine::logging::{DefaultLogger, Log};
use calyx_engine::runtime::{calyx_icon, headless_requested, set_window_icons, wgpu_configuration};
use eframe::egui_wgpu::WgpuConfiguration;
use eframe::{egui, wgpu, NativeOptions};
#[cfg(unix)]
#[cfg(feature = "wayland")]
use winit::platform::wayland::EventLoopBuilderExtWayland;
#[cfg(windows)]
use winit::platform::windows::EventLoopBuilderExtWindows;
#[cfg(unix)]
#[cfg(feature = "x11")]
use winit::platform::x11::EventLoopBuilderExtX11;

use crate::options::{OptionsFile, VSYNC_OFF_OPTION};
use crate::{headless, EditorApp};

/// Opens the editor on the project directory given as the process's only
/// argument, and returns the exit code for `main`. With `CALYX_HEADLESS` set
/// it opens no window, and remote control drives it.
pub fn run_from_args() -> ExitCode {
    let log = editor_log();
    let args: Vec<String> = std::env::args().collect();
    let Some(project_path) = args.get(1).cloned().map(PathBuf::from) else {
        log::error!("Expected 2 arguments, got {}", args.len());
        return ExitCode::FAILURE;
    };
    match run_with_log(project_path, log) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error!("The editor stopped with an error: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Opens the editor on the project at `project_path` and runs it until its
/// window closes or, with `CALYX_HEADLESS` set, a remote client shuts it down.
///
/// Installs the editor's logger, so call it once per process.
pub fn run(project_path: impl Into<PathBuf>) -> eframe::Result<()> {
    run_with_log(project_path.into(), editor_log())
}

fn editor_log() -> Log<DefaultLogger> {
    Log::new(
        DefaultLogger::builder()
            .app_vendor("Calyx")
            .app_name("Editor")
            .build(),
    )
}

fn run_with_log(project_path: PathBuf, log: Log<DefaultLogger>) -> eframe::Result<()> {
    if headless_requested() {
        return headless::run(project_path).map_err(eframe::Error::AppCreation);
    }
    let icon = calyx_icon();
    let mut saved = OptionsFile::open(eframe::storage_dir(crate::APP_ID));
    let vsync_off = saved.read(VSYNC_OFF_OPTION, None);
    let options = NativeOptions {
        viewport: egui::ViewportBuilder {
            inner_size: Some(egui::vec2(1600.0, 900.0)),
            min_inner_size: Some(egui::vec2(1600.0, 900.0)),
            decorations: Some(true),
            ..Default::default()
        }
        .with_icon(icon.clone()),
        // `options::WindowPlace` keeps another editor's newer place in what this writes.
        persist_window: true,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: window_configuration(vsync_off),
        event_loop_builder: Some(Box::new(|builder| {
            builder.with_any_thread(true);
        })),
        ..Default::default()
    };
    eframe::run_native(
        crate::APP_ID,
        options,
        Box::new(move |cc| {
            set_window_icons(cc, &icon);
            Ok(Box::new(EditorApp::new(cc, project_path, log)?))
        }),
    )
}

/// How the editor's window presents frames: waiting for vertical sync, unless
/// the user turned it off.
fn window_configuration(vsync_off: bool) -> WgpuConfiguration {
    let mut configuration = wgpu_configuration();
    if vsync_off {
        configuration.present_mode = wgpu::PresentMode::AutoNoVsync;
    }
    configuration
}

#[cfg(test)]
mod tests;
