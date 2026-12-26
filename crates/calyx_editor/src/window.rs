//! The editor's window: the frame around the panels, what lies over it, and the actions
//! they ask for.

use std::path::PathBuf;

use calyx_engine::ui::{
    column, stack, Element, FocusRequest, Theme, UiContext, UiFrame, UiImage, UiInput, UiLength,
    UiSize,
};
use egui::Event;

use self::prompts::Prompts;
use self::settings::Settings;
use self::top_bar::TopBar;
use crate::actions::{EditorAction, SettingsAnswer};
use crate::asset_open::{SceneOpenTarget, SceneSwitchAnswer};
use crate::dock::layouts::LayoutFile;
use crate::dock::{self, view::Mark};
use crate::file_dialog::FileDialog;
use crate::options::OptionsFile;
use crate::panel::{create_profile, save_as_prefab, Panels};
use crate::prefab_mode::{self, PrefabPromptOutcome};
use crate::reflect_ui::assets::shader_inspector::ShaderInspector;
use crate::session::EditorSession;
use crate::ui::theme::{hairline, theme};
use crate::ui::{to_egui_rect, Held, Screen, WindowHost};
use crate::EditorAppState;

mod prompts;
mod settings;
mod top_bar;

/// The window's host and the screens in it.
pub(crate) struct EditorWindow {
    host: WindowHost,
    screens: Screens,
}

/// The parts of the window.
struct Screens {
    top_bar: TopBar,
    settings: Settings,
    prompts: Prompts,
    panels: Panels,
    /// What the dock marks over the panels.
    mark: Option<Mark>,
}

impl Screen for Screens {
    fn prepare(&mut self, input: &mut UiInput, held: Held, state: &mut EditorAppState) {
        self.panels.prepare(input, held, state);
    }

    fn build(&self, ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element {
        let dock = dock::view::build(theme, state.view.layouts.dock(), |panel| {
            self.panels.build(panel, ui, theme, state)
        });
        let frame = column()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .children([self.top_bar.build(ui, theme, state), hairline(theme), dock]);
        stack()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .background(theme.colors.surface.color)
            .children([
                frame,
                self.settings.build(ui, theme, state),
                self.prompts.build(ui, theme, state),
            ])
    }

    fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        self.top_bar.update(frame, state);
        self.settings.update(frame, state);
        self.prompts.update(frame, state);
        self.panels.update(frame, state);
        self.mark = dock::view::update(frame, &mut state.view.layouts);
    }

    fn image(&mut self, key: &str, state: &mut EditorAppState) -> Option<UiImage> {
        self.panels.image(key, state)
    }

    fn take_focus_request(&mut self) -> Option<FocusRequest> {
        let request = self.top_bar.take_focus_request();
        let request = request.or_else(|| self.settings.take_focus_request());
        request.or_else(|| self.panels.take_focus_request())
    }
}

impl EditorWindow {
    /// The window of `session`, with the `options` of the last time. See
    /// [`OptionsFile::read`] for `storage`.
    pub(crate) fn new(
        options: &mut OptionsFile,
        storage: Option<&dyn eframe::Storage>,
        session: &EditorSession,
        panels: Panels,
    ) -> Self {
        Self {
            host: WindowHost::default(),
            screens: Screens {
                top_bar: TopBar::default(),
                settings: Settings::new(options, storage, session),
                prompts: Prompts,
                panels,
                mark: None,
            },
        }
    }

    /// Writes into `options` what the editor remembers for the next time.
    pub(crate) fn store_options(&self, options: &mut OptionsFile) {
        self.screens.settings.store_options(options);
    }

    /// Writes the layouts of `state` into `file`.
    pub(crate) fn store_layouts(&mut self, file: &mut LayoutFile, state: &mut EditorAppState) {
        let renamed = file.store(&mut state.view.layouts);
        self.screens.top_bar.layout.follow(&renamed);
    }

    /// Writes the edits that are not written yet, before the editor closes.
    pub(crate) fn save_edits(&mut self, state: &EditorAppState) {
        self.screens.panels.save_edits(state);
    }

    /// Draws the window: its frame, the panels in it and what lies over them.
    /// [`Self::end_frame`] ends what this begins.
    pub(crate) fn show(&mut self, ctx: &egui::Context, state: &mut EditorAppState, fps: usize) {
        prefab_mode::intercept_close_with_unsaved_prefab(ctx, &mut state.session);
        if let Some(panel) = state.session.take_focus_request() {
            state.view.layouts.show(panel);
        }
        self.screens.top_bar.fps = fps;
        let window = ctx.screen_rect();
        self.screens.settings.window = UiSize::new(window.width(), window.height());
        let grips = {
            let dock = state.view.layouts.dock().clone();
            let frame = self.host.show(ctx, &mut self.screens, state);
            self.host.views = self.screens.panels.show_views(ctx, &frame, state);
            dock::view::grips(&frame, &dock)
        };
        self.host.grips = grips.into_iter().map(to_egui_rect).collect();
        if let Some(mark) = &self.screens.mark {
            mark.paint(&ctx.layer_painter(egui::LayerId::background()), &theme());
        }
    }

