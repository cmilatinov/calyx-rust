use calyx_engine::assets::AssetHandle;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Instant;

use calyx_engine::assets::LoadedAsset;
use calyx_engine::context::GameContext;
use calyx_engine::core::Shared;
use calyx_engine::scene::{Scene, SceneSnapshot};

use crate::actions::RecoveryAnswer;
use crate::background::Background;
use crate::scene_file::{
    scene_fingerprint, PreparedSceneAutosave, SceneAutosave, SceneRecovery, SceneSaveRevision,
    SceneSaveState,
};
use crate::task_id::TaskId;

pub struct EditorSceneAutosave {
    save_state: SceneSaveState,
    /// Where the recovery files are, or `None` for a document that keeps none:
    /// it never reads, writes or removes one.
    storage: Option<SceneAutosave>,
    pending: Option<PendingSceneAutosave>,
    recovery: Option<SceneRecovery>,
}

struct PendingSceneAutosave {
    source_file: PathBuf,
    revision: SceneSaveRevision,
    receiver: mpsc::Receiver<Result<PreparedSceneAutosave, String>>,
}

impl EditorSceneAutosave {
    /// Dirty state that keeps its recovery files in `storage`, if any.
    pub fn new(storage: Option<SceneAutosave>) -> Self {
        Self {
            save_state: SceneSaveState::default(),
            storage,
            pending: None,
            recovery: None,
        }
    }

    pub fn mark_dirty(&mut self) {
        self.save_state.mark_dirty(Instant::now());
    }

    pub fn is_dirty(&self) -> bool {
        self.save_state.is_dirty()
    }

    /// Takes the scene's `fingerprint` after an edit. A scene that is as saved again needs
    /// no recovery file.
    pub fn sync_dirty_to_fingerprint(&mut self, game: &GameContext, fingerprint: Option<String>) {
        let was_dirty = self.is_dirty();
        self.save_state
            .sync_dirty_to_fingerprint(fingerprint, Instant::now());
        // A recovery file that waits on the user's answer is not of these edits.
        if was_dirty && !self.is_dirty() && self.recovery.is_none() {
            if let Some(file) = &game.scenes.current_scene_meta().file {
                self.discard_file(file);
            }
        }
    }

    pub fn prepare_scene_change(&mut self, game: &GameContext) -> bool {
        if self.write_now(game) {
            true
        } else {
            log::warn!("Kept current scene open because its recovery autosave failed");
            false
        }
    }

    pub fn scene_loaded(&mut self, game: &GameContext) {
        self.mark_clean(game.scenes.current_scene());
        self.recovery = game
            .scenes
            .current_scene_meta()
            .file
            .as_deref()
            .zip(self.storage.as_ref())
            .and_then(|(file, storage)| storage.recovery_for_scene(file));
        if let Some(recovery) = &self.recovery {
            log::info!(
                "Detected newer scene recovery file: source={} autosave={}",
                recovery.source_file.display(),
                recovery.autosave_file.display()
            );
        }
    }

    pub fn new_scene_loaded(&mut self, scene: &Scene) {
        self.recovery = None;
        self.mark_clean(scene);
    }

    pub fn scene_saved(
        &mut self,
        previous_file: Option<&Path>,
        file: &Path,
        scene: &SceneSnapshot,
    ) {
        self.mark_clean_with_fingerprint(scene_fingerprint(scene));
        if let Some(previous_file) = previous_file {
            self.discard_file(previous_file);
        }
        self.discard_file(file);
    }

    pub fn update(&mut self, game: &GameContext, background: &Shared<Background>) {
        let Some(storage) = self.storage.clone() else {
            return;
        };
        self.poll_task(game);
        if self.pending.is_some() {
            return;
        }

        let now = Instant::now();
        if !self.save_state.should_autosave(now) {
            return;
        }
        let Some(file) = game.scenes.current_scene_meta().file.clone() else {
            return;
        };
        let revision = self.save_state.current_revision();
        let snapshot = game.scenes.current_scene().snapshot();
        let worker_file = file.clone();
        let (sender, receiver) = mpsc::sync_channel(1);
        background.write().execute(TaskId::Autosave, move || {
            let result = storage.prepare(&worker_file, &snapshot);
            let _ = sender.send(result);
        });

        self.save_state.mark_autosave_started(now);
        self.pending = Some(PendingSceneAutosave {
            source_file: file,
            revision,
            receiver,
        });
    }

    pub fn shutdown(&mut self, game: &GameContext) {
        if !self.write_now(game) {
            log::warn!("Failed to write final scene recovery autosave during editor shutdown");
        }
    }

    /// The newer recovery save of the open scene, until the user answers whether to
    /// open it.
    pub fn recovery(&self) -> Option<&SceneRecovery> {
        self.recovery.as_ref()
    }

    /// Opens the newer recovery save in place of the scene, or deletes it. Returns whether
    /// it opened.
    pub fn answer_recovery_prompt(
        &mut self,
        answer: RecoveryAnswer,
        game: &mut GameContext,
    ) -> bool {
        let Some(recovery) = self.recovery.clone() else {
            return false;
        };
        match answer {
            RecoveryAnswer::Recover => self.recover_scene(game, recovery),
            RecoveryAnswer::Discard => {
                self.discard_recovery(recovery);
                false
            }
        }
    }

