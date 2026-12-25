//! The editor without a window. Remote commands edit the same session through
//! the same code as in the window, but no panel, prompt or thumbnail is drawn,
//! and a frame runs only while a command waits for one.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use calyx_engine::error::BoxedError;
use calyx_engine::remote::{remote_config_from_env, RemoteConfig, REMOTE_PORT_ENV};
use calyx_engine::render::RenderContext;
use calyx_engine::runtime::{
    headless_render_context, headless_view_size, HEADLESS_ENV, HEADLESS_STEP,
};
use calyx_engine::scene::SceneHud;
use calyx_engine::{profile_scope, profiler};
use calyx_project::Project;
use calyx_remote_protocol::RemoteHost;
use eframe::{egui, wgpu};

use crate::app_state::EditorAppState;
use crate::panel::show_hud;

/// How long the editor sleeps when no command waits for a frame.
const IDLE_SLEEP: Duration = Duration::from_millis(1);

/// Runs the editor on the project at `project_path` until a remote client
/// shuts it down.
pub(crate) fn run(project_path: PathBuf) -> Result<(), BoxedError> {
    log::info!(
        "Starting editor without a window for project {}",
        project_path.display()
    );
    let remote = remote_config_from_env(RemoteHost::HeadlessEditor, &project_path);
    let render_context = headless_render_context(&wgpu::Instance::default())?;
    profiler::gpu::install(render_context.device(), render_context.queue());
    let mut editor = HeadlessEditor::open(project_path, remote, Arc::new(render_context))?;
    while editor.turn() {}
    log::info!("A remote client shut the editor down");
    Ok(())
}

/// An editor that shows its views nowhere.
struct HeadlessEditor {
    state: Box<EditorAppState>,
    ctx: egui::Context,
    hud: SceneHud,
    /// The scene view and the game view, which each fill the frame, in egui
    /// points, one per pixel.
    view: egui::Rect,
    /// The frames run so far.
    frames: u64,
}

impl HeadlessEditor {
    /// Opens the project at `project_path` for clients of the server
    /// `remote` describes.
    fn open(
        project_path: PathBuf,
        remote: Option<RemoteConfig>,
        render_context: Arc<RenderContext>,
    ) -> Result<Self, BoxedError> {
        let remote = remote.ok_or_else(|| {
            format!(
                "{HEADLESS_ENV} needs {REMOTE_PORT_ENV} set to a port, or to 0 for a free one: \
                 only remote control drives a headless editor"
            )
        })?;
        let size = headless_view_size(Project::load(project_path.clone())?.window());
        let state = EditorAppState::open(render_context, project_path, size, Some(remote), true)?;
        Ok(Self::new(state, size))
    }

    /// Lays the scene view of `state` out at `width` x `height` pixels, in a
    /// first frame.
    fn new(mut state: Box<EditorAppState>, (width, height): (u32, u32)) -> Self {
        let size = egui::vec2(width as f32, height as f32);
        state.view.viewport_size = size;
        let mut editor = Self {
            state,
            ctx: egui::Context::default(),
            hud: SceneHud::default(),
            view: egui::Rect::from_min_size(egui::Pos2::ZERO, size),
            frames: 0,
        };
        editor.frame();
        editor
    }

    /// Loads a finished assembly build and runs the commands that arrived,
    /// then a frame if one of them waits for it. Returns `false` once the
    /// editor should end.
    fn turn(&mut self) -> bool {
        self.state.load_completed_build();
        self.state.remote_update_begin(&self.ctx);
        if self.state.shutdown_requested {
            return false;
        }
        if self.state.awaits_frames() {
            self.frame();
        } else {
            self.state.session.game.registries.assets().reload_assets();
            self.state.remote_update_between_frames();
            std::thread::sleep(IDLE_SLEEP);
        }
        true
    }

    fn frame(&mut self) {
        profiler::new_frame();
        profile_scope!("Editor update");
        self.frames += 1;
        let viewport = egui::ViewportInfo {
            inner_rect: Some(self.view),
            ..Default::default()
        };
        // egui's clock is the game's, so the HUD's timing repeats too.
        let mut raw = egui::RawInput {
            viewports: std::iter::once((egui::ViewportId::ROOT, viewport)).collect(),
            screen_rect: Some(self.view),
            time: Some(self.frames as f64 * HEADLESS_STEP),
            predicted_dt: HEADLESS_STEP as f32,
            ..Default::default()
        };
        self.state.remote_raw_input_hook(&mut raw);
        let Self { state, hud, .. } = self;
        // Nothing shows the output.
        let _ = self.ctx.run(raw, |ctx| {
            state.begin_frame(ctx);
            advance_time(state);
            show_views(state, hud, ctx);
            let simulated = state.update_game(ctx);
            state.end_frame(simulated);
        });
    }
}

/// Advances the time of the game, or of the particles previewed in the edit
/// scene, by one step. A paused game's time holds still.
fn advance_time(state: &mut EditorAppState) {
    let game = &mut state.session.game;
    if game.scenes.has_simulation_scene() && !game.scenes.is_simulating() {
        game.resources.time.hold();
    } else {
        game.resources.time.advance_by(HEADLESS_STEP);
    }
}

/// Lays the scene view and the game view out over the whole frame, whatever
/// the project's aspect ratio. Every pointer event is in the game view, which
/// takes them all. A paused game's HUD holds still, so it takes no input.
fn show_views(state: &mut EditorAppState, hud: &mut SceneHud, ctx: &egui::Context) {
    let panel = egui::CentralPanel::default().frame(egui::Frame::NONE);
    panel.show(ctx, |ui| {
        let (id, rect) = ui.allocate_space(ui.available_size());
        let view = ui.interact(rect, id, egui::Sense::click_and_drag());
        let game = &mut state.session.game;
        if game.scenes.is_simulating() {
            let input = game.resources.input.hud_input(ui.ctx(), true);
            show_hud(hud, game, ui.painter(), rect, input);
        }
        state.view.viewport_response = Some(view.clone());
        state.view.game_response = Some(view);
    });
}

#[cfg(test)]
pub(crate) mod tests;
