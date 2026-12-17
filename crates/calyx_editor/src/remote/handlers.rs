use std::path::PathBuf;

use calyx_engine::assets::post_process_profile::{PostProcessProfile, PostProcessProfileData};
use calyx_engine::assets::AssetHandle;
use calyx_engine::component::ComponentTypeRegistry;
use calyx_engine::component::{Component, ComponentID};
use calyx_engine::context::GameContext;
use calyx_engine::render::GBufferView;
use calyx_engine::scene::{GameObject, Scene};
use calyx_engine::utils::TypeUuid;
use calyx_remote_protocol::response::{
    ComponentEnabledResponse, ComponentTypeEntry, CreateObjectResponse,
    CreatePostProcessProfileResponse, GetObjectResponse, InfoResponse, InputDebug,
    ListComponentTypesResponse, ListObjectsResponse, LoadSceneResponse, ObjectPlacement,
    ObjectSummary, OpenAssetOutcome, OpenAssetResponse, PanelRect, PanelRects, PickResponse,
    PrefabLinkData, PrefabState, QueryPanelsResponse, SaveAssetResponse, SaveSceneResponse,
    SelectionResponse, SetProfilerCaptureResponse, SetSceneViewResponse, TransformData,
    UpdatePrefabInstancesResponse, ViewportCameraResponse,
};
use calyx_remote_protocol::{
    CaptureTarget, Command, CoordSpace, ErrorKind, InputEventSpec, ModifiersSpec, PickTarget,
    PointerButtonSpec, RequestEnvelope, SceneView, TransformSpace, UnsavedSceneAnswer,
};
use nalgebra::UnitQuaternion;
use nalgebra_glm::Vec3;
use serde::Serialize;
use uuid::Uuid;

use super::runtime::{color_image_to_rgba, save_png, PendingOp, RemoteRuntime, ResponseSlot};
use super::server::{parse_error_response, ClientId, Incoming};
use crate::asset_open::{AssetOpenOutcome, SceneSwitchAnswer};
use crate::inspector::assets::post_process_profile_inspector::PostProcessProfileInspector;
use crate::panel::{Panel, PanelGame};
use crate::prefab_instances;
use crate::scene_edit::SceneEdit;
use crate::selection::{Selection, SelectionType};
use crate::{EditorApp, EditorAppState};

type CommandResult = Result<Option<serde_json::Value>, (ErrorKind, String)>;

/// Answers at once with `response` as the success data.
fn respond(response: impl Serialize) -> CommandResult {
    serde_json::to_value(response)
        .map(Some)
        .map_err(|error| (ErrorKind::Internal, error.to_string()))
}

impl EditorApp {
    /// Drains and executes remote requests. Called at the top of every editor
    /// frame, before panels run, so mutations are visible in the same frame.
    pub(crate) fn remote_update_begin(&mut self, ctx: &egui::Context) {
        let Some(mut runtime) = self.remote.take() else {
            return;
        };
        for message in runtime.server.drain() {
            match message {
                Incoming::Request(client, request) => {
                    self.handle_remote_command(ctx, &mut runtime, client, request);
                }
                Incoming::ParseError(client, message) => {
                    runtime
                        .server
                        .respond(client, &parse_error_response(message));
                }
                Incoming::Disconnected(client) => {
                    if runtime.drop_client(client) {
                        // `step_frames` started the simulation and only the
                        // op's completion pauses it again; dropping it
                        // silently would leave the editor simulating forever.
                        self.state.session.game.scenes.pause_simulation();
                    }
                }
            }
        }
        self.remote = Some(runtime);
    }

    /// Advances the remote frame counter and completes deferred operations.
    /// Called at the end of every editor frame, after the simulation update.
    /// `simulated` reports whether the scene simulation ran this frame.
    pub(crate) fn remote_update_end(&mut self, simulated: bool) {
        let Some(mut runtime) = self.remote.take() else {
            return;
        };
        runtime.frame_index += 1;
        if let Some(response) = &self.state.view.game_response {
            runtime.last_game_rect = Some(response.rect);
        }
        if let Some(response) = &self.state.view.viewport_response {
            runtime.last_viewport_rect = Some(response.rect);
        }
        runtime.cancel_steps_unless_running(self.state.session.game.scenes.is_simulating());
        let render_context = self.state.session.game.registries.render_context().clone();
        if runtime.poll_pending(&render_context, simulated) {
            self.state.session.game.scenes.pause_simulation();
        }
        self.remote = Some(runtime);
    }

    /// Injects scheduled synthetic events into the frame's raw input and
    /// harvests completed window screenshots.
    pub(crate) fn remote_raw_input_hook(&mut self, raw_input: &mut egui::RawInput) {
        let Some(runtime) = &mut self.remote else {
            return;
        };
        let events = runtime.take_scheduled_events();
        if !events.is_empty() {
            raw_input.events.extend(events);
        }

        if runtime.pending_window_shots.is_empty() {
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
            let Some(index) = runtime
                .pending_window_shots
                .iter()
                .position(|shot| shot.slot.client == client && shot.slot.request_id == request_id)
            else {
                continue;
            };
            let shot = runtime.pending_window_shots.swap_remove(index);
            let result = match color_image_to_rgba(image) {
                Some(rgba) => save_png(&shot.path, rgba),
                None => Err((
                    ErrorKind::Internal,
                    "window screenshot had a malformed image".to_string(),
                )),
            };
            match result {
                Ok(data) => runtime.respond_ok(&shot.slot, data),
                Err((kind, message)) => runtime.respond_error(&shot.slot, kind, message),
            }
        }
    }

    fn handle_remote_command(
        &mut self,
        ctx: &egui::Context,
        runtime: &mut RemoteRuntime,
        client: ClientId,
        request: RequestEnvelope,
    ) {
        let slot = ResponseSlot {
            client,
            request_id: request.id,
        };
        log::debug!("Remote command from client {client}: {:?}", request.command);
        // Remote edits go through the undo history like the panels' edits;
        // otherwise the next undo would restore a snapshot from before them.
        // A command writes the scene wherever it needs to, so the edit
        // captures it up front.
        let scene_edit = scene_edit_label(&request.command).map(|label| {
            self.state.session.flush_pending_inspector_value_edits();
            let mut edit = SceneEdit::begin(label);
            edit.capture(&self.state.session.game);
            edit
        });
        let result = self.execute_remote_command(ctx, runtime, &slot, request.command);
        if let Some(edit) = scene_edit {
            match result {
                Ok(_) => self.state.session.commit_scene_edit(edit),
                Err(_) => edit.cancel(),
            }
        }
        match result {
            Ok(Some(data)) => runtime.respond_ok(&slot, data),
            Ok(None) => {} // Deferred; a pending op owns the response now.
            Err((kind, message)) => runtime.respond_error(&slot, kind, message),
        }
    }

