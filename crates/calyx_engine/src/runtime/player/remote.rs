//! The commands a remote client can run on the player.

use std::path::{Path, PathBuf};

mod capture;

use self::capture::PlayerCapture;
use super::game::RunState;
use super::is_for_developers;
use crate::context::GameContext;
use crate::remote::{
    get_component, get_object, list_objects, parse_error_response, remote_config_from_env, respond,
    set_profiler_capture, CommandResult, Incoming, RemoteConfig, RemoteRuntime, RemoteServer,
    ResponseSlot, REMOTE_PORT_ENV,
};
use calyx_project::package::BuildKind;
use calyx_remote_protocol::response::{InfoResponse, InputDebug};
use calyx_remote_protocol::{Command, CoordSpace, ErrorKind, RemoteHost};
use egui::{Context, Rect};

/// Remote control of one player.
pub(super) struct PlayerRemote {
    runtime: RemoteRuntime,
    project_directory: PathBuf,
    /// The rect of the game view in egui points, once a frame has shown it.
    view: Option<Rect>,
    capture: PlayerCapture,
    headless: bool,
}

impl PlayerRemote {
    /// Starts the server when the environment asks for one and `package`, the
    /// kind of package the player runs from, allows it. A `headless` player's
    /// game only advances in the frames a command waits for.
    pub fn from_env(
        package: Option<BuildKind>,
        project_directory: PathBuf,
        headless: bool,
    ) -> Option<Self> {
        let requested = std::env::var_os(REMOTE_PORT_ENV).is_some();
        if !requested || !allows_remote_control(package) {
            return None;
        }
        let config = remote_config_from_env(RemoteHost::Player, &project_directory)?;
        Self::start(config, project_directory, headless)
            .inspect_err(|error| log::error!("Failed to start remote control server: {error}"))
            .ok()
    }

    pub fn start(
        config: RemoteConfig,
        project_directory: PathBuf,
        headless: bool,
    ) -> std::io::Result<Self> {
        Ok(Self {
            runtime: RemoteRuntime::new(RemoteServer::start(config)?),
            project_directory,
            view: None,
            capture: PlayerCapture::default(),
            headless,
        })
    }

    pub fn is_headless(&self) -> bool {
        self.headless
    }

    pub fn inject_scheduled_events(&mut self, raw_input: &mut egui::RawInput) {
        self.runtime.inject_scheduled_events(raw_input);
    }

    /// Runs the commands received since the last call.
    pub fn run_commands(&mut self, ctx: &Context, game: &GameContext, state: &mut RunState) {
        for message in self.runtime.server.drain() {
            match message {
                Incoming::Request(client, request) => {
                    let slot = ResponseSlot {
                        client,
                        request_id: request.id,
                    };
                    log::debug!("Remote command from client {client}: {:?}", request.command);
                    let result = self.run(ctx, game, state, &slot, request.command);
                    self.runtime.answer(&slot, result);
                }
                Incoming::ParseError(client, message) => {
                    let response = parse_error_response(message);
                    self.runtime.server.respond(client, &response);
                }
                Incoming::Disconnected(client) => {
                    // Only a step's completion would have paused the game.
                    state.paused |= self.runtime.drop_client(client);
                }
            }
        }
        self.pause_between_commands(state);
    }

    /// Runs a headless game exactly while a command waits for its frames.
    fn pause_between_commands(&self, state: &mut RunState) {
        if self.headless {
            state.paused = !self.runtime.awaits_frames();
        }
    }

    /// Ends a frame that showed the game in `view`, and answers the commands
    /// that waited for it.
    pub fn finish_frame(&mut self, game: &GameContext, view: Rect, state: &mut RunState) {
        self.view = Some(view);
        self.runtime.frame_index += 1;
        state.paused |= self
            .runtime
            .poll_pending(game.registries.render_context(), !state.paused);
        self.pause_between_commands(state);
    }

    /// Answers the captures that are done, between frames.
    pub fn finish_captures(&mut self, game: &GameContext) {
        self.runtime
            .poll_pending(game.registries.render_context(), false);
    }

