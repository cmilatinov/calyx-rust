//! Editor actions: what a menu item, a shortcut, the command search or a button asks
//! the editor to do.
//!
//! An action is a plain value. A screen hands it to [`EditorAppState::request`], and
//! the window runs it after it has drawn the frame (`window.rs`). Whether an action can
//! run, and why not, is decided in one place, [`EditorAction::unavailable_reason`], so
//! that everything that offers the action says the same.

use std::path::PathBuf;

use egui::{Key, KeyboardShortcut, ModifierNames, Modifiers};

use crate::asset_open::{SceneSwitchAnswer, OPEN_DURING_PLAY};
use crate::file_dialog::FILE_DIALOG_OPEN;
use crate::panel::PanelId;
use crate::prefab_instances;
use crate::prefab_mode::{PrefabPromptAnswer, CLOSE_PREFAB_FIRST, PLAY_IN_PREFAB_MODE};
use crate::EditorAppState;

/// Something the user asks the editor to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EditorAction {
    NewScene,
    OpenScene,
    /// Saves the open prefab, or else the scene.
    Save,
    SaveSceneAs,
    UpdatePrefabInstances,
    ClosePrefab,
    Undo,
    Redo,
    Play,
    Pause,
    Stop,
    BuildAssemblies,
    RebuildThumbnails,
    /// Opens the settings at one of their pages.
    OpenSettings(SettingsPage),
    /// Opens the list that searches the actions.
    SearchCommands,
    /// Brings a panel to the front.
    ShowPanel(PanelId),
    /// Answers the prompt about the open scene's unsaved changes.
    AnswerScenePrompt(SceneSwitchAnswer),
    /// Answers the prompt about the open prefab's unsaved changes.
    AnswerPrefabPrompt(PrefabPromptAnswer),
    /// Answers the prompt about a newer recovery save of the open scene.
    AnswerRecoveryPrompt(RecoveryAnswer),
    /// Does what a button of the settings dialog asks for.
    AnswerSettings(SettingsAnswer),
    /// Asks for the icon of the game in the settings dialog.
    BrowseIcon,
    /// Asks for the folder of the packages in the settings dialog.
    BrowseOutput,
    /// Opens a folder in the file manager of the system.
    OpenFolder(PathBuf),
    /// Puts a text on the clipboard.
    CopyText(String),
}

/// The pages of the settings dialog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SettingsPage {
    #[default]
    Project,
    Window,
    Package,
    Editor,
}

/// What the buttons of the settings dialog ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettingsAnswer {
    /// Close the dialog and forget the edits.
    Cancel,
    /// Write the edits to the project's file and close the dialog.
    Save,
    /// Write the edits and what is open, then package the game.
    Package,
}

/// The user's answer to the prompt about a newer recovery save of the open scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecoveryAnswer {
    /// Open the recovery save in place of the scene.
    Recover,
    /// Delete the recovery save and keep the scene.
    Discard,
}

/// The actions the user can search for, in the order the search lists them.
pub(crate) static COMMANDS: [EditorAction; 25] = [
    EditorAction::NewScene,
    EditorAction::OpenScene,
    EditorAction::Save,
    EditorAction::SaveSceneAs,
    EditorAction::UpdatePrefabInstances,
    EditorAction::ClosePrefab,
    EditorAction::Undo,
    EditorAction::Redo,
    EditorAction::Play,
    EditorAction::Pause,
    EditorAction::Stop,
    EditorAction::BuildAssemblies,
    EditorAction::RebuildThumbnails,
    EditorAction::OpenSettings(SettingsPage::Project),
    EditorAction::OpenSettings(SettingsPage::Window),
    EditorAction::OpenSettings(SettingsPage::Package),
    EditorAction::OpenSettings(SettingsPage::Editor),
    EditorAction::ShowPanel(PanelId::SceneHierarchy),
    EditorAction::ShowPanel(PanelId::Viewport),
    EditorAction::ShowPanel(PanelId::Game),
    EditorAction::ShowPanel(PanelId::Animator),
    EditorAction::ShowPanel(PanelId::Inspector),
    EditorAction::ShowPanel(PanelId::ContentBrowser),
    EditorAction::ShowPanel(PanelId::Terminal),
    EditorAction::ShowPanel(PanelId::Profiler),
];

