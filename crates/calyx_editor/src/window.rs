//! The editor's window: the frame around the panels, what lies over it, and the actions
//! they ask for.

use calyx_engine::ui::{
    column, container, stack, Element, PointerEvents, Theme, UiContext, UiFrame, UiLength,
};
use egui::{Event, TextEdit};

use self::prompts::Prompts;
use self::top_bar::TopBar;
use crate::actions::{EditorAction, SettingsPage};
use crate::asset_open::SceneOpenTarget;
use crate::file_dialog::FileDialog;
use crate::package_dialog::PackageDialog;
use crate::prefab_mode::{self, PrefabPromptOutcome};
use crate::project_settings::ProjectSettingsWindow;
use crate::session::EditorSession;
use crate::ui::theme::hairline;
use crate::ui::{element_rect, Screen, WindowHost};
use crate::EditorAppState;

mod prompts;
mod top_bar;

/// The id of the space under the bar, where egui draws the panels.
const PANELS: &str = "window/panels";

/// The window's host and the screens in it.
pub(crate) struct EditorWindow {
    host: WindowHost,
    screens: Screens,
    project_settings: Option<ProjectSettingsWindow>,
    package_dialog: PackageDialog,
}

/// The parts of the window that the UI library draws.
#[derive(Default)]
struct Screens {
    top_bar: TopBar,
    prompts: Prompts,
}

impl Screen for Screens {
    fn build(&self, ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element {
        let panels = container()
            .id(PANELS)
            .pointer_events(PointerEvents::None)
            .width(UiLength::Fill)
            .height(UiLength::Fill);
        let frame = column()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .children([
                self.top_bar.build(ui, theme, state),
                hairline(theme),
                panels,
            ]);
        stack()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .background(theme.colors.surface.color)
            .children([frame, self.prompts.build(ui, theme, state)])
    }

    fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        self.top_bar.update(frame, state);
        self.prompts.update(frame, state);
    }
}

impl EditorWindow {
    /// The window of `session`, with what `storage` holds of the last time.
    pub(crate) fn new(storage: Option<&dyn eframe::Storage>, session: &EditorSession) -> Self {
        Self {
            host: WindowHost::default(),
            screens: Screens::default(),
            project_settings: None,
            package_dialog: PackageDialog::new(storage, session.project.current_project()),
        }
    }

    /// Writes into `storage` what the editor remembers for the next time.
    pub(crate) fn store_options(&self, storage: &mut dyn eframe::Storage) {
        self.package_dialog.store_options(storage);
    }

    fn open_settings(&mut self, state: &EditorAppState, page: SettingsPage) {
        let project = state.session.project.current_project();
        let opened = if page == SettingsPage::Package {
            self.package_dialog.open(project)
        } else {
            ProjectSettingsWindow::open(project).map(|window| self.project_settings = Some(window))
        };
        if let Err(error) = opened {
            log::error!("Failed to open the project settings: {error}");
        }
    }

    fn show_settings(&mut self, ctx: &egui::Context, state: &mut EditorAppState) {
        let project = state.session.project.current_project();
        if let Some(window) = &mut self.project_settings {
            if !window.show(ctx, project) {
                self.project_settings = None;
            }
        }
        self.package_dialog.show(ctx, &mut state.session);
    }

    /// Draws the window's frame and what lies over it, and returns the space for egui's
    /// panels. [`Self::end_frame`] ends what this begins.
    pub(crate) fn show(
        &mut self,
        ctx: &egui::Context,
        state: &mut EditorAppState,
        fps: usize,
    ) -> egui::Rect {
        prefab_mode::intercept_close_with_unsaved_prefab(ctx, &mut state.session);
        self.screens.top_bar.fps = fps;
        let frame = self.host.show(ctx, &mut self.screens, state);
        let panels = element_rect(&frame, PANELS).unwrap_or(egui::Rect::NOTHING);
        self.host.panels = vec![panels];
        panels
    }

    /// Runs the shortcut pressed in this frame and the actions the screens asked for. Call
    /// it after the panels are drawn, which can ask too and take the keys first.
    pub(crate) fn run_actions(&mut self, ctx: &egui::Context, state: &mut EditorAppState) {
        self.show_settings(ctx, state);
        for action in std::mem::take(&mut state.requested_actions) {
            self.run(ctx, state, action);
        }
        if self.host.is_covered() || is_typing(ctx, state) {
            return;
        }
        if let Some(action) = take_shortcut(ctx) {
            self.run(ctx, state, action);
        }
    }

