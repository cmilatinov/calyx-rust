//! The player without a window. Remote commands advance the game, every frame
//! by the same time step, so a script gives the same game states on every
//! run. A frame is drawn only for a screenshot.

use super::game::{PlayerGame, HEADLESS_STEP};
use super::remote::{allows_remote_control, PlayerRemote};
use super::startup::GameSource;
use super::{asset_files, window_pixels, WINDOW_ENV};
use crate::error::DynError;
use crate::plugin::PluginMain;
use crate::remote::REMOTE_PORT_ENV;
use crate::runtime::headless_render_context;
use crate::steam::Steam;
use calyx_project::package::BuildKind;
use calyx_project::Project;
use egui::{Context, Rect};
use egui_wgpu::wgpu;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::time::Duration;

/// Environment variable that, set to `1`, runs the player without a window.
/// Only remote commands advance its game, so it needs [`REMOTE_PORT_ENV`].
pub(super) const HEADLESS_ENV: &str = "CALYX_HEADLESS";

/// Whether `value`, the value of [`HEADLESS_ENV`], asks for a headless player.
pub(super) fn requested(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| !value.is_empty() && value != "0")
}

/// How long the player sleeps when no command waits for it.
const IDLE_SLEEP: Duration = Duration::from_millis(1);

/// Runs the project in `directory` until a remote client shuts it down or the
/// game quits. `package` is the kind of package it runs from. Steam and
/// gamepads are left out, as a script cannot repeat what they do.
pub(super) fn run(
    directory: PathBuf,
    plugin_main: PluginMain,
    package: Option<BuildKind>,
) -> Result<(), Box<DynError>> {
    check_remote_control(package, std::env::var_os(REMOTE_PORT_ENV).as_deref())?;
    let project = Project::load(directory)?;
    let files = asset_files(&project, package)?;
    let render_context = headless_render_context(&wgpu::Instance::default())?;
    let source = GameSource::new(&project, files, plugin_main)?;
    let game = source.load(render_context)?.start(Steam::default());
    let size = window_pixels(std::env::var_os(WINDOW_ENV).as_deref())
        .unwrap_or_else(|| project.window().size_or_default());
    // The server starts last, so a client that reaches it finds the game
    // ready.
    let project_directory = project.root_directory().to_path_buf();
    let remote = PlayerRemote::from_env(package, project_directory, true)
        .ok_or("nothing can advance the headless game: remote control did not start")?;
    log::info!("Running without a window; the game advances when a remote command asks for it");
    let mut player = HeadlessPlayer::new(PlayerGame::new(game, Some(remote)), size);
    while player.turn() {}
    Ok(())
}

/// Refuses to run a game that nothing could advance. `port` is the value of
/// [`REMOTE_PORT_ENV`].
fn check_remote_control(package: Option<BuildKind>, port: Option<&OsStr>) -> Result<(), String> {
    if port.is_none() {
        return Err(format!(
            "{HEADLESS_ENV} needs {REMOTE_PORT_ENV}: only remote control advances a headless game"
        ));
    }
    if !allows_remote_control(package) {
        return Err(format!(
            "a release package cannot run with {HEADLESS_ENV}: only remote control advances a \
             headless game, and a release package refuses it"
        ));
    }
    Ok(())
}

/// A game that shows its view nowhere.
pub(super) struct HeadlessPlayer {
    pub(super) game: PlayerGame,
    pub(super) ctx: Context,
    /// The game view in egui points, one per pixel.
    view: Rect,
    /// The frames the game has advanced.
    steps: u64,
}

impl HeadlessPlayer {
    /// Lays `game`, controlled by a headless [`PlayerRemote`], out at `width`
    /// x `height` pixels, without advancing it.
    pub fn new(game: PlayerGame, (width, height): (u32, u32)) -> Self {
        let mut player = Self {
            game,
            ctx: Context::default(),
            view: Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width as f32, height as f32)),
            steps: 0,
        };
        player.frame();
        player
    }

    /// Runs the commands that arrived, then a frame if one of them waits for
    /// it. Returns `false` once the player should end.
    pub fn turn(&mut self) -> bool {
        self.game.run_commands(&self.ctx);
        if self.game.quit_requested() {
            return false;
        }
        if self.game.is_paused() {
            self.game.finish_captures();
            std::thread::sleep(IDLE_SLEEP);
        } else {
            self.steps += 1;
            self.frame();
        }
        true
    }

    fn frame(&mut self) {
        // egui's clock is the game's, so the HUD's timing repeats too.
        let mut raw = egui::RawInput {
            screen_rect: Some(self.view),
            time: Some(self.steps as f64 * HEADLESS_STEP),
            predicted_dt: HEADLESS_STEP as f32,
            ..Default::default()
        };
        self.game.inject_input(&mut raw);
        let ctx = self.ctx.clone();
        // Nothing shows the output; a screenshot paints the HUD itself.
        let _ = ctx.run(raw, |ctx| {
            self.game.update(ctx, egui::TextureId::default());
        });
    }
}

#[cfg(test)]
mod tests;