/// The shortcuts and what they do.
static SHORTCUTS: [(Modifiers, Key, EditorAction); 14] = [
    (Modifiers::COMMAND, Key::K, EditorAction::SearchCommands),
    (Modifiers::COMMAND, Key::N, EditorAction::NewScene),
    (Modifiers::COMMAND, Key::O, EditorAction::OpenScene),
    (Modifiers::COMMAND, Key::S, EditorAction::Save),
    (COMMAND_SHIFT, Key::S, EditorAction::SaveSceneAs),
    (Modifiers::COMMAND, Key::Z, EditorAction::Undo),
    (Modifiers::COMMAND, Key::Y, EditorAction::Redo),
    (COMMAND_SHIFT, Key::Z, EditorAction::Redo),
    (Modifiers::NONE, Key::F5, EditorAction::Play),
    (Modifiers::NONE, Key::F6, EditorAction::Pause),
    (Modifiers::SHIFT, Key::F5, EditorAction::Stop),
    (Modifiers::COMMAND, Key::B, EditorAction::BuildAssemblies),
    (COMMAND_SHIFT, Key::B, OPEN_PACKAGE),
    (Modifiers::COMMAND, Key::Comma, OPEN_SETTINGS),
];
const COMMAND_SHIFT: Modifiers = Modifiers {
    shift: true,
    ..Modifiers::COMMAND
};
const OPEN_SETTINGS: EditorAction = EditorAction::OpenSettings(SettingsPage::Project);
const OPEN_PACKAGE: EditorAction = EditorAction::OpenSettings(SettingsPage::Package);

