//! The editor's run state: info, shutdown, play, pause, stop and frame
//! stepping.

use std::path::PathBuf;

use calyx_remote_protocol::response::{InfoResponse, InputDebug};
use calyx_remote_protocol::ErrorKind;

use super::scene::scene_file;
use super::{respond, CommandResult};
use crate::remote::runtime::{PendingOp, RemoteRuntime, ResponseSlot};
use crate::EditorApp;

impl EditorApp {
    pub(super) fn remote_info(
        &self,
        ctx: &egui::Context,
        runtime: &RemoteRuntime,
    ) -> CommandResult {
        let assemblies_loaded = self.state.session.assemblies_loaded();
        let (keys_down, pointer_pos) = ctx.input(|input| {
            (
                input
                    .keys_down
                    .iter()
                    .map(|key| key.name().to_string())
                    .collect::<Vec<_>>(),
                input.pointer.latest_pos().map(|pos| [pos.x, pos.y]),
            )
        });
        let loaded_assets = self.state.session.game.registries.assets().loaded_count();
        let scenes = &self.state.session.game.scenes;
        respond(InfoResponse {
            input_debug: InputDebug {
                game_focused: self.is_game_focused(),
                keys_down,
                pointer_pos,
                game_rect_known: runtime.last_game_rect.is_some(),
            },
            version: env!("CARGO_PKG_VERSION").to_string(),
            project_path: self.state.session.project_path.display().to_string(),
            assemblies_loaded,
            is_simulating: scenes.is_simulating(),
            has_simulation_scene: scenes.has_simulation_scene(),
            frame_index: runtime.frame_index,
            scene_file: scene_file(scenes),
            scene_name: scenes.current_scene_meta().asset_name.clone(),
            object_count: scenes.simulation_scene().objects().count(),
            loaded_assets,
            prefab: self.remote_prefab_state(),
            port: runtime.server.bound_port(),
        })
    }

    pub(super) fn remote_shutdown(&mut self, ctx: &egui::Context) -> CommandResult {
        // A scripted shutdown does not wait on the unsaved-prefab
        // prompt.
        self.state.session.prefab_mode.confirm_close();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        Ok(Some(serde_json::Value::Null))
    }

    pub(super) fn remote_play(&mut self, scene: Option<PathBuf>) -> CommandResult {
        let scene = scene.map(|path| self.remote_play_scene(path)).transpose()?;
        self.start_simulation_of(scene)
            .map_err(|error| (ErrorKind::Internal, error))?;
        Ok(Some(serde_json::Value::Null))
    }

    pub(super) fn remote_pause(&mut self, runtime: &mut RemoteRuntime) -> CommandResult {
        runtime.cancel_pending_steps("simulation was paused before the step finished");
        self.state.session.game.scenes.pause_simulation();
        Ok(Some(serde_json::Value::Null))
    }

    pub(super) fn remote_stop(&mut self, runtime: &mut RemoteRuntime) -> CommandResult {
        runtime.cancel_pending_steps("simulation was stopped before the step finished");
        self.state.session.game.scenes.stop_simulation();
        Ok(Some(serde_json::Value::Null))
    }

    pub(super) fn remote_step_frames(
        &mut self,
        runtime: &mut RemoteRuntime,
        slot: &ResponseSlot,
        frames: u32,
    ) -> CommandResult {
        if frames == 0 {
            return Err((ErrorKind::BadRequest, "frames must be at least 1".into()));
        }
        if runtime.has_pending_step() {
            return Err((
                ErrorKind::BadRequest,
                "a step_frames operation is already in progress".into(),
            ));
        }
        self.start_simulation()
            .map_err(|error| (ErrorKind::Internal, error))?;
        runtime.pending.push(PendingOp::StepFrames {
            slot: ResponseSlot { ..*slot },
            remaining: frames,
        });
        Ok(None)
    }

    /// Resolves the scene a `play` names, refusing it while a simulation
    /// scene exists, since a resumed simulation keeps the scene it runs.
    fn remote_play_scene(&self, path: PathBuf) -> Result<PathBuf, (ErrorKind, String)> {
        if self.state.session.game.scenes.has_simulation_scene() {
            return Err((
                ErrorKind::BadRequest,
                "a simulation is running or paused; stop it before playing another scene".into(),
            ));
        }
        // The asset registry keys assets by canonical path.
        dunce::canonicalize(&path).map_err(|error| {
            (
                ErrorKind::NotFound,
                format!("scene file {}: {error}", path.display()),
            )
        })
    }
}

/// Answers once `frames` more frames, at least one, have run.
pub(super) fn wait_frames(
    runtime: &mut RemoteRuntime,
    slot: &ResponseSlot,
    frames: u32,
) -> CommandResult {
    runtime.pending.push(PendingOp::WaitFrames {
        slot: ResponseSlot { ..*slot },
        done_at_frame: runtime.frame_index + frames.max(1) as u64,
    });
    Ok(None)
}
