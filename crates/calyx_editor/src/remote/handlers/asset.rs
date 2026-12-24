//! Asset files: opening and saving an asset, and post-processing profiles.

use std::path::PathBuf;

use calyx_engine::assets::post_process_profile::{PostProcessProfile, PostProcessProfileData};
use calyx_engine::assets::AssetHandle;
use calyx_engine::remote::resolve_object;
use calyx_remote_protocol::response::{
    CreatePostProcessProfileResponse, OpenAssetOutcome, OpenAssetResponse, SaveAssetResponse,
};
use calyx_remote_protocol::{ErrorKind, UnsavedSceneAnswer};
use uuid::Uuid;

use super::scene::scene_file;
use super::{respond, CommandResult};
use crate::asset_open::{AssetOpenOutcome, SceneSwitchAnswer};
use crate::reflect_ui::assets::post_process_profile_inspector::PostProcessProfileInspector;
use crate::scene_edit::SceneEdit;
use crate::selection::SelectionType;
use crate::EditorAppState;

impl EditorAppState {
    /// The asset id of the file at `path`.
    pub(super) fn remote_asset_id(&self, path: PathBuf) -> Result<Uuid, (ErrorKind, String)> {
        let path = dunce::canonicalize(&path).map_err(|error| {
            (
                ErrorKind::NotFound,
                format!("asset file {}: {error}", path.display()),
            )
        })?;
        self.session
            .game
            .registries
            .assets()
            .asset_id_from_path(&path)
            .ok_or_else(|| {
                (
                    ErrorKind::NotFound,
                    format!("{} is not a registered asset", path.display()),
                )
            })
    }

    /// The post-processing profile at `path`, loaded.
    pub(super) fn remote_profile(
        &self,
        path: PathBuf,
    ) -> Result<AssetHandle<PostProcessProfile>, (ErrorKind, String)> {
        let asset_id = self.remote_asset_id(path)?;
        self.session
            .game
            .registries
            .assets()
            .load_by_id::<PostProcessProfile>(asset_id)
            .map_err(|error| (ErrorKind::BadRequest, error.to_string()))
    }

    /// The asset id of the prefab file at `path`.
    pub(super) fn remote_prefab_asset(&self, path: PathBuf) -> Result<Uuid, (ErrorKind, String)> {
        let path = dunce::canonicalize(&path).map_err(|error| {
            (
                ErrorKind::NotFound,
                format!("prefab file {}: {error}", path.display()),
            )
        })?;
        self.session
            .game
            .registries
            .assets()
            .asset_id_from_path(&path)
            .ok_or_else(|| {
                (
                    ErrorKind::NotFound,
                    format!("{} is not a registered asset", path.display()),
                )
            })
    }