    fn mark_clean(&mut self, scene: &Scene) {
        self.mark_clean_with_fingerprint(scene_fingerprint(scene));
    }

    fn mark_clean_with_fingerprint(&mut self, fingerprint: Option<String>) {
        self.pending = None;
        self.save_state.mark_clean(fingerprint);
    }

    /// Writes the recovery file now if the scene needs one. `false` when that
    /// failed.
    fn write_now(&mut self, game: &GameContext) -> bool {
        let Some(storage) = self.storage.clone() else {
            return true;
        };
        self.poll_task(game);
        let Some(file) = game.scenes.current_scene_meta().file.clone() else {
            return true;
        };
        if !self.save_state.is_dirty() {
            return true;
        }

        let revision = self.save_state.current_revision();
        if !self.save_state.should_commit_autosave(revision) {
            self.pending = None;
            return true;
        }
        let snapshot = game.scenes.current_scene().snapshot();
        self.save_state.mark_autosave_started(Instant::now());
        let success = write_file(&storage, &file, &snapshot);
        self.save_state.mark_autosave_finished(revision, success);
        if success {
            self.pending = None;
        }
        success
    }

    fn poll_task(&mut self, game: &GameContext) {
        let result = match self.pending.as_ref() {
            Some(task) => match task.receiver.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err("background autosave worker disconnected".to_string())
                }
            },
            None => return,
        };
        let task = self
            .pending
            .take()
            .expect("pending autosave should still exist");

        let prepared = match result {
            Ok(prepared) => prepared,
            Err(error) => {
                self.save_state.mark_autosave_finished(task.revision, false);
                log::warn!(
                    "Failed to autosave scene {}: {}",
                    task.source_file.display(),
                    error
                );
                return;
            }
        };

        let source_is_current =
            game.scenes.current_scene_meta().file.as_deref() == Some(task.source_file.as_path());
        if !source_is_current || !self.save_state.should_commit_autosave(task.revision) {
            log::trace!(
                "Discarded stale scene autosave result: source={} autosave={}",
                task.source_file.display(),
                prepared.autosave_file().display()
            );
            return;
        }

        match prepared.commit() {
            Ok(autosave_file) => {
                log::info!(
                    "Autosaved scene recovery file: source={} autosave={}",
                    task.source_file.display(),
                    autosave_file.display()
                );
                self.save_state.mark_autosave_finished(task.revision, true);
            }
            Err(error) => {
                log::warn!(
                    "Failed to autosave scene {}: {}",
                    task.source_file.display(),
                    error
                );
                self.save_state.mark_autosave_finished(task.revision, false);
            }
        }
    }

    fn recover_scene(&mut self, game: &mut GameContext, recovery: SceneRecovery) -> bool {
        let (source_fingerprint, loaded) = {
            let assets = game.registries.clone();
            let source_fingerprint =
                LoadedAsset::<Scene>::from_json_file_ctx(&assets, &recovery.source_file)
                    .ok()
                    .and_then(|loaded| scene_fingerprint(&loaded.asset));
            let loaded = LoadedAsset::<Scene>::from_json_file_ctx(&assets, &recovery.autosave_file);
            (source_fingerprint, loaded)
        };
        let source_fingerprint =
            source_fingerprint.or_else(|| scene_fingerprint(game.scenes.current_scene()));
        let scene = match loaded {
            Ok(loaded) => loaded.asset,
            Err(error) => {
                log::error!(
                    "Failed to recover scene from {}: {}",
                    recovery.autosave_file.display(),
                    error
                );
                return false;
            }
        };
        game.scenes.load_scene(AssetHandle::new(scene).readonly());
        game.scenes
            .set_current_scene_file(Some(recovery.source_file.clone()));
        self.mark_clean_with_fingerprint(source_fingerprint);
        self.mark_dirty();
        self.recovery = None;
        log::info!(
            "Recovered scene from autosave: source={} autosave={}",
            recovery.source_file.display(),
            recovery.autosave_file.display()
        );
        true
    }

    fn discard_recovery(&mut self, recovery: SceneRecovery) {
        self.discard_file(&recovery.source_file);
        self.recovery = None;
        log::info!(
            "Discarded scene recovery file for {}",
            recovery.source_file.display()
        );
    }

    fn discard_file(&self, source_file: &Path) {
        let Some(storage) = &self.storage else {
            return;
        };
        if let Err(error) = storage.discard(source_file) {
            log::warn!("{error}");
        }
    }
}

fn write_file(storage: &SceneAutosave, file: &Path, snapshot: &SceneSnapshot) -> bool {
    match storage.write(file, snapshot) {
        Ok(autosave_file) => {
            log::info!(
                "Autosaved scene recovery file: source={} autosave={}",
                file.display(),
                autosave_file.display()
            );
            true
        }
        Err(error) => {
            log::warn!("Failed to autosave scene {}: {}", file.display(), error);
            false
        }
    }
}