    fn execute_remote_command(
        &mut self,
        ctx: &egui::Context,
        runtime: &mut RemoteRuntime,
        slot: &ResponseSlot,
        command: Command,
    ) -> CommandResult {
        match command {
            Command::Ping => Ok(Some(serde_json::Value::Null)),
            Command::Info => self.remote_info(ctx, runtime),
            Command::Shutdown => {
                // A scripted shutdown does not wait on the unsaved-prefab
                // prompt.
                self.state.session.prefab_mode.confirm_close();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                Ok(Some(serde_json::Value::Null))
            }

            Command::Play { scene } => {
                let scene = scene.map(|path| self.remote_play_scene(path)).transpose()?;
                self.start_simulation_of(scene)
                    .map_err(|error| (ErrorKind::Internal, error))?;
                Ok(Some(serde_json::Value::Null))
            }
            Command::Pause => {
                runtime.cancel_pending_steps("simulation was paused before the step finished");
                self.state.session.game.scenes.pause_simulation();
                Ok(Some(serde_json::Value::Null))
            }
            Command::Stop => {
                runtime.cancel_pending_steps("simulation was stopped before the step finished");
                self.state.session.game.scenes.stop_simulation();
                Ok(Some(serde_json::Value::Null))
            }
            Command::StepFrames { frames } => {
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
            Command::LoadScene { path } => {
                let loaded = self.remote_load_scene(path)?;
                // Only a load that went through stops the simulation; a failed
                // one leaves the step counting down.
                runtime.cancel_pending_steps("a scene was loaded before the step finished");
                Ok(loaded)
            }
            Command::SaveScene { path } => self.remote_save_scene(path),
            Command::OpenPrefab { path } => self.remote_open_prefab(path),
            Command::SavePrefab => {
                self.state
                    .session
                    .save_prefab()
                    .map_err(|error| (ErrorKind::BadRequest, error))?;
                respond(self.remote_prefab_state())
            }
            Command::ClosePrefab { discard } => {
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
            Command::InstantiatePrefab {
                path,
                parent,
                position,
                rotation_euler_deg,
                scale,
            } => {
                let asset_id = self.remote_prefab_asset(path)?;
                self.state.session.flush_pending_inspector_value_edits();
                let mut edit = SceneEdit::begin("Remote instantiate prefab");
                match instantiate_prefab_under(
                    &mut edit,
                    &mut self.state.session.game,
                    asset_id,
                    parent.as_deref(),
                    [position, rotation_euler_deg, scale],
                ) {
                    Ok(placement) => {
                        self.state.session.commit_scene_edit(edit);
                        respond(placement)
                    }
                    Err(error) => {
                        edit.cancel();
                        Err(error)
                    }
                }
            }
            Command::UpdatePrefabInstances { path } => {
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

            Command::OpenAsset {
                path,
                unsaved_scene,
            } => self.remote_open_asset(path, unsaved_scene),
            Command::SaveAsset { path } => {
                let asset_id = self.remote_asset_id(path)?;
                let saved = self
                    .state
                    .session
                    .game
                    .registries
                    .assets()
                    .persist(asset_id);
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
            Command::CreatePostProcessProfile { object, path } => {
                let game_object =
                    resolve_object(self.state.session.game.scenes.simulation_scene(), &object)?;
                self.state.session.flush_pending_inspector_value_edits();
                let mut edit = SceneEdit::begin("Remote create post-process profile");
                match PostProcessProfileInspector::create_from_volume(
                    &mut edit,
                    &mut self.state.session.game,
                    game_object,
                    &path,
                ) {
                    Ok(id) => {
                        self.state.session.commit_scene_edit(edit);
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
            Command::GetPostProcessProfile { path } => {
                let profile = self.remote_profile(path)?;
                let json = profile_json(&profile.read());
                Ok(Some(json?))
            }
            Command::SetPostProcessProfile { path, profile } => {
                let data: PostProcessProfileData =
                    serde_json::from_value(profile).map_err(|error| {
                        (
                            ErrorKind::BadRequest,
                            format!("value does not deserialize into a profile: {error}"),
                        )
                    })?;
                let registries = &self.state.session.game.registries;
                let profile = PostProcessProfile::from_data(
                    data,
                    &registries.types(),
                    &registries.components(),
                );
                let json = profile_json(&profile)?;
                *self.remote_profile(path)?.write() = profile;
                Ok(Some(json))
            }

            Command::GetSceneState => {
                let scene = self.state.session.game.scenes.simulation_scene();
                serde_json::to_value(scene)
                    .map(Some)
                    .map_err(|error| (ErrorKind::Internal, error.to_string()))
            }
            Command::ListObjects => respond(self.remote_list_objects()),
            Command::GetObject { object } => self.remote_get_object(&object),
            Command::GetComponent { object, component } => {
                self.remote_get_component(&object, &component)
            }
            Command::ListComponentTypes => respond(self.remote_list_component_types()),
            Command::GetComponentEnabled { object, component } => {
                self.remote_get_component_enabled(&object, &component)
            }
            Command::GetSelection => {
                let selection = &self.state.session.selection;
                respond(SelectionResponse {
                    selection_type: format!("{:?}", selection.ty()),
                    objects: selection.iter().map(|id| id.to_string()).collect(),
                })
            }
            Command::QueryPanels => respond(self.remote_query_panels(ctx, runtime)),

            Command::SetComponent {
                object,
                component,
                value,
            } => self.remote_set_component(&object, &component, &value),
            Command::SetComponentEnabled {
                object,
                component,
                enabled,
            } => self.remote_set_component_enabled(&object, &component, enabled),
            Command::SetTransform {
                object,
                position,
                rotation_euler_deg,
                scale,
                space,
            } => self.remote_set_transform(&object, position, rotation_euler_deg, scale, space),
            Command::CreateObject { name, parent } => self.remote_create_object(name, parent),
            Command::SetParent { object, parent } => set_parent_keeping_world(
                self.state.session.game.scenes.simulation_scene_mut(),
                &object,
                parent.as_deref(),
            ),
            Command::DeleteObject { object } => {
                let scene = self.state.session.game.scenes.simulation_scene_mut();
                let game_object = resolve_object(scene, &object)?;
                let removed = delete_now(scene, game_object);
                // Mirrors the scene-hierarchy delete path: a selection pointing
                // at a removed object would keep the inspector and
                // `get_selection` reporting an object that no longer exists.
                if self.state.session.selection.is(SelectionType::GameObject)
                    && self
                        .state
                        .session
                        .selection
                        .iter()
                        .any(|selected| removed.contains(&selected))
                {
                    self.state.session.selection = Selection::none();
                }
                Ok(Some(serde_json::Value::Null))
            }
            Command::AddComponent { object, component } => {
                let type_uuid = resolve_component_type(&self.state, &component)?;
                if type_uuid == ComponentID::type_uuid() {
                    return Err((
                        ErrorKind::BadRequest,
                        "ComponentID is managed by the scene and cannot be added".into(),
                    ));
                }
                let registry = self.state.session.game.registries.components();
                let prototype = registry.component(type_uuid).ok_or_else(|| {
                    (
                        ErrorKind::NotFound,
                        format!("unknown component {type_uuid}"),
                    )
                })?;
                let scene = self.state.session.game.scenes.simulation_scene_mut();
                let game_object = resolve_object(scene, &object)?;
                // Rebinding an existing component silently resets its state, so
                // require an explicit `set_component` instead.
                let present = scene
                    .read_component_dyn(game_object, prototype, |_| ())
                    .is_some();
                if present {
                    return Err((
                        ErrorKind::BadRequest,
                        format!(
                            "{} already has component {}",
                            scene.name(game_object),
                            component
                        ),
                    ));
                }
                scene.bind_component_dyn(game_object, type_uuid);
                drop(registry);
                Ok(Some(serde_json::Value::Null))
            }
            Command::Select { objects } => {
                let scene = self.state.session.game.scenes.simulation_scene();
                let ids = objects
                    .iter()
                    .map(|selector| {
                        resolve_object(scene, selector).map(|game_object| scene.uuid(game_object))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                self.state.session.selection =
                    Selection::from_iter(SelectionType::GameObject, ids.into_iter());
                Ok(Some(serde_json::Value::Null))
            }

            Command::Pick {
                x,
                y,
                space,
                target,
            } => self.remote_pick(runtime, x, y, space, target),
            Command::SetSceneView { view } => {
                self.state.view.scene_renderer.options_mut().gbuffer_view = match view {
                    SceneView::Lit => None,
                    SceneView::Albedo => Some(GBufferView::Albedo),
                    SceneView::Normals => Some(GBufferView::Normals),
                    SceneView::Material => Some(GBufferView::Material),
                    SceneView::Emissive => Some(GBufferView::Emissive),
                };
                respond(SetSceneViewResponse { view })
            }
            Command::ViewportCamera { position, look_at } => {
                let camera = &mut self.state.view.camera;
                if let Some([x, y, z]) = position {
                    camera.transform.position = nalgebra_glm::vec3(x, y, z);
                }
                if let Some([x, y, z]) = look_at {
                    if !camera.look_at(&nalgebra_glm::vec3(x, y, z)) {
                        return Err((
                            ErrorKind::BadRequest,
                            "look_at is the camera's own position".into(),
                        ));
                    }
                }
                let transform = &camera.transform;
                let forward = transform.forward();
                respond(ViewportCameraResponse {
                    position: [
                        transform.position.x,
                        transform.position.y,
                        transform.position.z,
                    ],
                    forward: [forward.x, forward.y, forward.z],
                })
            }
            Command::FocusGame { grab } => {
                self.tree.make_active(|_, tile| {
                    matches!(tile, egui_tiles::Tile::Pane(pane) if *pane == PanelGame::name())
                });
                self.state.session.cursor_grabbed = grab;
                Ok(Some(serde_json::Value::Null))
            }

            Command::InjectInput { events } => {
                let buckets = compile_input_events(&events, runtime)?;
                let done_at_hook = runtime.schedule_events(buckets);
                runtime.pending.push(PendingOp::InputDrain {
                    slot: ResponseSlot { ..*slot },
                    done_at_hook,
                });
                Ok(None)
            }

            Command::Screenshot { target, path, size } => {
                self.remote_screenshot(ctx, runtime, slot, target, path, size)
            }
            Command::WaitFrames { frames } => {
                runtime.pending.push(PendingOp::WaitFrames {
                    slot: ResponseSlot { ..*slot },
                    done_at_frame: runtime.frame_index + frames.max(1) as u64,
                });
                Ok(None)
            }
            Command::SetProfilerCapture { enabled } => {
                calyx_engine::profiler::set_capture(enabled);
                respond(SetProfilerCaptureResponse { capturing: enabled })
            }
            Command::ReadProfile { frames } => {
                if !calyx_engine::profiler::COMPILED_IN {
                    return Err((
                        ErrorKind::BadRequest,
                        "this editor was built with --cfg calyx_no_profiling".to_string(),
                    ));
                }
                runtime.push_profile_read(ResponseSlot { ..*slot }, frames)?;
                Ok(None)
            }
        }
    }

    fn remote_info(&self, ctx: &egui::Context, runtime: &RemoteRuntime) -> CommandResult {
        let assemblies_loaded = self.project_manager.read().assemblies_loaded();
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

    /// The open prefab's asset path, file and dirty state, or `None` outside
    /// prefab mode.
    fn remote_prefab_state(&self) -> Option<PrefabState> {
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

    /// The asset id of the file at `path`.
    fn remote_asset_id(&self, path: PathBuf) -> Result<Uuid, (ErrorKind, String)> {
        let path = dunce::canonicalize(&path).map_err(|error| {
            (
                ErrorKind::NotFound,
                format!("asset file {}: {error}", path.display()),
            )
        })?;
        self.state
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
            })
    }

    /// The post-processing profile at `path`, loaded.
    fn remote_profile(
        &self,
        path: PathBuf,
    ) -> Result<AssetHandle<PostProcessProfile>, (ErrorKind, String)> {
        let asset_id = self.remote_asset_id(path)?;
        self.state
            .session
            .game
            .registries
            .assets()
            .load_by_id::<PostProcessProfile>(asset_id)
            .map_err(|error| (ErrorKind::BadRequest, error.to_string()))
    }

    /// The asset id of the prefab file at `path`.
    fn remote_prefab_asset(&self, path: PathBuf) -> Result<Uuid, (ErrorKind, String)> {
        let path = dunce::canonicalize(&path).map_err(|error| {
            (
                ErrorKind::NotFound,
                format!("prefab file {}: {error}", path.display()),
            )
        })?;
        self.state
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
            })
    }

    fn remote_open_prefab(&mut self, path: PathBuf) -> CommandResult {
        let asset_id = self.remote_prefab_asset(path)?;
        self.state
            .session
            .open_prefab(asset_id)
            .map_err(|error| (ErrorKind::BadRequest, error))?;
        respond(self.remote_prefab_state())
    }

    /// Opens the asset file at `path` through the open-asset dispatch, as a
    /// double-click in the content browser does, answering the unsaved-scene
    /// prompt with `unsaved_scene` when the open raises it.
    fn remote_open_asset(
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
            .state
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
        let mut outcome = self.state.open_asset(asset_id);
        if let (AssetOpenOutcome::Prompted, Some(answer)) = (&outcome, unsaved_scene) {
            if self.state.session.scene_switch.pending().is_some() {
                let answer = match answer {
                    UnsavedSceneAnswer::Save => SceneSwitchAnswer::Save,
                    UnsavedSceneAnswer::Discard => SceneSwitchAnswer::Discard,
                    UnsavedSceneAnswer::Cancel => SceneSwitchAnswer::Cancel,
                };
                // A remote client has no file picker to answer Save As with.
                outcome = self.state.session.answer_scene_prompt(answer, || None);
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
                .state
                .session
                .selection
                .first(SelectionType::Asset)
                .map(|id| id.to_string()),
            scene_file: scene_file(&self.state.session.game.scenes),
            scene_dirty: self.state.session.is_scene_dirty(),
            prefab: self.remote_prefab_state(),
        })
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

    fn remote_load_scene(&mut self, path: PathBuf) -> CommandResult {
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
        respond(LoadSceneResponse {
            scene_file: scene_file(scenes),
            object_count: scenes.current_scene().objects().count(),
        })
    }

    fn remote_save_scene(&mut self, path: Option<PathBuf>) -> CommandResult {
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

    fn remote_list_objects(&self) -> ListObjectsResponse {
        let scene = self.state.session.game.scenes.simulation_scene();
        let components = self.state.session.game.registries.components();
        let types = self.state.session.game.registries.types();
        let objects = scene
            .objects()
            .map(|game_object| ObjectSummary {
                id: scene.uuid(game_object).to_string(),
                name: scene.name(game_object),
                parent: scene
                    .parent(game_object)
                    .map(|parent| scene.uuid(parent).to_string()),
                components: object_component_names(scene, &components, &types, game_object),
            })
            .collect();
        ListObjectsResponse { objects }
    }

    fn remote_get_object(&self, selector: &str) -> CommandResult {
        let scene = self.state.session.game.scenes.simulation_scene();
        let game_object = resolve_object(scene, selector)?;
        let components = self.state.session.game.registries.components();
        let types = self.state.session.game.registries.types();
        respond(GetObjectResponse {
            id: scene.uuid(game_object).to_string(),
            name: scene.name(game_object),
            parent: scene
                .parent(game_object)
                .map(|parent| scene.uuid(parent).to_string()),
            local_transform: transform_data(&scene.transform(game_object)),
            world_transform: transform_data(&scene.world_transform(game_object)),
            components: object_component_names(scene, &components, &types, game_object),
            disabled_components: disabled_component_names(scene, &components, &types, game_object),
            prefab_link: scene.prefab_link(game_object).map(|link| PrefabLinkData {
                prefab: link.prefab.to_string(),
                object: link.object.to_string(),
            }),
        })
    }

    fn remote_get_component(&self, object: &str, component: &str) -> CommandResult {
        let type_uuid = resolve_component_type(&self.state, component)?;
        let scene = self.state.session.game.scenes.simulation_scene();
        let game_object = resolve_object(scene, object)?;
        let registry = self.state.session.game.registries.components();
        let prototype = registry.component(type_uuid).ok_or_else(|| {
            (
                ErrorKind::NotFound,
                format!("unknown component {type_uuid}"),
            )
        })?;
        let serialized = scene
            .read_component_dyn(game_object, prototype, |instance| instance.serialize())
            .ok_or_else(|| {
                (
                    ErrorKind::NotFound,
                    format!("object has no {component} component"),
                )
            })?;
        serialized
            .map(Some)
            .ok_or_else(|| (ErrorKind::Internal, "component is not serializable".into()))
    }

    fn remote_get_component_enabled(&self, object: &str, component: &str) -> CommandResult {
        let type_uuid = resolve_component_type(&self.state, component)?;
        let scene = self.state.session.game.scenes.simulation_scene();
        let game_object = resolve_object(scene, object)?;
        let registry = self.state.session.game.registries.components();
        let prototype = registry.component(type_uuid).ok_or_else(|| {
            (
                ErrorKind::NotFound,
                format!("unknown component {type_uuid}"),
            )
        })?;
        if scene
            .read_component_dyn(game_object, prototype, |_| ())
            .is_none()
        {
            return Err((
                ErrorKind::NotFound,
                format!("object has no {component} component"),
            ));
        }
        respond(ComponentEnabledResponse {
            enabled: scene.is_component_enabled_dyn(game_object, prototype),
        })
    }

    fn remote_set_component_enabled(
        &mut self,
        object: &str,
        component: &str,
        enabled: bool,
    ) -> CommandResult {
        let type_uuid = resolve_component_type(&self.state, component)?;
        ensure_can_disable(
            &self.state.session.game.registries.components(),
            type_uuid,
            component,
        )?;
        let scene = self.state.session.game.scenes.simulation_scene_mut();
        let game_object = resolve_object(scene, object)?;
        if !scene.set_component_enabled_dyn(game_object, type_uuid, enabled) {
            return Err((
                ErrorKind::NotFound,
                format!("object has no {component} component"),
            ));
        }
        Ok(Some(serde_json::Value::Null))
    }

    fn remote_list_component_types(&self) -> ListComponentTypesResponse {
        let components = self.state.session.game.registries.components();
        let types = self.state.session.game.registries.types();
        let component_types = components
            .components()
            .map(|(uuid, _)| ComponentTypeEntry {
                uuid: uuid.to_string(),
                name: component_type_name(&types, *uuid),
            })
            .collect();
        ListComponentTypesResponse { component_types }
    }

    fn remote_set_component(
        &mut self,
        object: &str,
        component: &str,
        value: &serde_json::Value,
    ) -> CommandResult {
        let type_uuid = resolve_component_type(&self.state, component)?;
        let registry = self.state.session.game.registries.components();
        let prototype = registry.component(type_uuid).ok_or_else(|| {
            (
                ErrorKind::NotFound,
                format!("unknown component {type_uuid}"),
            )
        })?;
        let scene = self.state.session.game.scenes.simulation_scene_mut();
        let game_object = resolve_object(scene, object)?;

        set_component_value(scene, game_object, type_uuid, prototype, value)
    }

    fn remote_set_transform(
        &mut self,
        object: &str,
        position: Option<[f32; 3]>,
        rotation_euler_deg: Option<[f32; 3]>,
        scale: Option<[f32; 3]>,
        space: TransformSpace,
    ) -> CommandResult {
        let scene = self.state.session.game.scenes.simulation_scene_mut();
        let game_object = resolve_object(scene, object)?;
        let mut transform = match space {
            TransformSpace::Local => scene.transform(game_object),
            TransformSpace::World => scene.world_transform(game_object),
        };
        apply_transform_parts(&mut transform, [position, rotation_euler_deg, scale]);
        match space {
            TransformSpace::Local => scene.set_transform(game_object, &transform.matrix()),
            TransformSpace::World => scene.set_world_transform(game_object, transform.matrix()),
        }
        respond(transform_data(&transform))
    }

    fn remote_create_object(&mut self, name: String, parent: Option<String>) -> CommandResult {
        let scene = self.state.session.game.scenes.simulation_scene_mut();
        let parent = parent
            .map(|selector| resolve_object(scene, &selector))
            .transpose()?;
        let id = ComponentID {
            name,
            ..Default::default()
        };
        let game_object = scene.create(Some(id), parent);
        let uuid = scene.uuid(game_object);
        respond(CreateObjectResponse {
            id: uuid.to_string(),
        })
    }

    fn remote_query_panels(
        &self,
        ctx: &egui::Context,
        runtime: &RemoteRuntime,
    ) -> QueryPanelsResponse {
        let inner_rect = ctx.input(|input| input.viewport().inner_rect);
        QueryPanelsResponse {
            pixels_per_point: ctx.pixels_per_point(),
            window_inner_rect: inner_rect.map(panel_rect),
            panels: PanelRects {
                game: runtime.last_game_rect.map(panel_rect),
                viewport: runtime.last_viewport_rect.map(panel_rect),
            },
            frame_index: runtime.frame_index,
        }
    }

    fn remote_pick(
        &mut self,
        runtime: &RemoteRuntime,
        x: f32,
        y: f32,
        space: CoordSpace,
        target: PickTarget,
    ) -> CommandResult {
        let panel_rect = match target {
            PickTarget::Viewport => runtime.last_viewport_rect,
            PickTarget::Game => runtime.last_game_rect,
        };
        let renderer = match target {
            PickTarget::Viewport => &mut self.state.view.scene_renderer,
            PickTarget::Game => &mut self.state.view.game_renderer,
        };
        let (width, height) = renderer.scene_texture_size();
        if width == 0 || height == 0 {
            return Err((ErrorKind::BadRequest, "render target has no size".into()));
        }
        let (norm_x, norm_y) = match space {
            CoordSpace::Window => {
                let Some(rect) = panel_rect else {
                    return Err((
                        ErrorKind::BadRequest,
                        "panel rect unknown; is the tab visible?".into(),
                    ));
                };
                (
                    (x - rect.left()) / rect.width(),
                    (y - rect.top()) / rect.height(),
                )
            }
            CoordSpace::Game | CoordSpace::Viewport => (x, y),
        };
        let pixel_x = (norm_x.clamp(0.0, 0.999_999) * width as f32).floor() as u32;
        let pixel_y = (norm_y.clamp(0.0, 0.999_999) * height as f32).floor() as u32;
        let picked = renderer.pick_game_object(pixel_x, pixel_y);
        let scene = self.state.session.game.scenes.simulation_scene();
        respond(PickResponse {
            object: picked.map(|id| id.to_string()),
            name: picked
                .and_then(|id| scene.find(id))
                .map(|go| scene.name(go)),
            pixel: [pixel_x, pixel_y],
        })
    }

    fn remote_screenshot(
        &mut self,
        ctx: &egui::Context,
        runtime: &mut RemoteRuntime,
        slot: &ResponseSlot,
        target: CaptureTarget,
        path: PathBuf,
        size: Option<[u32; 2]>,
    ) -> CommandResult {
        if size.is_some() && target != CaptureTarget::Game {
            return Err((
                ErrorKind::BadRequest,
                "a capture size is only for the game target; use `--target game`".to_string(),
            ));
        }
        match target {
            CaptureTarget::Window => {
                runtime
                    .pending_window_shots
                    .push(super::runtime::WindowShot {
                        slot: ResponseSlot { ..*slot },
                        path,
                    });
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new((
                    slot.client,
                    slot.request_id,
                ))));
                Ok(None)
            }
            CaptureTarget::Game | CaptureTarget::Viewport => {
                let mut hud = None;
                if target == CaptureTarget::Game {
                    let requested = size.map(|[width, height]| (width, height));
                    let rendered = self.render_game_view_for_capture(ctx, requested)?;
                    // A capture at the Game tab's size stays the render
                    // texture alone; one at a requested size stands in for
                    // the Game tab, so it gets the HUD too.
                    if let Some(size) = rendered.filter(|_| requested.is_some()) {
                        hud = runtime
                            .hud_capture
                            .paint(
                                self.state.session.game.registries.render_context(),
                                self.state.session.game.scenes.simulation_scene(),
                                size,
                                ctx.pixels_per_point(),
                            )
                            .map_err(|message| (ErrorKind::Internal, message))?;
                    }
                }
                let renderer = match target {
                    CaptureTarget::Game => &self.state.view.game_renderer,
                    _ => &self.state.view.scene_renderer,
                };
                let readback = renderer.submit_scene_texture_readback().ok_or_else(|| {
                    (
                        ErrorKind::BadRequest,
                        "render target has no size yet".to_string(),
                    )
                })?;
                runtime.push_texture_shot(ResponseSlot { ..*slot }, path, readback, hud);
                Ok(None)
            }
        }
    }
}

impl EditorApp {
    /// Renders the game view now at the `requested` size, or, without one,
    /// when the Game tab has not been laid out since the editor started, so
    /// a game capture works without the tab. Once the tab has been shown, the
    /// game view is rendered every frame at its size, whether the tab is
    /// active or not. The views render after remote commands, so the tab
    /// never shows a view rendered here at a requested size. Returns the size
    /// rendered at, or `None` when the view rendered for the tab is current.
    fn render_game_view_for_capture(
        &mut self,
        ctx: &egui::Context,
        requested: Option<(u32, u32)>,
    ) -> Result<Option<(u32, u32)>, (ErrorKind, String)> {
        let device_limit = self
            .state
            .session
            .game
            .registries
            .render_context()
            .device()
            .limits()
            .max_texture_dimension_2d;
        let Some(size) = game_capture_size(
            requested,
            Self::game_physical_size(ctx, self.state.view.game_size),
            Self::get_physical_size(ctx, self.state.view.viewport_size),
            Self::get_physical_size(ctx, (1.0, 1.0)),
            MAX_GAME_CAPTURE_DIMENSION.min(device_limit),
        )?
        else {
            return Ok(None);
        };
        let state = self.state.as_mut();
        let scene = state.session.game.scenes.simulation_scene();
        let particles = Some(&state.session.game.particles);
        // Remote commands may have changed the scene since the views last
        // collected its draws this frame.
        state.view.draws.collect(scene);
        if !Self::render_game_view(
            &mut state.view.game_renderer,
            &state.view.draws,
            scene,
            particles,
            size,
        ) {
            return Err((
                ErrorKind::BadRequest,
                "the scene has no enabled camera to render the game view from".to_string(),
            ));
        }
        Ok(Some(size))
    }
}

/// The largest width or height a game capture renders at, unless the GPU's
/// texture limit is lower.
const MAX_GAME_CAPTURE_DIMENSION: u32 = 8192;

/// The size to render the game view at for a capture: the `requested` size,
/// which must have 2 to `max_dimension` pixels on each side. Without one,
/// from the physical sizes of the Game panel, the Scene viewport and the
/// window: `None` when the Game panel has a size, so the game view is
/// already rendered each frame, else the Scene viewport's size, which the
/// Game tab shares by default, or the window's.
fn game_capture_size(
    requested: Option<(u32, u32)>,
    game_panel: (u32, u32),
    viewport: (u32, u32),
    window: (u32, u32),
    max_dimension: u32,
) -> Result<Option<(u32, u32)>, (ErrorKind, String)> {
    if let Some((width, height)) = requested {
        let in_range = |side: u32| (2..=max_dimension).contains(&side);
        if !in_range(width) || !in_range(height) {
            return Err((
                ErrorKind::BadRequest,
                format!(
                    "cannot capture the game view at {width}x{height}: width and height must each be 2 to {max_dimension} pixels"
                ),
            ));
        }
        return Ok(Some((width, height)));
    }
    let renderable = |(width, height): (u32, u32)| width > 1 && height > 1;
    if renderable(game_panel) {
        return Ok(None);
    }
    [viewport, window]
        .into_iter()
        .find(|size| renderable(*size))
        .map(Some)
        .ok_or_else(|| {
            (
                ErrorKind::BadRequest,
                "the game view has no size to render at yet; run `calyx_ctl focus-game`, then `calyx_ctl wait --frames 2`, and capture again"
                    .to_string(),
            )
        })
}

/// Replaces `game_object`'s `prototype` component with `value`. A
/// [`ComponentID`] value must keep the object's id, which the scene keeps
/// read-only.
fn set_component_value(
    scene: &mut Scene,
    game_object: GameObject,
    type_uuid: Uuid,
    prototype: &dyn Component,
    value: &serde_json::Value,
) -> CommandResult {
    // The scene puts the object's id back after any write, so a value that
    // omits the id still keeps it; a value naming another id is a mistake
    // the client hears about.
    let indexed_id = (type_uuid == ComponentID::type_uuid()).then(|| scene.uuid(game_object));
    if let Some(indexed_id) = indexed_id {
        let requested = value.get("id").and_then(serde_json::Value::as_str);
        if let Some(requested) = requested {
            if requested.parse::<Uuid>() != Ok(indexed_id) {
                return Err((
                    ErrorKind::BadRequest,
                    format!("game object ids are immutable; expected {indexed_id}"),
                ));
            }
        }
    }

    let Some(deserialized) = scene.write_component_dyn(game_object, prototype, |instance| {
        instance.deserialize_in_place(value)
    }) else {
        return Err((
            ErrorKind::NotFound,
            format!("object has no {} component", prototype.type_name()),
        ));
    };
    if !deserialized {
        return Err((
            ErrorKind::BadRequest,
            "value does not deserialize into the component type".into(),
        ));
    }
    Ok(Some(serde_json::Value::Null))
}

/// Deletes `game_object` and its descendants immediately and returns their
/// ids. `Scene::delete` only queues the removal, and a snapshot taken before
/// the end-of-frame flush still contains the object, so the undo entry for the
/// command would record no change.
fn delete_now(scene: &mut Scene, game_object: GameObject) -> Vec<Uuid> {
    let removed = scene
        .descendants(game_object)
        .map(|object| scene.uuid(object))
        .collect();
    scene.delete(game_object);
    scene.flush_deletes();
    removed
}

/// The parts of a transform a command gives: position, rotation as XYZ Euler
/// angles in degrees, and scale, each left as it is when `None`.
type TransformParts = [Option<[f32; 3]>; 3];

/// Overwrites the parts of `transform` that `parts` gives.
fn apply_transform_parts(
    transform: &mut calyx_engine::math::Transform,
    [position, rotation_euler_deg, scale]: TransformParts,
) {
    if let Some([x, y, z]) = position {
        transform.position = Vec3::new(x, y, z);
    }
    if let Some([x, y, z]) = rotation_euler_deg {
        transform.rotation =
            UnitQuaternion::from_euler_angles(x.to_radians(), y.to_radians(), z.to_radians());
    }
    if let Some([x, y, z]) = scale {
        transform.scale = Vec3::new(x, y, z);
    }
}

/// Instantiates the prefab asset `asset_id` through `edit`, linked to the
/// prefab, under the object `parent` selects or at the scene root, then
/// overwrites the parts of the instance root's local transform that `local`
/// gives. Responds with the instance root's [`ObjectPlacement`].
fn instantiate_prefab_under(
    edit: &mut SceneEdit,
    game: &mut GameContext,
    asset_id: Uuid,
    parent: Option<&str>,
    local: TransformParts,
) -> Result<ObjectPlacement, (ErrorKind, String)> {
    let parent = parent
        .map(|selector| resolve_object(game.scenes.simulation_scene(), selector))
        .transpose()?;
    let id = prefab_instances::instantiate_prefab_under(edit, game, asset_id, parent)
        .map_err(|error| (ErrorKind::BadRequest, error))?;
    let scene = edit.scene_mut(game);
    let instance = scene.find(id).ok_or_else(|| {
        (
            ErrorKind::Internal,
            format!("the instance {id} is missing from the scene"),
        )
    })?;
    if local.iter().any(Option::is_some) {
        let mut transform = scene.transform(instance);
        apply_transform_parts(&mut transform, local);
        scene.set_transform(instance, &transform.matrix());
    }
    Ok(object_placement(scene, instance))
}

/// Moves the object `object` selects under the object `parent` selects, or
/// to the scene root, after the new parent's children, keeping its world
/// transform. Refuses a parent inside the object's own subtree, a parent with
/// zero scale on an axis, and a parent under which the object's world
/// transform would need shear.
fn set_parent_keeping_world(
    scene: &mut Scene,
    object: &str,
    parent: Option<&str>,
) -> CommandResult {
    let game_object = resolve_object(scene, object)?;
    let new_parent = parent
        .map(|selector| resolve_object(scene, selector))
        .transpose()?;
    if let Some(new_parent) = new_parent {
        if scene.is_descendant(game_object, new_parent) {
            let reason = if new_parent == game_object {
                "itself".to_string()
            } else {
                format!("{:?}, which is inside it", scene.name(new_parent))
            };
            return Err((
                ErrorKind::BadRequest,
                format!("cannot parent {:?} under {reason}", scene.name(game_object)),
            ));
        }
    }
    // A local transform holds no shear, so under a parent with non-uniform
    // scale an object turned off the parent's axes cannot keep its world
    // transform. Check before the hierarchy changes.
    let target = new_parent.unwrap_or_else(|| scene.root());
    let parent_world = scene.world_transform(target);
    // A parent scaled to zero on an axis has no inverse: everything under it
    // is flattened.
    if parent_world.scale.iter().any(|scale| scale.abs() < 1e-6) {
        return Err((
            ErrorKind::BadRequest,
            format!(
                "cannot parent {:?} under {:?} keeping its world transform: the parent has \
                 zero scale on an axis",
                scene.name(game_object),
                scene.name(target)
            ),
        ));
    }
    let world = scene.world_transform(game_object).matrix();
    let local = calyx_engine::math::Transform::from(&(parent_world.inverse_matrix() * world));
    let kept = parent_world.matrix() * local.matrix();
    // Each column, the object's three world axes and its position, is
    // compared against its own length, so neither a long axis nor a distant
    // position can hide a deformation of the others. The position also
    // allows for the rounding of the parent's own position. Written so a
    // non-finite difference is refused too.
    let error = kept - world;
    let parent_distance = parent_world.position.norm();
    let kept_exactly = (0..4).all(|column| {
        let error = error.fixed_view::<3, 1>(0, column).norm();
        let mut length = world.fixed_view::<3, 1>(0, column).norm();
        if column == 3 {
            length = length.max(parent_distance);
        }
        error <= 1e-4 * length + 1e-6
    });
    let finite = local.matrix().iter().all(|value| value.is_finite());
    if !finite || !kept_exactly {
        return Err((
            ErrorKind::BadRequest,
            format!(
                "cannot parent {:?} under {:?} keeping its world transform: the parent's \
                 non-uniform scale would shear it",
                scene.name(game_object),
                scene.name(target)
            ),
        ));
    }
    scene
        .set_parent(game_object, new_parent)
        .map_err(|error| (ErrorKind::BadRequest, error.to_string()))?;
    scene.set_transform(game_object, &local.matrix());
    respond(object_placement(scene, game_object))
}

/// An object's id, its parent's id (the scene root's at the top level, as
/// `get_object` reports it), and its local and world transforms.
fn object_placement(scene: &Scene, game_object: GameObject) -> ObjectPlacement {
    ObjectPlacement {
        id: scene.uuid(game_object).to_string(),
        parent: scene
            .parent_uuid(game_object)
            .map(|parent| parent.to_string()),
        local_transform: transform_data(&scene.transform(game_object)),
        world_transform: transform_data(&scene.world_transform(game_object)),
    }
}

/// The open scene's file, if it has one.
fn scene_file(scenes: &calyx_engine::scene::SceneManager) -> Option<String> {
    scenes
        .current_scene_meta()
        .file
        .as_ref()
        .map(|file| file.display().to_string())
}

/// `profile` as its file holds it. An entry `set_post_process_profile`
/// skipped is not in it.
fn profile_json(profile: &PostProcessProfile) -> Result<serde_json::Value, (ErrorKind, String)> {
    serde_json::to_value(profile).map_err(|error| (ErrorKind::Internal, error.to_string()))
}

/// Names the undo entry of a command that edits the scene, or returns `None`
/// for one that does not.
fn scene_edit_label(command: &Command) -> Option<&'static str> {
    match command {
        Command::SetComponent { .. } => Some("Remote set component"),
        Command::SetTransform { .. } => Some("Remote set transform"),
        Command::CreateObject { .. } => Some("Remote create game object"),
        Command::DeleteObject { .. } => Some("Remote delete game object"),
        Command::SetParent { .. } => Some("Remote set parent"),
        Command::AddComponent { .. } => Some("Remote add component"),
        Command::SetComponentEnabled { enabled: true, .. } => Some("Remote enable component"),
        Command::SetComponentEnabled { enabled: false, .. } => Some("Remote disable component"),
        _ => None,
    }
}

fn panel_rect(rect: egui::Rect) -> PanelRect {
    PanelRect {
        min: [rect.min.x, rect.min.y],
        max: [rect.max.x, rect.max.y],
        size: [rect.width(), rect.height()],
    }
}

fn transform_data(transform: &calyx_engine::math::Transform) -> TransformData {
    let (roll, pitch, yaw) = transform.rotation.euler_angles();
    TransformData {
        position: [
            transform.position.x,
            transform.position.y,
            transform.position.z,
        ],
        rotation_quat: [
            transform.rotation.i,
            transform.rotation.j,
            transform.rotation.k,
            transform.rotation.w,
        ],
        rotation_euler_deg: [roll.to_degrees(), pitch.to_degrees(), yaw.to_degrees()],
        scale: [transform.scale.x, transform.scale.y, transform.scale.z],
    }
}

/// Resolves a game-object selector (UUID or name) against `scene`.
fn resolve_object(scene: &Scene, selector: &str) -> Result<GameObject, (ErrorKind, String)> {
    if let Ok(uuid) = Uuid::parse_str(selector) {
        return scene.find(uuid).ok_or_else(|| {
            (
                ErrorKind::NotFound,
                format!("no game object with id {uuid}"),
            )
        });
    }
    let mut matches = scene
        .objects()
        .filter(|game_object| scene.name(*game_object) == selector);
    let Some(first) = matches.next() else {
        return Err((
            ErrorKind::NotFound,
            format!("no game object named {selector:?}"),
        ));
    };
    if matches.next().is_some() {
        return Err((
            ErrorKind::Ambiguous,
            format!("multiple game objects named {selector:?}; use a UUID"),
        ));
    }
    Ok(first)
}

/// Resolves a component-type selector (UUID or type name) against the
/// component registry.
fn resolve_component_type(
    state: &EditorAppState,
    selector: &str,
) -> Result<Uuid, (ErrorKind, String)> {
    let components = state.session.game.registries.components();
    if let Ok(uuid) = Uuid::parse_str(selector) {
        if components.component(uuid).is_some() {
            return Ok(uuid);
        }
        return Err((
            ErrorKind::NotFound,
            format!("no component type with uuid {uuid}"),
        ));
    }
    let types = state.session.game.registries.types();
    let mut matches = components.components().filter(|(uuid, _)| {
        let name = component_type_name(&types, **uuid);
        name == selector || name.rsplit("::").next() == Some(selector)
    });
    let Some((first, _)) = matches.next() else {
        return Err((
            ErrorKind::NotFound,
            format!("no component type named {selector:?}"),
        ));
    };
    let first = *first;
    if matches.next().is_some() {
        return Err((
            ErrorKind::Ambiguous,
            format!("multiple component types named {selector:?}; use a UUID"),
        ));
    }
    Ok(first)
}

/// Returns the type names of the registered components on `game_object`.
fn object_component_names(
    scene: &Scene,
    components: &calyx_engine::component::ComponentTypeRegistry,
    types: &calyx_engine::reflect::type_registry::TypeRegistry,
    game_object: GameObject,
) -> Vec<String> {
    let component_types = scene.component_types(game_object);
    components
        .components()
        .filter(|(_, component)| component_types.contains(&component.component_type_id()))
        .map(|(uuid, _)| component_type_name(types, *uuid))
        .collect()
}

/// Returns the type names of the registered components `game_object` holds
/// disabled.
fn disabled_component_names(
    scene: &Scene,
    components: &calyx_engine::component::ComponentTypeRegistry,
    types: &calyx_engine::reflect::type_registry::TypeRegistry,
    game_object: GameObject,
) -> Vec<String> {
    let component_types = scene.component_types(game_object);
    components
        .components()
        .filter(|(_, component)| {
            component_types.contains(&component.component_type_id())
                && !scene.is_component_enabled_dyn(game_object, component.as_ref())
        })
        .map(|(uuid, _)| component_type_name(types, *uuid))
        .collect()
}

fn component_type_name(
    types: &calyx_engine::reflect::type_registry::TypeRegistry,
    uuid: Uuid,
) -> String {
    use calyx_engine::reflect::TypeInfo;
    let name = types.type_info_by_id(uuid).and_then(|info| match info {
        TypeInfo::Struct(info) => Some(info.type_name),
        TypeInfo::Enum(info) => Some(info.type_name),
        TypeInfo::List(info) => Some(info.type_name),
        _ => None,
    });
    name.map(str::to_owned).unwrap_or_else(|| uuid.to_string())
}

/// Compiles an input script into per-frame egui event buckets. Bucket `i` is
/// delivered `i + 1` frames from now.
fn compile_input_events(
    events: &[InputEventSpec],
    runtime: &RemoteRuntime,
) -> Result<Vec<Vec<egui::Event>>, (ErrorKind, String)> {
    let mut buckets: Vec<Vec<egui::Event>> = Vec::new();
    let mut cursor = 0usize;

    /// One bucket is allocated per frame the script spans, so an unbounded
    /// wait or hold would allocate billions of vectors on the main thread.
    const MAX_SCHEDULE_FRAMES: usize = 36_000; // ten minutes at 60 fps

    fn too_long(frames: usize) -> (ErrorKind, String) {
        (
            ErrorKind::BadRequest,
            format!("input script spans {frames} frames; the limit is {MAX_SCHEDULE_FRAMES}"),
        )
    }

    fn bucket(
        buckets: &mut Vec<Vec<egui::Event>>,
        index: usize,
    ) -> Result<&mut Vec<egui::Event>, (ErrorKind, String)> {
        if index >= MAX_SCHEDULE_FRAMES {
            return Err(too_long(index.saturating_add(1)));
        }
        if buckets.len() <= index {
            buckets.resize_with(index + 1, Vec::new);
        }
        Ok(&mut buckets[index])
    }

    let resolve_pos = |x: f32,
                       y: f32,
                       space: CoordSpace|
     -> Result<egui::Pos2, (ErrorKind, String)> {
        let rect = match space {
            CoordSpace::Window => return Ok(egui::pos2(x, y)),
            CoordSpace::Game => runtime.last_game_rect,
            CoordSpace::Viewport => runtime.last_viewport_rect,
        };
        let Some(rect) = rect else {
            return Err((
                ErrorKind::BadRequest,
                format!(
                    "{space:?} panel rect unknown; focus the tab (e.g. focus_game) and wait a frame first"
                ),
            ));
        };
        Ok(egui::pos2(
            rect.left() + x * rect.width(),
            rect.top() + y * rect.height(),
        ))
    };

    for event in events {
        match event {
            InputEventSpec::KeyDown { key, modifiers } => {
                let key = parse_key(key)?;
                bucket(&mut buckets, cursor)?.push(key_event(key, true, modifiers));
            }
            InputEventSpec::KeyUp { key, modifiers } => {
                let key = parse_key(key)?;
                bucket(&mut buckets, cursor)?.push(key_event(key, false, modifiers));
            }
            InputEventSpec::KeyPress { key, hold_frames } => {
                let key = parse_key(key)?;
                let hold = hold_frames.unwrap_or(1).max(1) as usize;
                let release = cursor.saturating_add(hold);
                bucket(&mut buckets, cursor)?.push(key_event(key, true, &None));
                bucket(&mut buckets, release)?.push(key_event(key, false, &None));
            }
            InputEventSpec::Text { text } => {
                bucket(&mut buckets, cursor)?.push(egui::Event::Text(text.clone()));
            }
            InputEventSpec::PointerMove { x, y, space } => {
                let pos = resolve_pos(*x, *y, *space)?;
                bucket(&mut buckets, cursor)?.push(egui::Event::PointerMoved(pos));
            }
            InputEventSpec::PointerDown {
                x,
                y,
                button,
                space,
            } => {
                let pos = resolve_pos(*x, *y, *space)?;
                let events = bucket(&mut buckets, cursor)?;
                events.push(egui::Event::PointerMoved(pos));
                events.push(pointer_button_event(pos, *button, true));
            }
            InputEventSpec::PointerUp {
                x,
                y,
                button,
                space,
            } => {
                let pos = resolve_pos(*x, *y, *space)?;
                let events = bucket(&mut buckets, cursor)?;
                events.push(egui::Event::PointerMoved(pos));
                events.push(pointer_button_event(pos, *button, false));
            }
            InputEventSpec::Click {
                x,
                y,
                button,
                space,
            } => {
                let pos = resolve_pos(*x, *y, *space)?;
                let events = bucket(&mut buckets, cursor)?;
                events.push(egui::Event::PointerMoved(pos));
                events.push(pointer_button_event(pos, *button, true));
                bucket(&mut buckets, cursor.saturating_add(1))?
                    .push(pointer_button_event(pos, *button, false));
            }
            InputEventSpec::Scroll { dx, dy } => {
                bucket(&mut buckets, cursor)?.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(*dx, *dy),
                    modifiers: egui::Modifiers::default(),
                });
            }
            InputEventSpec::Wait { frames } => {
                cursor = cursor.saturating_add(*frames as usize);
                if cursor > MAX_SCHEDULE_FRAMES {
                    return Err(too_long(cursor));
                }
            }
        }
    }

    // A trailing wait should still delay the inject_input response.
    if buckets.len() < cursor {
        buckets.resize_with(cursor, Vec::new);
    }
    Ok(buckets)
}

fn parse_key(name: &str) -> Result<egui::Key, (ErrorKind, String)> {
    egui::Key::from_name(name).ok_or_else(|| {
        (
            ErrorKind::BadRequest,
            format!("unknown key {name:?}; use egui key names like \"W\" or \"Space\""),
        )
    })
}

fn key_event(key: egui::Key, pressed: bool, modifiers: &Option<ModifiersSpec>) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: modifiers.map(egui_modifiers).unwrap_or_default(),
    }
}

fn egui_modifiers(modifiers: ModifiersSpec) -> egui::Modifiers {
    egui::Modifiers {
        alt: modifiers.alt,
        ctrl: modifiers.ctrl,
        shift: modifiers.shift,
        mac_cmd: false,
        command: modifiers.ctrl,
    }
}

fn pointer_button_event(pos: egui::Pos2, button: PointerButtonSpec, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: match button {
            PointerButtonSpec::Primary => egui::PointerButton::Primary,
            PointerButtonSpec::Secondary => egui::PointerButton::Secondary,
            PointerButtonSpec::Middle => egui::PointerButton::Middle,
        },
        pressed,
        modifiers: egui::Modifiers::default(),
    }
}

/// Refuses, as a bad request, a component type `component` (type UUID
/// `type_uuid`) that does not opt in to disabling.
fn ensure_can_disable(
    registry: &ComponentTypeRegistry,
    type_uuid: Uuid,
    component: &str,
) -> Result<(), (ErrorKind, String)> {
    if registry.can_disable(type_uuid) {
        return Ok(());
    }
    Err((
        ErrorKind::BadRequest,
        format!(
            "{component} cannot be disabled: only components whose systems honor the enabled state support it"
        ),
    ))
}

#[cfg(test)]
mod tests;