    /// Opens the asset file at `path` through the open-asset dispatch, as a
    /// double-click in the content browser does, answering the unsaved-scene
    /// prompt with `unsaved_scene` when the open raises it. A headless editor
    /// refuses an open that raises it without an answer.
    pub(super) fn remote_open_asset(
        &mut self,
        path: PathBuf,
        unsaved_scene: Option<UnsavedSceneAnswer>,
    ) -> CommandResult {
        let path = dunce::canonicalize(&path).map_err(|error| {
            (
                ErrorKind::NotFound,
                format!("asset file {}: {error}", path.display()),
            )
        })?;
        let asset_id = self
            .session
            .game
            .registries
            .assets()
            .asset_id_from_path(&path)
            .ok_or_else(|| {
                (
                    ErrorKind::NotFound,
                    format!("{} is not a registered asset", path.display()),
                )
            })?;
        let mut outcome = self.open_asset(asset_id);
        if outcome == AssetOpenOutcome::Prompted && self.session.scene_switch.pending().is_some() {
            if let Some(answer) = unsaved_scene {
                let answer = match answer {
                    UnsavedSceneAnswer::Save => SceneSwitchAnswer::Save,
                    UnsavedSceneAnswer::Discard => SceneSwitchAnswer::Discard,
                    UnsavedSceneAnswer::Cancel => SceneSwitchAnswer::Cancel,
                };
                // A remote client has no file picker to answer Save As with.
                outcome = self.session.answer_scene_prompt(answer, || None);
            } else if self.session.headless {
                self.session
                    .answer_scene_prompt(SceneSwitchAnswer::Cancel, || None);
                outcome = AssetOpenOutcome::Refused(
                    "the open scene has unsaved changes, and a headless editor cannot ask about \
                     them; pass --unsaved save, --unsaved discard or --unsaved cancel"
                        .into(),
                );
            }
        }
        let outcome = match outcome {
            AssetOpenOutcome::Opened => OpenAssetOutcome::Opened,
            AssetOpenOutcome::Selected => OpenAssetOutcome::Selected,
            AssetOpenOutcome::Prompted => OpenAssetOutcome::Prompted,
            AssetOpenOutcome::Refused(reason) => return Err((ErrorKind::BadRequest, reason)),
        };
        respond(OpenAssetResponse {
            outcome,
            asset_id: asset_id.to_string(),
            selection: self
                .session
                .selection
                .first(SelectionType::Asset)
                .map(|id| id.to_string()),
            scene_file: scene_file(&self.session.game.scenes),
            scene_dirty: self.session.is_scene_dirty(),
            prefab: self.remote_prefab_state(),
        })
    }

    pub(super) fn remote_save_asset(&self, path: PathBuf) -> CommandResult {
        let asset_id = self.remote_asset_id(path)?;
        let saved = self.session.game.registries.assets().persist(asset_id);
        if !saved {
            return Err((
                ErrorKind::BadRequest,
                "the asset is not loaded, or its file could not be written".into(),
            ));
        }
        respond(SaveAssetResponse {
            asset_id: asset_id.to_string(),
        })
    }

    pub(super) fn remote_create_post_process_profile(
        &mut self,
        object: String,
        path: PathBuf,
    ) -> CommandResult {
        let game_object = resolve_object(self.session.game.scenes.simulation_scene(), &object)?;
        self.session.flush_pending_inspector_value_edits();
        let mut edit = SceneEdit::begin("Remote create post-process profile");
        match PostProcessProfileInspector::create_from_volume(
            &mut edit,
            &mut self.session.game,
            game_object,
            &path,
        ) {
            Ok(id) => {
                self.session.commit_scene_edit(edit);
                respond(CreatePostProcessProfileResponse {
                    id: id.to_string(),
                    path: path.display().to_string(),
                })
            }
            Err(error) => {
                edit.cancel();
                Err((ErrorKind::BadRequest, error))
            }
        }
    }

    pub(super) fn remote_get_post_process_profile(&self, path: PathBuf) -> CommandResult {
        let profile = self.remote_profile(path)?;
        let json = profile_json(&profile.read());
        Ok(Some(json?))
    }

    pub(super) fn remote_set_post_process_profile(
        &self,
        path: PathBuf,
        profile: serde_json::Value,
    ) -> CommandResult {
        let data: PostProcessProfileData = serde_json::from_value(profile).map_err(|error| {
            (
                ErrorKind::BadRequest,
                format!("value does not deserialize into a profile: {error}"),
            )
        })?;
        let registries = &self.session.game.registries;
        let profile =
            PostProcessProfile::from_data(data, &registries.types(), &registries.components());
        let json = profile_json(&profile)?;
        *self.remote_profile(path)?.write() = profile;
        Ok(Some(json))
    }
}

/// `profile` as its file holds it. An entry `set_post_process_profile`
/// skipped is not in it.
fn profile_json(profile: &PostProcessProfile) -> Result<serde_json::Value, (ErrorKind, String)> {
    serde_json::to_value(profile).map_err(|error| (ErrorKind::Internal, error.to_string()))
}
