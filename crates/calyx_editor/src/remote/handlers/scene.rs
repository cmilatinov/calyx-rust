//! The authoring scene's file and prefab mode: load, save, scene state,
//! opening, saving and closing a prefab, and updating prefab instances.

use std::path::PathBuf;

use calyx_remote_protocol::response::{
    LoadSceneResponse, PrefabState, SaveSceneResponse, UpdatePrefabInstancesResponse,
};
use calyx_remote_protocol::ErrorKind;

use super::{respond, CommandResult};
use crate::remote::runtime::RemoteRuntime;
use crate::EditorApp;

impl EditorApp {
    pub(super) fn remote_load_scene(
        &mut self,
        runtime: &mut RemoteRuntime,
        path: PathBuf,
    ) -> CommandResult {
        if self.state.session.prefab_mode.is_open() {
            return Err((
                ErrorKind::BadRequest,
                "a prefab is open; close_prefab before loading a scene".into(),
            ));
        }
        // The asset registry keys assets by canonical path, so normalize
        // whatever form the client sent.
        let path = dunce::canonicalize(&path).map_err(|error| {
            (
                ErrorKind::NotFound,
                format!("scene file {}: {error}", path.display()),
            )
        })?;
        if !self.state.session.open_scene_file(path) {
            return Err((
                ErrorKind::BadRequest,
                "scene did not load; see the editor log for details".into(),
            ));
        }
        let scenes = &self.state.session.game.scenes;
        let loaded = respond(LoadSceneResponse {
            scene_file: scene_file(scenes),
            object_count: scenes.current_scene().objects().count(),
        })?;
        // Only a load that went through stops the simulation; a failed
        // one leaves the step counting down.
        runtime.cancel_pending_steps("a scene was loaded before the step finished");
        Ok(loaded)
    }

    pub(super) fn remote_save_scene(&mut self, path: Option<PathBuf>) -> CommandResult {
        if self.state.session.prefab_mode.is_open() {
            return Err((
                ErrorKind::BadRequest,
                "a prefab is open; use save_prefab, or close_prefab to return to the scene".into(),
            ));
        }
        let file = match path.or_else(|| {
            self.state
                .session
                .game
                .scenes
                .current_scene_meta()
                .file
                .clone()
        }) {
            Some(file) => file,
            None => {
                return Err((
                    ErrorKind::BadRequest,
                    "scene has no file yet; pass an explicit path".into(),
                ))
            }
        };
        match self.state.session.save_current_scene(file.clone()) {
            Ok(()) => respond(SaveSceneResponse {
                scene_file: file.display().to_string(),
            }),
            Err(error) => Err((
                ErrorKind::Internal,
                format!("failed to save scene to {}: {error}", file.display()),
            )),
        }
    }

    pub(super) fn remote_get_scene_state(&self) -> CommandResult {
        let scene = self.state.session.game.scenes.simulation_scene();
        serde_json::to_value(scene)
            .map(Some)
            .map_err(|error| (ErrorKind::Internal, error.to_string()))
    }

    /// The open prefab's asset path, file and dirty state, or `None` outside
    /// prefab mode.
    pub(super) fn remote_prefab_state(&self) -> Option<PrefabState> {
        self.state
            .session
            .prefab_mode
            .prefab()
            .map(|prefab| PrefabState {
                asset_path: prefab.label().to_string(),
                file: prefab.file().display().to_string(),
                dirty: self.state.session.is_scene_dirty(),
            })
    }

    pub(super) fn remote_open_prefab(&mut self, path: PathBuf) -> CommandResult {
        let asset_id = self.remote_prefab_asset(path)?;
        self.state
            .session
            .open_prefab(asset_id)
            .map_err(|error| (ErrorKind::BadRequest, error))?;
        respond(self.remote_prefab_state())
    }

    pub(super) fn remote_save_prefab(&mut self) -> CommandResult {
        self.state
            .session
            .save_prefab()
            .map_err(|error| (ErrorKind::BadRequest, error))?;
        respond(self.remote_prefab_state())
    }

    pub(super) fn remote_close_prefab(&mut self, discard: bool) -> CommandResult {
        if !self.state.session.prefab_mode.is_open() {
            return Err((ErrorKind::BadRequest, "no prefab is open".into()));
        }
        if !discard && self.state.session.is_scene_dirty() {
            return Err((
                ErrorKind::BadRequest,
                "the prefab has unsaved changes; save_prefab first or pass discard".into(),
            ));
        }
        self.state.session.close_prefab();
        respond(self.remote_prefab_state())
    }

    pub(super) fn remote_update_prefab_instances(
        &mut self,
        path: Option<PathBuf>,
    ) -> CommandResult {
        let asset_id = path
            .map(|path| self.remote_prefab_asset(path))
            .transpose()?;
        let update = self
            .state
            .session
            .update_prefab_instances(asset_id)
            .map_err(|error| (ErrorKind::BadRequest, error))?;
        respond(UpdatePrefabInstancesResponse {
            instances: update.instances,
            added: update.added,
            removed: update.removed,
            unlinked: update.unlinked,
            kept_overrides: update.kept_overrides,
            dropped_components: update.dropped.len(),
        })
    }
}

/// The open scene's file, if it has one.
pub(super) fn scene_file(scenes: &calyx_engine::scene::SceneManager) -> Option<String> {
    scenes
        .current_scene_meta()
        .file
        .as_ref()
        .map(|file| file.display().to_string())
}
