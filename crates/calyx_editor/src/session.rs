//! The editor session: what the editor is editing, apart from how it shows it.
//!
//! [`EditorSession`] holds the game, the background executor, the authoring
//! scene's document, the selection, prefab mode, the project path, the scene
//! open waiting on the unsaved-scene prompt, the panel a command asked to
//! bring to the front, whether the Game tab holds the cursor, the objects
//! deletes queued for the end of the frame, whether the editor is headless,
//! and the open project with its assembly. Scene commands (`commands.rs`), prefab mode
//! (`prefab_mode.rs`), asset opening (`asset_open.rs`) and the prefab
//! instance update (`prefab_instances.rs`) are operations on it. Renderers,
//! the editor camera and other per-view state live in
//! [`crate::view_state::EditorViewState`].

use std::path::PathBuf;

use calyx_engine::context::GameContext;
use calyx_engine::core::Shared;
use calyx_engine::scene::{GameObject, SceneId};
use uuid::Uuid;

use crate::asset_open::SceneSwitch;
use crate::background::Background;
use crate::panel::PanelId;
use crate::prefab_mode::PrefabMode;
use crate::scene_document::SceneDocument;
use crate::scene_edit::SceneEdit;
use crate::selection::Selection;
use crate::ProjectManager;

/// The editor's domain state: the game and the document being edited, and
/// the requests that change what is open.
pub(crate) struct EditorSession {
    pub(crate) game: GameContext,
    /// The editor's background executor: assembly builds, recovery autosaves
    /// and material creation run on it.
    pub(crate) background: Shared<Background>,
    /// The authoring scene's document: undo history, dirty state and file.
    pub(crate) document: SceneDocument,
    pub(crate) selection: Selection,
    pub(crate) prefab_mode: PrefabMode,
    /// The project directory the editor was launched with, the one copy
    /// editor code reads; remote control and the autosave read it here.
    pub(crate) project_path: PathBuf,
    /// The scene open waiting on the unsaved-scene prompt, if one is.
    pub(crate) scene_switch: SceneSwitch,
    /// The panel a command asked to bring to the front.
    focus_request: Option<PanelId>,
    /// Whether the Game tab holds the cursor, so gameplay input reaches the
    /// game.
    pub(crate) cursor_grabbed: bool,
    /// The objects deletes queued this frame, with the scene they are in,
    /// for [`crate::commands::flush_deletes`] to remove and record.
    pub(crate) queued_deletes: Option<(SceneId, Vec<GameObject>)>,
    /// Whether the editor runs without a window: nobody can answer a prompt,
    /// and nothing may open on the desktop.
    pub(crate) headless: bool,
    /// The open project and its assembly. Last, so the assembly unloads
    /// after everything above that holds its code has dropped.
    pub(crate) project: ProjectManager,
}

impl EditorSession {
    /// A session editing `document` of `project`, launched with
    /// `project_path`, in an editor with a window.
    pub(crate) fn new(
        game: GameContext,
        document: SceneDocument,
        project_path: PathBuf,
        background: Shared<Background>,
        project: ProjectManager,
    ) -> Self {
        Self {
            game,
            background,
            document,
            selection: Selection::default(),
            prefab_mode: PrefabMode::default(),
            project_path,
            scene_switch: SceneSwitch::default(),
            focus_request: None,
            cursor_grabbed: false,
            queued_deletes: None,
            headless: false,
            project,
        }
    }

    /// Asks for `panel` to come to the front before the next panels draw.
    pub(crate) fn focus_panel(&mut self, panel: PanelId) {
        self.focus_request = Some(panel);
    }

    /// The panel to bring to the front, taking the request.
    pub(crate) fn take_focus_request(&mut self) -> Option<PanelId> {
        self.focus_request.take()
    }

    /// The panel waiting to come to the front, if one is.
    #[cfg(test)]
    pub(crate) fn focus_request(&self) -> Option<PanelId> {
        self.focus_request
    }

    /// Whether the project assemblies are loaded, without which project
    /// components would be dropped from an opened scene or prefab.
    pub(crate) fn assemblies_loaded(&self) -> bool {
        self.project.assemblies_loaded()
    }

    /// Records `edit` as one undo step.
    pub(crate) fn commit_scene_edit(&mut self, edit: SceneEdit) {
        edit.commit(&mut self.document, &self.game);
    }

    /// Makes `object` the object the inspector tracks, committing the edits
    /// pending on the previous one first.
    pub(crate) fn select_inspector_object(&mut self, object: Option<Uuid>) {
        self.document.select_inspector_object(&self.game, object);
    }

    /// Commits every inspector edit still pending, such as a drag in
    /// progress, so it is recorded before another edit or an undo.
    pub(crate) fn flush_pending_inspector_value_edits(&mut self) {
        self.document.flush_pending_values(&self.game);
    }

    pub(crate) fn refresh_inspector_baselines(&mut self) {
        self.document.refresh_baselines(&self.game);
    }

    pub(crate) fn can_undo_scene_edit(&self) -> bool {
        self.document.can_undo(&self.game)
    }

    pub(crate) fn can_redo_scene_edit(&self) -> bool {
        self.document.can_redo(&self.game)
    }

    pub(crate) fn undo_scene_edit(&mut self) {
        self.document.undo(&mut self.game);
    }

    pub(crate) fn redo_scene_edit(&mut self) {
        self.document.redo(&mut self.game);
    }

    pub(crate) fn is_scene_dirty(&self) -> bool {
        self.document.is_dirty()
    }

    pub(crate) fn open_scene_file(&mut self, file: PathBuf) -> bool {
        if self.prefab_mode.refuse_scene_change() {
            return false;
        }
        self.document.open_file(&mut self.game, file)
    }

    pub(crate) fn new_scene_from_default(&mut self) {
        if self.prefab_mode.refuse_scene_change() {
            return;
        }
        self.document.open_default(&mut self.game);
    }

    /// Saves the authoring scene to `file`, or says why it did not.
    pub(crate) fn save_current_scene(&mut self, file: PathBuf) -> Result<(), String> {
        if self.prefab_mode.refuse_scene_change() {
            return Err("a prefab is open; close it to save the scene".into());
        }
        self.document.save(&mut self.game, file)
    }

    /// Saves what is open, as File > Save does: the prefab in prefab mode,
    /// else the scene, to the file `pick_save_file` chooses when it has none.
    /// Returns whether it was saved, which it is not without a chosen file.
    pub(crate) fn save_open(
        &mut self,
        pick_save_file: impl FnOnce() -> Option<PathBuf>,
    ) -> Result<bool, String> {
        if self.prefab_mode.is_open() {
            self.save_prefab()
                .inspect_err(|error| log::error!("{error}"))?;
            return Ok(true);
        }
        let file = self.game.scenes.current_scene_meta().file.clone();
        let Some(file) = file.or_else(pick_save_file) else {
            return Ok(false);
        };
        self.save_current_scene(file)?;
        Ok(true)
    }

    pub(crate) fn update_scene_document(&mut self) {
        self.document.update(&self.game, &self.background);
    }

    pub(crate) fn show_scene_recovery_prompt(&mut self, ctx: &egui::Context) {
        self.document.show_recovery_prompt(ctx, &mut self.game);
    }

    pub(crate) fn shutdown_scene_document(&mut self) {
        // The prompt has had its say about the prefab's changes by now; the
        // scene set aside gets its final recovery autosave.
        self.close_prefab();
        self.document.shutdown(&self.game);
    }
}