    /// Runs the shortcut pressed in this frame and the actions the screens asked for. Call
    /// it after the panels are drawn, which can ask too and take the keys first.
    pub(crate) fn run_actions(&mut self, ctx: &egui::Context, state: &mut EditorAppState) {
        for action in std::mem::take(&mut state.requested_actions) {
            self.run(ctx, state, action);
        }
        if let Some((dialog, file)) = state.picked_file() {
            self.use_file(state, dialog, file);
        }
        if self.host.is_covered() || is_typing(state) {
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
        let session = &mut state.session;
        let needs_file = session.needs_file();
        match action {
            EditorAction::NewScene => {
                session.request_scene_open(SceneOpenTarget::New);
            }
            EditorAction::OpenScene => state.ask_for_file(FileDialog::OpenScene),
            EditorAction::Save if needs_file => state.ask_for_file(FileDialog::SaveScene),
            EditorAction::Save => {
                // A failed save is logged where it fails.
                let _ = session.save_open(None);
            }
            EditorAction::SaveSceneAs => state.ask_for_file(FileDialog::SaveScene),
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
                (state.build_assemblies)(&session.project);
            }
            EditorAction::RebuildThumbnails => {
                state.thumbnails.invalidate_cache();
                log::info!("Queued thumbnail cache invalidation");
            }
            EditorAction::OpenSettings(page) => {
                if let Err(error) = self.screens.settings.open(session, page) {
                    log::error!("Failed to open the settings: {error}");
                }
            }
            EditorAction::AnswerSettings(SettingsAnswer::Package) if needs_file => {
                state.ask_for_file(FileDialog::SaveSceneAndPackage);
            }
            EditorAction::AnswerSettings(answer) => {
                self.screens.settings.answer(answer, session, None);
            }
            EditorAction::BrowseIcon => state.ask_for_file(FileDialog::Icon),
            EditorAction::BrowseOutput => state.ask_for_file(FileDialog::PackageFolder),
            EditorAction::SearchCommands => self.screens.top_bar.search_commands(),
            EditorAction::ShowPanel(panel) => session.focus_panel(panel),
            EditorAction::AnswerScenePrompt(SceneSwitchAnswer::Save) if needs_file => {
                state.ask_for_file(FileDialog::SaveSceneAndOpen);
            }
            EditorAction::AnswerScenePrompt(answer) => {
                session.answer_scene_prompt(answer, None);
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
                if let Err(error) = (state.open_folder)(&folder) {
                    log::error!("Failed to open {}: {error}", folder.display());
                }
            }
            EditorAction::CopyText(text) => ctx.copy_text(text),
        }
    }

    /// Uses the `file` that the user chose in `dialog`.
    fn use_file(&mut self, state: &mut EditorAppState, dialog: FileDialog, file: PathBuf) {
        let settings = &mut self.screens.settings;
        let session = &mut state.session;
        match dialog {
            FileDialog::OpenScene => {
                session.request_scene_open(SceneOpenTarget::File(file));
            }
            FileDialog::SaveSceneAndOpen if session.scene_switch.pending().is_some() => {
                session.answer_scene_prompt(SceneSwitchAnswer::Save, Some(file));
            }
            FileDialog::SaveSceneAndPackage if settings.is_open() => {
                settings.answer(SettingsAnswer::Package, session, Some(file));
            }
            // The prompt or the settings can be closed by now. The scene is saved all the same.
            FileDialog::SaveScene
            | FileDialog::SaveSceneAndOpen
            | FileDialog::SaveSceneAndPackage => {
                // A failed save is logged where it fails.
                let _ = session.save_current_scene(file);
            }
            FileDialog::SavePrefab(object) => save_as_prefab(session, object, &file),
            FileDialog::SaveMaterial(shader) => {
                ShaderInspector::create_material(session, shader, &file);
            }
            FileDialog::SaveProfile(volume) => create_profile(session, volume, &file),
            FileDialog::Icon => settings.set_icon(&file),
            FileDialog::PackageFolder => settings.set_output(file),
        }
    }
}

/// Whether the keys of the frame go to a text field or the game, and are no shortcuts.
fn is_typing(state: &EditorAppState) -> bool {
    state.view.typing_in_ui || state.session.cursor_grabbed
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