    fn run(
        &mut self,
        ctx: &Context,
        game: &GameContext,
        state: &mut RunState,
        slot: &ResponseSlot,
        command: Command,
    ) -> CommandResult {
        let scene = game.scenes.current_scene();
        match command {
            Command::Ping => {}
            Command::Info => return respond(self.info(ctx, game, state.paused)),
            Command::Shutdown => state.quit = true,
            Command::Play { scene: Some(_) } => {
                return Err((
                    ErrorKind::Unsupported,
                    format!(
                        "the player cannot switch scenes; start it with {} set to the scene",
                        super::SCENE_ENV
                    ),
                ))
            }
            Command::Play { scene: None } if self.headless => {
                return Err((
                    ErrorKind::Unsupported,
                    "a headless game only advances in the frames that step, wait and input run"
                        .to_string(),
                ))
            }
            Command::Play { scene: None } => state.paused = false,
            Command::Pause => {
                self.runtime
                    .cancel_pending_steps("the game was paused before the step finished");
                state.paused = true;
            }
            Command::StepFrames { frames } => {
                self.runtime.step_frames(slot, frames)?;
                state.paused = false;
                return Ok(None);
            }
            Command::WaitFrames { frames } => return self.runtime.wait_frames(slot, frames),
            Command::ListObjects => return list_objects(scene, &game.registries),
            Command::GetObject { object } => return get_object(scene, &game.registries, &object),
            Command::GetComponent { object, component } => {
                return get_component(scene, &game.registries, &object, &component)
            }
            Command::InjectInput { events } => {
                let view = self.view;
                return self
                    .runtime
                    .inject_input(slot, &events, |space| view_rect(space, view));
            }
            Command::Screenshot { target, path, size } => {
                let window = self.view.map(|view| view.size() * ctx.pixels_per_point());
                let window = window.map(|size| (size.x as u32, size.y as u32));
                let (readback, hud) =
                    self.capture
                        .take(game, target, size, window, ctx.pixels_per_point())?;
                return self.runtime.save_texture_shot(slot, path, readback, hud);
            }
            Command::ReadProfile { .. } | Command::SetProfilerCapture { .. } if self.headless => {
                return Err((
                    ErrorKind::Unsupported,
                    "a player without a window draws no frames to profile".to_string(),
                ))
            }
            Command::ReadProfile { frames } => return self.runtime.read_profile(slot, frames),
            Command::SetProfilerCapture { enabled } => return set_profiler_capture(enabled),
            command => return Err((ErrorKind::Unsupported, unsupported(&command))),
        }
        Ok(Some(serde_json::Value::Null))
    }

    fn info(&self, ctx: &Context, game: &GameContext, paused: bool) -> InfoResponse {
        let meta = game.scenes.current_scene_meta();
        InfoResponse {
            input_debug: InputDebug {
                // The game is all the player shows, so it always has input.
                game_focused: true,
                keys_down: ctx.input(|input| {
                    let keys = input.keys_down.iter();
                    keys.map(|key| key.name().to_string()).collect()
                }),
                pointer_pos: ctx
                    .input(|input| input.pointer.latest_pos())
                    .map(|pos| [pos.x, pos.y]),
                game_rect_known: self.view.is_some(),
            },
            version: env!("CARGO_PKG_VERSION").to_string(),
            project_path: self.project_directory.display().to_string(),
            assemblies_loaded: true,
            is_simulating: !paused,
            has_simulation_scene: true,
            frame_index: self.runtime.frame_index,
            scene_file: meta.file.as_deref().map(display),
            scene_name: meta.asset_name.clone(),
            object_count: game.scenes.current_scene().objects().count(),
            loaded_assets: game.registries.assets().loaded_count(),
            prefab: None,
            port: self.runtime.server.bound_port(),
        }
    }
}

fn display(path: &Path) -> String {
    path.display().to_string()
}

/// Whether a player from `package` may be controlled, saying so in the log
/// when it may not. Other programs must not drive a released game.
pub(super) fn allows_remote_control(package: Option<BuildKind>) -> bool {
    let allowed = is_for_developers(package);
    if !allowed {
        log::warn!("Ignoring {REMOTE_PORT_ENV}: a release package cannot be controlled remotely");
    }
    allowed
}

/// The rect that normalized coordinates in `space` cover.
fn view_rect(space: CoordSpace, view: Option<Rect>) -> Result<Rect, (ErrorKind, String)> {
    if space == CoordSpace::Viewport {
        return Err((
            ErrorKind::Unsupported,
            "the player has no viewport; use the game or window space".to_string(),
        ));
    }
    view.ok_or_else(|| {
        (
            ErrorKind::BadRequest,
            "the player has not shown the game yet; wait a frame first".to_string(),
        )
    })
}

fn unsupported(command: &Command) -> String {
    // The protocol tags each command with its name.
    let command = serde_json::to_value(command).unwrap_or_default();
    let name = command["cmd"].as_str().unwrap_or("this command");
    format!("the player does not support {name}; only the editor does")
}

#[cfg(test)]
pub(super) mod tests;
