//! Routes each remote command to the domain module that handles it, and runs
//! the remote frame hooks. The domain modules answer their commands through
//! `crate::commands` wherever a panel runs the same operation.

mod asset;
mod capture;
mod component;
mod input;
mod object;
mod package;
mod scene;
mod simulation;

use calyx_engine::remote::{
    parse_error_response, respond, ClientId, CommandResult, Incoming, ResponseSlot,
};
use calyx_remote_protocol::{Command, ErrorKind, RequestEnvelope};

use super::runtime::{color_image_to_rgba, EditorRemote};
use crate::EditorAppState;

impl EditorAppState {
    /// Drains and executes remote requests. Called at the top of every editor
    /// frame, before panels run, so mutations are visible in the same frame.
    pub(crate) fn remote_update_begin(&mut self, ctx: &egui::Context) {
        let Some(mut remote) = self.remote.take() else {
            return;
        };
        for message in remote.runtime.server.drain() {
            match message {
                Incoming::Request(client, request) => {
                    self.handle_remote_command(ctx, &mut remote, client, request);
                }
                Incoming::ParseError(client, message) => {
                    remote
                        .runtime
                        .server
                        .respond(client, &parse_error_response(message));
                }
                Incoming::Disconnected(client) => {
                    if remote.drop_client(client) {
                        // `step_frames` started the simulation and only the
                        // op's completion pauses it again; dropping it
                        // silently would leave the editor simulating forever.
                        self.session.game.scenes.pause_simulation();
                    }
                }
            }
        }
        self.remote = Some(remote);
    }

    /// Advances the remote frame counter and completes deferred operations.
    /// Called at the end of every editor frame, after the simulation update.
    /// `simulated` reports whether the scene simulation ran this frame.
    pub(crate) fn remote_update_end(&mut self, simulated: bool) {
        let Some(mut remote) = self.remote.take() else {
            return;
        };
        remote.runtime.frame_index += 1;
        if let Some(response) = &self.view.game_response {
            remote.last_game_rect = Some(response.rect);
        }
        if let Some(response) = &self.view.viewport_response {
            remote.last_viewport_rect = Some(response.rect);
        }
        remote
            .runtime
            .cancel_steps_unless_running(self.session.game.scenes.is_simulating());
        let render_context = self.session.game.registries.render_context().clone();
        if remote.poll_pending(&render_context, simulated) {
            self.session.game.scenes.pause_simulation();
        }
        self.remote = Some(remote);
    }

    /// Whether a remote command waits for frames to run, or left deletes for
    /// the end of one. The deletes outlast a client that disconnects.
    pub(crate) fn awaits_frames(&self) -> bool {
        self.session.queued_deletes.is_some()
            || self
                .remote
                .as_ref()
                .is_some_and(EditorRemote::awaits_frames)
    }

    /// Answers, while no frame runs, the commands whose background work has
    /// finished.
    pub(crate) fn remote_update_between_frames(&mut self) {
        if let Some(remote) = &mut self.remote {
            remote.poll_pending(self.session.game.registries.render_context(), false);
        }
    }

    /// Injects scheduled synthetic events into the frame's raw input and
    /// harvests completed window screenshots.
    pub(crate) fn remote_raw_input_hook(&mut self, raw_input: &mut egui::RawInput) {
        let Some(remote) = &mut self.remote else {
            return;
        };
        let events = remote.runtime.take_scheduled_events();
        if !events.is_empty() {
            raw_input.events.extend(events);
        }

        if remote.pending_window_shots.is_empty() {
            return;
        }
        for event in &raw_input.events {
            let egui::Event::Screenshot {
                user_data, image, ..
            } = event
            else {
                continue;
            };
            let Some(&(client, request_id)) = user_data
                .data
                .as_ref()
                .and_then(|data| data.downcast_ref::<(u64, u64)>())
            else {
                continue;
            };
            let Some(index) = remote
                .pending_window_shots
                .iter()
                .position(|shot| shot.slot.client == client && shot.slot.request_id == request_id)
            else {
                continue;
            };
            let shot = remote.pending_window_shots.swap_remove(index);
            let result = match color_image_to_rgba(image) {
                Some(rgba) => calyx_engine::remote::save_png(&shot.path, rgba),
                None => Err((
                    ErrorKind::Internal,
                    "window screenshot had a malformed image".to_string(),
                )),
            };
            remote.runtime.answer(&shot.slot, result.map(Some));
        }
    }

    fn handle_remote_command(
        &mut self,
        ctx: &egui::Context,
        remote: &mut EditorRemote,
        client: ClientId,
        request: RequestEnvelope,
    ) {
        let slot = ResponseSlot {
            client,
            request_id: request.id,
        };
        log::debug!("Remote command from client {client}: {:?}", request.command);
        // Scene edits go through `commands`, which records each as one
        // undo step like the panels' edits.
        let result = self.execute_remote_command(ctx, remote, &slot, request.command);
        remote.runtime.answer(&slot, result);
    }