    /// Ends the frame of the window, after everything that reads egui's input.
    pub(crate) fn end_frame(&mut self, ctx: &egui::Context) {
        self.host.end(ctx);
    }

    /// Runs `action`, or says why it cannot run now.
    fn run(&mut self, ctx: &egui::Context, state: &mut EditorAppState, action: EditorAction) {
        if let Some(reason) = action.unavailable_reason(state) {
            log::warn!("Cannot run \"{}\": {reason}", action.label());
            self.screens.top_bar.notice(reason);
            return;
        }
        let pick_file = state.pick_file;
        let pick_save_file = || pick_file(FileDialog::SaveScene);
        let session = &mut state.session;
        match action {
            EditorAction::NewScene => session.new_scene_from_default(),
            EditorAction::OpenScene => {
                if let Some(file) = pick_file(FileDialog::OpenScene) {
                    session.request_scene_open(SceneOpenTarget::File(file));
                }
            }
            EditorAction::Save => {
                // A failed save is logged where it fails.
                let _ = session.save_open(pick_save_file);
            }
            EditorAction::SaveSceneAs => {
                if let Some(file) = pick_save_file() {
                    let _ = session.save_current_scene(file);
                }
            }
            EditorAction::UpdatePrefabInstances => {
                if let Err(error) = session.update_prefab_instances(None) {
                    log::error!("{error}");
                }
            }
            EditorAction::ClosePrefab => session.request_prefab_close(),
            EditorAction::Undo => session.undo_scene_edit(),
            EditorAction::Redo => session.redo_scene_edit(),
            EditorAction::Play => match state.start_simulation() {
                Ok(()) => log_simulation(state, "started"),
                Err(error) => log::error!("{error}"),
            },
            EditorAction::Pause => {
                log_simulation(state, "paused");
                state.session.game.scenes.pause_simulation();
            }
            EditorAction::Stop => {
                log_simulation(state, "stopped");
                state.session.game.scenes.stop_simulation();
            }
            EditorAction::BuildAssemblies => {
                log::info!("Queued project assembly build");
                session.project.build_assemblies();
            }
            EditorAction::RebuildThumbnails => {
                state.thumbnails.invalidate_cache();
                log::info!("Queued thumbnail cache invalidation");
            }
            EditorAction::OpenSettings(page) => self.open_settings(state, page),
            EditorAction::SearchCommands => self.screens.top_bar.search_commands(),
            EditorAction::ShowPanel(panel) => session.focus_panel(panel),
            EditorAction::AnswerScenePrompt(answer) => {
                session.answer_scene_prompt(answer, pick_save_file);
            }
            EditorAction::AnswerPrefabPrompt(answer) => {
                if session.answer_prefab_prompt(answer) == PrefabPromptOutcome::Quit {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            EditorAction::AnswerRecoveryPrompt(answer) => {
                session
                    .document
                    .answer_recovery_prompt(answer, &mut session.game);
            }
            EditorAction::OpenFolder(folder) => {
                if let Err(error) = open::that_detached(&folder) {
                    log::error!("Failed to open {}: {error}", folder.display());
                }
            }
            EditorAction::CopyText(text) => ctx.copy_text(text),
        }
    }
}

/// Whether the keys of the frame go to a text field or the game, and are no shortcuts.
fn is_typing(ctx: &egui::Context, state: &EditorAppState) -> bool {
    let focused = ctx.memory(|memory| memory.focused());
    let in_egui_field = focused.is_some_and(|id| TextEdit::load_state(ctx, id).is_some());
    in_egui_field || state.view.typing_in_ui || state.session.cursor_grabbed
}

/// The action of the shortcut pressed in this frame, whose key nothing else gets.
fn take_shortcut(ctx: &egui::Context) -> Option<EditorAction> {
    ctx.input_mut(|input| {
        let mut events = input.events.iter().enumerate();
        let (index, action) = events.find_map(|(index, event)| match event {
            Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } => Some((index, EditorAction::of_shortcut(*modifiers, *key, *repeat)?)),
            _ => None,
        })?;
        input.events.remove(index);
        Some(action)
    })
}

fn log_simulation(state: &EditorAppState, did: &str) {
    let objects = state.session.game.scenes.simulation_scene().objects();
    log::info!("User {did} scene simulation; objects={}", objects.count());
}

#[cfg(test)]
mod tests;