impl EditorAction {
    /// What a menu and the search call it.
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::NewScene => "New scene",
            Self::OpenScene => "Open scene",
            Self::Save => "Save",
            Self::SaveSceneAs => "Save scene as",
            Self::UpdatePrefabInstances => "Update prefab instances",
            Self::ClosePrefab => "Close prefab",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::Play => "Play",
            Self::Pause => "Pause",
            Self::Stop => "Stop",
            Self::BuildAssemblies => "Build project assemblies",
            Self::RebuildThumbnails => "Rebuild thumbnails",
            Self::OpenSettings(SettingsPage::Project) => "Project settings",
            Self::OpenSettings(SettingsPage::Window) => "Window settings",
            Self::OpenSettings(SettingsPage::Package) => "Package game",
            Self::OpenSettings(SettingsPage::Editor) => "Editor settings",
            Self::SearchCommands => "Search or run a command",
            Self::ShowPanel(panel) => panel.name(),
            Self::AnswerScenePrompt(SceneSwitchAnswer::Save)
            | Self::AnswerPrefabPrompt(PrefabPromptAnswer::Save) => "Save",
            Self::AnswerScenePrompt(SceneSwitchAnswer::Discard)
            | Self::AnswerPrefabPrompt(PrefabPromptAnswer::Discard) => "Don't save",
            Self::AnswerScenePrompt(SceneSwitchAnswer::Cancel)
            | Self::AnswerPrefabPrompt(PrefabPromptAnswer::Cancel) => "Cancel",
            Self::AnswerRecoveryPrompt(RecoveryAnswer::Recover) => "Recover",
            Self::AnswerRecoveryPrompt(RecoveryAnswer::Discard) => "Discard",
            Self::AnswerSettings(SettingsAnswer::Cancel) => "Cancel",
            Self::AnswerSettings(SettingsAnswer::Save) => "Save",
            Self::AnswerSettings(SettingsAnswer::Package) => "Save and package",
            Self::BrowseIcon | Self::BrowseOutput => "Browse",
            Self::OpenFolder(_) => "Open folder",
            Self::CopyText(_) => "Copy",
        }
    }

    /// The name of the group the search lists it in.
    pub(crate) fn group(&self) -> &'static str {
        match self {
            Self::ShowPanel(_) => "Panels",
            _ => "Commands",
        }
    }

    /// The keys that run it, as a menu shows them, or nothing. The first are named when
    /// there are several.
    pub(crate) fn shortcut(&self) -> String {
        let mut shortcuts = SHORTCUTS.iter().filter(|(.., action)| action == self);
        shortcuts
            .next()
            .map_or(String::new(), |(modifiers, key, _)| {
                let shortcut = KeyboardShortcut::new(*modifiers, *key);
                shortcut.format(&ModifierNames::NAMES, cfg!(target_os = "macos"))
            })
    }

    /// The action whose shortcut is `key` with exactly `modifiers`. Only Undo and Redo
    /// run again while the keys are held, which `repeat` says.
    pub(crate) fn of_shortcut(modifiers: Modifiers, key: Key, repeat: bool) -> Option<Self> {
        let found = SHORTCUTS
            .iter()
            .find(|(wanted, wanted_key, _)| *wanted_key == key && modifiers.matches_exact(*wanted));
        let (.., action) = found?;
        (!repeat || matches!(action, Self::Undo | Self::Redo)).then(|| action.clone())
    }

    /// Why the action cannot run now, if it cannot.
    pub(crate) fn unavailable_reason(&self, state: &EditorAppState) -> Option<&'static str> {
        let session = &state.session;
        let prefab_open = session.prefab_mode.is_open();
        let scenes = &session.game.scenes;
        let first = |reasons: &[(bool, &'static str)]| {
            let mut reasons = reasons.iter().filter(|(applies, _)| *applies);
            reasons.next().map(|(_, reason)| *reason)
        };
        match self {
            Self::NewScene => first(&[
                (prefab_open, CLOSE_PREFAB_FIRST),
                (session.in_play_mode(), OPEN_DURING_PLAY),
            ]),
            Self::OpenScene => first(&[
                (prefab_open, CLOSE_PREFAB_FIRST),
                (session.in_play_mode(), OPEN_DURING_PLAY),
                (!session.assemblies_loaded(), BUILD_FIRST),
                (state.file_dialog.is_some(), FILE_DIALOG_OPEN),
            ]),
            Self::Save => first(&[
                (
                    prefab_open && !session.is_scene_dirty(),
                    "The prefab has no unsaved changes",
                ),
                (
                    session.needs_file() && state.file_dialog.is_some(),
                    FILE_DIALOG_OPEN,
                ),
            ]),
            Self::SaveSceneAs => first(&[
                (prefab_open, "A prefab saves to its own asset file"),
                (state.file_dialog.is_some(), FILE_DIALOG_OPEN),
            ]),
            Self::UpdatePrefabInstances => prefab_instances::update_unavailable_reason(session),
            Self::ClosePrefab => first(&[(!prefab_open, "No prefab is open")]),
            Self::Undo => first(&[
                (session.in_play_mode(), EDIT_DURING_PLAY),
                (!session.can_undo_scene_edit(), "There is nothing to undo"),
            ]),
            Self::Redo => first(&[
                (session.in_play_mode(), EDIT_DURING_PLAY),
                (!session.can_redo_scene_edit(), "There is nothing to redo"),
            ]),
            Self::Play => first(&[
                (prefab_open, PLAY_IN_PREFAB_MODE),
                (scenes.is_simulating(), "The scene is playing already"),
            ]),
            Self::Pause => first(&[(!scenes.is_simulating(), NOT_PLAYING)]),
            Self::Stop => first(&[(!scenes.has_simulation_scene(), NOT_PLAYING)]),
            _ => None,
        }
    }
}

const BUILD_FIRST: &str = "Build the project assemblies before opening scenes";
const EDIT_DURING_PLAY: &str = "Stop play mode before changing the scene";
const NOT_PLAYING: &str = "The scene is not playing";

impl EditorAppState {
    /// Asks for `action`, which the window runs after it has drawn the frame.
    pub(crate) fn request(&mut self, action: EditorAction) {
        self.requested_actions.push(action);
    }
}