    fn execute_remote_command(
        &mut self,
        ctx: &egui::Context,
        remote: &mut EditorRemote,
        slot: &ResponseSlot,
        command: Command,
    ) -> CommandResult {
        let game = &self.session.game;
        match command {
            Command::Ping => Ok(Some(serde_json::Value::Null)),
            Command::Info => self.remote_info(ctx, remote),
            Command::Shutdown => self.remote_shutdown(),

            Command::Play { scene } => self.remote_play(scene),
            Command::Pause => self.remote_pause(&mut remote.runtime),
            Command::Stop => self.remote_stop(&mut remote.runtime),
            Command::StepFrames { frames } => {
                self.remote_step_frames(&mut remote.runtime, slot, frames)
            }
            Command::WaitFrames { frames } => remote.runtime.wait_frames(slot, frames),

            Command::LoadScene { path } => self.remote_load_scene(&mut remote.runtime, path),
            Command::SaveScene { path } => self.remote_save_scene(path),
            Command::GetSceneState => self.remote_get_scene_state(),
            Command::OpenPrefab { path } => self.remote_open_prefab(path),
            Command::SavePrefab => self.remote_save_prefab(),
            Command::ClosePrefab { discard } => self.remote_close_prefab(discard),
            Command::UpdatePrefabInstances { path } => self.remote_update_prefab_instances(path),

            Command::ListObjects => {
                calyx_engine::remote::list_objects(game.scenes.simulation_scene(), &game.registries)
            }
            Command::GetObject { object } => calyx_engine::remote::get_object(
                game.scenes.simulation_scene(),
                &game.registries,
                &object,
            ),
            Command::CreateObject { name, parent } => self.remote_create_object(name, parent),
            Command::InstantiatePrefab {
                path,
                parent,
                position,
                rotation_euler_deg,
                scale,
            } => self.remote_instantiate_prefab(path, parent, position, rotation_euler_deg, scale),
            Command::SetParent { object, parent } => {
                object::remote_set_parent(&mut self.session, &object, parent.as_deref())
            }
            Command::DeleteObject { object } => {
                object::remote_delete_object(&mut self.session, &mut remote.runtime, slot, &object)
            }
            Command::SetTransform {
                object,
                position,
                rotation_euler_deg,
                scale,
                space,
            } => self.remote_set_transform(&object, position, rotation_euler_deg, scale, space),
            Command::GetSelection => self.remote_get_selection(),
            Command::Select { objects } => self.remote_select(objects),

            Command::ListComponentTypes => respond(self.remote_list_component_types()),
            Command::GetComponent { object, component } => calyx_engine::remote::get_component(
                game.scenes.simulation_scene(),
                &game.registries,
                &object,
                &component,
            ),
            Command::SetComponent {
                object,
                component,
                value,
            } => self.remote_set_component(&object, &component, &value),
            Command::AddComponent { object, component } => {
                self.remote_add_component(&object, &component)
            }
            Command::GetComponentEnabled { object, component } => {
                self.remote_get_component_enabled(&object, &component)
            }
            Command::SetComponentEnabled {
                object,
                component,
                enabled,
            } => self.remote_set_component_enabled(&object, &component, enabled),

            Command::OpenAsset {
                path,
                unsaved_scene,
            } => self.remote_open_asset(path, unsaved_scene),
            Command::SaveAsset { path } => self.remote_save_asset(path),
            Command::CreatePostProcessProfile { object, path } => {
                self.remote_create_post_process_profile(object, path)
            }
            Command::GetPostProcessProfile { path } => self.remote_get_post_process_profile(path),
            Command::SetPostProcessProfile { path, profile } => {
                self.remote_set_post_process_profile(path, profile)
            }

            Command::QueryPanels => respond(self.remote_query_panels(ctx, remote)),
            Command::Pick {
                x,
                y,
                space,
                target,
            } => self.remote_pick(remote, x, y, space, target),
            Command::SetSceneView { view } => self.remote_set_scene_view(view),
            Command::ViewportCamera { position, look_at } => {
                self.remote_viewport_camera(position, look_at)
            }
            Command::Screenshot { target, path, size } => {
                self.remote_screenshot(ctx, remote, slot, target, path, size)
            }
            Command::Package { output, build } => self.remote_package(remote, slot, output, build),
            Command::SetProfilerCapture { enabled } => capture::set_profiler_capture(enabled),
            Command::ReadProfile { frames } => capture::read_profile(remote, slot, frames),

            Command::FocusGame { grab } => self.remote_focus_game(grab),
            Command::InjectInput { events } => input::inject_input(remote, slot, &events),
        }
    }
}
