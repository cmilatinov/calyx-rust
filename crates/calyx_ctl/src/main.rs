//! Command line client for the remote control server of the Calyx editor and
//! the standalone player.
//!
//! Speaks the `calyx_remote_protocol` JSON-lines protocol over localhost TCP. The
//! server port is discovered from the file in `<project>/.calyx/` that an
//! editor launched with `CALYX_REMOTE_PORT` set writes, or with `--headless` an
//! editor without a window, or with `--player` a player (see the `launch`
//! subcommand).
//!
//! Output contract (for scripting): the response payload is printed to stdout
//! as one JSON object. Exit codes: `0` command succeeded, `1` the editor
//! answered with an error, `2` transport/discovery/timeout failure, a
//! response that does not match the protocol, a profile that `--out` could not
//! save, a file that `profiler compare` cannot read as a profile, or output that
//! could not be written. A reader that stops early, such as `head`, is not a
//! failure.

mod args;
mod client;
mod launch;
mod output;
mod profiler_compare;

use std::path::{Path, PathBuf};
use std::time::Duration;

use calyx_remote_protocol as protocol;
use calyx_remote_protocol::response::{
    ComponentEnabledResponse, CreateObjectResponse, CreatePostProcessProfileResponse,
    GetObjectResponse, InfoResponse, ListComponentTypesResponse, ListObjectsResponse,
    LoadSceneResponse, ObjectPlacement, OpenAssetResponse, PackageResponse, PickResponse,
    PrefabState, QueryPanelsResponse, SaveAssetResponse, SaveSceneResponse, ScreenshotResponse,
    SelectionResponse, SetProfilerCaptureResponse, SetSceneViewResponse, TransformData,
    UpdatePrefabInstancesResponse, ViewportCameraResponse,
};
use calyx_remote_protocol::{Command, InputEventSpec, RemoteHost, ResponsePayload, TransformSpace};
use clap::{Parser, Subcommand};
use serde::de::DeserializeOwned;
use serde::Deserialize;

use args::{
    CaptureTarget, CoordSpace, PackageBuild, PickTarget, PointerButtonSpec, SceneView,
    UnsavedSceneAnswer,
};
use client::{discover, Client, CtlError};
use output::{print_message, print_output};

#[derive(Parser)]
#[command(
    name = "calyx_ctl",
    about = "Drive a running Calyx editor or standalone player remotely"
)]
struct Cli {
    /// Project directory (used for discovery and by `launch`).
    #[arg(long, global = true, default_value = "./sandbox")]
    project: PathBuf,
    /// Control the project's standalone player instead of the editor. It
    /// supports ping, info, shutdown, play, pause, step, wait, objects,
    /// object get, component get, input, screenshot and, with a window,
    /// profiler.
    #[arg(long, global = true)]
    player: bool,
    /// Control the project's editor that runs without a window, started by
    /// `launch --headless`, instead of the one with a window. With `--player`
    /// it changes only `launch`, which then starts the player without a
    /// window. Both need a GPU, and only a command that waits for frames runs
    /// any, each by 1/60 s.
    #[arg(long, global = true)]
    headless: bool,
    /// Connect to this port instead of reading the discovery file.
    #[arg(long, global = true)]
    port: Option<u16>,
    /// Base timeout in seconds for a single command round trip.
    #[arg(long, global = true, default_value_t = 30)]
    timeout: u64,
    #[command(subcommand)]
    action: Action,
}

impl Cli {
    /// The program the commands are for.
    fn host(&self) -> RemoteHost {
        match (self.player, self.headless) {
            (true, _) => RemoteHost::Player,
            (false, true) => RemoteHost::HeadlessEditor,
            (false, false) => RemoteHost::Editor,
        }
    }
}

#[derive(Subcommand)]
enum Action {
    /// Build and start the editor, or with `--player` the project's player,
    /// with remote control enabled, then wait for readiness and print the
    /// discovery info.
    ///
    /// A project with its own Cargo workspace runs its own editor binary,
    /// built in that workspace: the member package that depends on
    /// `calyx_editor` and has one binary. Any other project runs
    /// `calyx_editor` from this workspace. The editor runs in the current
    /// directory, which must be the calyx-rust checkout, and so does the
    /// player: the one binary of the project's own package.
    Launch {
        /// Build and run the release profile.
        #[arg(long)]
        release: bool,
        /// Skip `cargo build`: run the workspace editor with `cargo run`, or
        /// the project's editor or player binary as last built.
        #[arg(long)]
        no_build: bool,
        /// Port to bind (0 = ephemeral).
        #[arg(long, default_value_t = 0)]
        listen_port: u16,
        /// Seconds to wait until the server answers.
        #[arg(long, default_value_t = 120)]
        ready_timeout: u64,
    },
    /// Liveness probe.
    Ping,
    /// Editor/session metadata.
    Info,
    /// Close the editor.
    Shutdown,
    /// Start or resume simulation.
    Play {
        /// Run this scene file instead of the editor's open scene on a
        /// fresh start.
        #[arg(long)]
        scene: Option<PathBuf>,
    },
    /// Pause simulation (keeps the play copy).
    Pause,
    /// Stop simulation (discards the play copy).
    Stop,
    /// Advance exactly N simulated frames, then pause.
    Step {
        #[arg(long, default_value_t = 1)]
        frames: u32,
    },
    /// Wait for frames to elapse or for a simulation state.
    Wait {
        /// Wait this many editor frames.
        #[arg(long)]
        frames: Option<u32>,
        /// Wait until is_simulating matches this value.
        #[arg(long)]
        simulating: Option<bool>,
    },
    /// Package the project's game into a folder that runs on another PC, and
    /// print the folder. Waits for a release build of the player. Packages
    /// the files on disk, so save the open scene first.
    Package {
        /// The package's folder, relative to the editor's working directory;
        /// `dist/<game name>-<build>` in the project by default. A folder
        /// with anything but a package in it is refused.
        #[arg(long)]
        out: Option<PathBuf>,
        /// `debug` has a console and logs at debug level. Both kinds are
        /// optimized.
        #[arg(long, value_enum, default_value_t = protocol::PackageBuild::default().into())]
        build: PackageBuild,
    },
    /// Scene file operations.
    #[command(subcommand)]
    Scene(SceneAction),
    /// Prefab mode: edit a prefab asset in isolation from the scene.
    #[command(subcommand)]
    Prefab(PrefabAction),
    /// Asset operations, as the content browser does them.
    #[command(subcommand)]
    Asset(AssetAction),
    /// Post-processing profile assets: create one from a volume, and read or
    /// edit a loaded one as its inspector does.
    #[command(subcommand)]
    Profile(ProfileAction),
    /// List all game objects.
    Objects,
    /// Game object operations.
    #[command(subcommand)]
    Object(ObjectAction),
    /// Component operations.
    #[command(subcommand)]
    Component(ComponentAction),
    /// Overwrite parts of an object's transform.
    Transform {
        /// Game-object selector (UUID or name).
        object: String,
        #[arg(long, num_args = 3, value_names = ["X", "Y", "Z"], allow_negative_numbers = true)]
        position: Option<Vec<f32>>,
        /// Rotation as XYZ Euler angles in degrees.
        #[arg(long, num_args = 3, value_names = ["X", "Y", "Z"], allow_negative_numbers = true)]
        rotation: Option<Vec<f32>>,
        #[arg(long, num_args = 3, value_names = ["X", "Y", "Z"], allow_negative_numbers = true)]
        scale: Option<Vec<f32>>,
        /// Interpret the values in world space instead of local space.
        #[arg(long)]
        world: bool,
    },
    /// Replace the editor selection.
    Select {
        /// Game-object selectors (UUID or name).
        objects: Vec<String>,
    },
    /// Query which object is rendered at a texture position.
    Pick {
        x: f32,
        y: f32,
        #[arg(long, value_enum, default_value_t = CoordSpace::Viewport)]
        space: CoordSpace,
        #[arg(long, value_enum, default_value_t = PickTarget::Viewport)]
        target: PickTarget,
    },
    /// Show the lit scene or one G-buffer target in the editor's scene view.
    View {
        #[arg(value_enum)]
        view: SceneView,
    },
    /// Place the editor's viewport camera, or print where it is without
    /// options.
    ViewportCamera {
        /// World position to move the camera to.
        #[arg(long, num_args = 3, value_names = ["X", "Y", "Z"], allow_negative_numbers = true)]
        position: Option<Vec<f32>>,
        /// World point for the camera to face.
        #[arg(long, num_args = 3, value_names = ["X", "Y", "Z"], allow_negative_numbers = true)]
        look_at: Option<Vec<f32>>,
    },
    /// Activate the Game tab and grab (or release) gameplay input focus.
    FocusGame {
        /// Release the input grab instead of taking it.
        #[arg(long)]
        release_grab: bool,
    },
    /// Inject synthetic input.
    #[command(subcommand)]
    Input(InputAction),
    /// Capture a PNG screenshot.
    Screenshot {
        #[arg(long, value_enum, default_value_t = CaptureTarget::Window)]
        target: CaptureTarget,
        /// Destination PNG path (relative paths resolve against the working
        /// directory of the editor or player, i.e. the repo root when using `launch`).
        #[arg(long)]
        out: PathBuf,
        /// Render the game view offscreen at WIDTHxHEIGHT pixels, such as
        /// 1920x1080, with the HUD painted over it, instead of at the
        /// size of the Game tab or the player's window. Only for `--target game`.
        #[arg(long, value_name = "WIDTHxHEIGHT", value_parser = parse_size)]
        size: Option<[u32; 2]>,
    },
    /// Read or control the frame profiler.
    #[command(subcommand)]
    Profiler(ProfilerAction),
    /// Send a raw protocol command as JSON (see calyx_remote_protocol).
    Raw {
        /// JSON object, e.g. '{"cmd":"step_frames","frames":10}'.
        json: String,
    },
}

#[derive(Subcommand)]
enum ProfilerAction {
    /// Profile the next N frames (turning capture on for them when it is
    /// off) and print their averages and maximums as JSON.
    Read {
        /// Number of frames to profile, at most the 600 the profiler keeps.
        #[arg(long, default_value_t = 120)]
        frames: u32,
        /// Also save the profile to this file, relative to the directory
        /// `calyx_ctl` runs in.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Print what changed between two profiles that `read --out` saved, largest
    /// change first. Needs no running editor or player.
    Compare { before: PathBuf, after: PathBuf },
    /// Turn capture on, as the editor's Capture checkbox does.
    Start,
    /// Turn that capture off. A pending `read` and `CALYX_PROFILE` keep
    /// capture on for themselves.
    Stop,
}

#[derive(Subcommand)]
enum SceneAction {
    /// Load a .cxscene file into the authoring slot.
    Load { path: PathBuf },
    /// Save the authoring scene (to its current file when no path is given).
    Save { path: Option<PathBuf> },
    /// Dump the full active scene as scene-file JSON.
    State,
}

#[derive(Subcommand)]
enum PrefabAction {
    /// Open a .cxprefab asset in prefab mode, setting the scene aside.
    Open { path: PathBuf },
    /// Save the open prefab to its asset file.
    Save,
    /// Close the open prefab and return to the scene.
    Close {
        /// Drop unsaved prefab changes instead of refusing to close.
        #[arg(long)]
        discard: bool,
    },
    /// Instantiate a prefab asset, linked to the prefab, as one undo step:
    /// under `--parent`, or at the scene root without it. The instance root
    /// keeps the prefab root's local transform except for the parts given.
    Instantiate {
        path: PathBuf,
        /// Game-object selector (UUID or name) of the parent.
        #[arg(long)]
        parent: Option<String>,
        /// Local position of the instance root.
        #[arg(long, num_args = 3, value_names = ["X", "Y", "Z"], allow_negative_numbers = true)]
        position: Option<Vec<f32>>,
        /// Local rotation of the instance root as XYZ Euler angles in degrees.
        #[arg(long, num_args = 3, value_names = ["X", "Y", "Z"], allow_negative_numbers = true)]
        rotation: Option<Vec<f32>>,
        /// Local scale of the instance root.
        #[arg(long, num_args = 3, value_names = ["X", "Y", "Z"], allow_negative_numbers = true)]
        scale: Option<Vec<f32>>,
    },
    /// Update the scene's instances of a prefab (of every prefab when no
    /// path is given) from the saved prefab, as one undo step.
    Update { path: Option<PathBuf> },
}

#[derive(Subcommand)]
enum AssetAction {
    /// Open an asset as a double-click in the content browser does.
    Open {
        path: PathBuf,
        /// Answer the unsaved-scene prompt; without it the prompt stays
        /// open, or a headless editor refuses the open.
        #[arg(long, value_enum)]
        unsaved: Option<UnsavedSceneAnswer>,
    },
    /// Write a loaded asset back to its file, as Save in its inspector does.
    Save { path: PathBuf },
}

#[derive(Subcommand)]
enum ProfileAction {
    /// Create a .cxpostfx profile from a volume's effects, as the volume
    /// inspector's "Create Profile" does, and point the volume at it.
    Create { object: String, path: PathBuf },
    /// Print a loaded profile.
    Get { path: PathBuf },
    /// Replace a loaded profile from JSON, as its inspector edits it, without
    /// saving the file.
    Set {
        path: PathBuf,
        /// The whole profile, as `profile get` prints it.
        json: String,
    },
}

#[derive(Subcommand)]
enum ObjectAction {
    /// Show an object's transforms and components.
    Get { object: String },
    /// Create an empty game object.
    Create {
        name: String,
        #[arg(long)]
        parent: Option<String>,
    },
    /// Delete a game object and its descendants.
    Delete { object: String },
    /// Move an object under another object, or to the scene root with
    /// `--root`, keeping its world transform, as one undo step.
    Parent {
        /// Game-object selector (UUID or name) of the object to move.
        object: String,
        /// Game-object selector (UUID or name) of the new parent.
        #[arg(required_unless_present = "root", conflicts_with = "root")]
        parent: Option<String>,
        /// Move the object to the scene root.
        #[arg(long)]
        root: bool,
    },
}

#[derive(Subcommand)]
enum ComponentAction {
    /// Print a component's serialized state.
    Get { object: String, component: String },
    /// Replace a component's state from JSON.
    Set {
        object: String,
        component: String,
        /// Full serialized component value, as printed by `component get`.
        json: String,
    },
    /// Add a default-constructed component to an object.
    Add { object: String, component: String },
    /// Print whether a component is enabled.
    Enabled { object: String, component: String },
    /// Enable a component.
    Enable { object: String, component: String },
    /// Disable a component; systems such as cameras and physics skip it.
    Disable { object: String, component: String },
    /// List all registered component types.
    Types,
}

#[derive(Subcommand)]
enum InputAction {
    /// Press a key for a number of frames.
    Key {
        /// Egui key name, e.g. W, Space, Escape, ArrowLeft.
        key: String,
        #[arg(long, default_value_t = 1)]
        hold_frames: u32,
    },
    /// Click at a position.
    Click {
        x: f32,
        y: f32,
        #[arg(long, value_enum, default_value_t = CoordSpace::Game)]
        space: CoordSpace,
        #[arg(long, value_enum, default_value_t = PointerButtonSpec::Primary)]
        button: PointerButtonSpec,
    },
    /// Move the pointer to a position.
    Move {
        x: f32,
        y: f32,
        #[arg(long, value_enum, default_value_t = CoordSpace::Game)]
        space: CoordSpace,
    },
    /// Type text.
    Text { text: String },
    /// Send a raw list of input event specs as JSON.
    Raw {
        /// JSON array of input events (see calyx_remote_protocol InputEventSpec).
        json: String,
    },
}

fn main() {
    let cli = Cli::parse();
    std::process::exit(run(cli));
}

fn run(cli: Cli) -> i32 {
    let base_timeout = Duration::from_secs(cli.timeout);
    let host = cli.host();

    if let Action::Launch {
        release,
        no_build,
        listen_port,
        ready_timeout,
    } = &cli.action
    {
        return match launch::launch(
            host,
            &cli.project,
            launch::LaunchOptions {
                port: *listen_port,
                release: *release,
                skip_build: *no_build,
                headless: cli.headless,
            },
            Duration::from_secs(*ready_timeout),
        ) {
            Ok(info) => print_output(&serde_json::to_string(&info).unwrap()),
            Err(error) => {
                print_message(error);
                2
            }
        };
    }

    if let Action::Profiler(ProfilerAction::Compare { before, after }) = &cli.action {
        return match profiler_compare::compare_files(before, after) {
            Ok(comparison) => print_output(&serde_json::to_string_pretty(&comparison).unwrap()),
            Err(error) => {
                print_message(error);
                2
            }
        };
    }

    let port = match cli.port {
        Some(port) => port,
        None => match discover(host, &cli.project) {
            Ok(info) => info.port,
            Err(error) => {
                print_message(error);
                return 2;
            }
        },
    };

    if let Action::Wait {
        frames: None,
        simulating: Some(expected),
    } = &cli.action
    {
        return wait_for_simulation_state(host, port, *expected, base_timeout);
    }

    let (command, timeout) = match build_command(&cli.action, base_timeout) {
        Ok(pair) => pair,
        Err(message) => {
            print_message(message);
            return 2;
        }
    };

    let mut client = match Client::connect(port, base_timeout) {
        Ok(client) => client,
        Err(error) => {
            print_message(format_args!("cannot reach the {host}: {error}"));
            return 2;
        }
    };
    let payload = client.call(command.clone(), timeout);
    match payload {
        Ok(payload) => {
            if let ResponsePayload::Ok { data } = &payload {
                if let Err(error) = read_response(&command, data) {
                    print_message(format_args!(
                        "the {host}'s response does not match calyx_remote_protocol: {error}"
                    ));
                    return 2;
                }
            }
            let printed = print_output(&serde_json::to_string_pretty(&payload).unwrap());
            match payload {
                ResponsePayload::Ok { data } => match &cli.action {
                    Action::Profiler(ProfilerAction::Read {
                        out: Some(path), ..
                    }) => match save_report(path, &data) {
                        Ok(()) => printed,
                        Err(error) => {
                            print_message(format_args!(
                                "cannot save the profile to {}: {error}",
                                path.display()
                            ));
                            2
                        }
                    },
                    _ => printed,
                },
                ResponsePayload::Error { .. } => 1,
            }
        }
        Err(error) => {
            print_message(error);
            2
        }
    }
}

/// Writes `report` to `path` as JSON, making the folders it is in.
fn save_report(path: &Path, report: &serde_json::Value) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(path, format!("{report:#}\n"))
}

/// Polls `info` until `is_simulating` matches `expected` or the timeout
/// elapses.
fn wait_for_simulation_state(
    host: RemoteHost,
    port: u16,
    expected: bool,
    timeout: Duration,
) -> i32 {
    let deadline = std::time::Instant::now() + timeout;
    let mut client = match Client::connect(port, timeout) {
        Ok(client) => client,
        Err(error) => {
            print_message(format_args!("cannot reach the {host}: {error}"));
            return 2;
        }
    };
    loop {
        match client.call(Command::Info, Duration::from_secs(5)) {
            Ok(ResponsePayload::Ok { data }) => {
                let info = match InfoResponse::deserialize(&data) {
                    Ok(info) => info,
                    Err(error) => {
                        print_message(format_args!(
                            "the info does not match calyx_remote_protocol: {error}"
                        ));
                        return 2;
                    }
                };
                if info.is_simulating == expected {
                    return print_output(&serde_json::to_string_pretty(&data).unwrap());
                }
            }
            Ok(ResponsePayload::Error { .. }) => {}
            Err(CtlError::Timeout(_)) => {}
            Err(error) => {
                print_message(error);
                return 2;
            }
        }
        if std::time::Instant::now() > deadline {
            print_message(format_args!(
                "timed out waiting for is_simulating == {expected}"
            ));
            return 2;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Reads `data` as `command`'s response type from
/// `calyx_remote_protocol::response`, so a response that does not match the
/// protocol is an error rather than printed. Commands that answer with an
/// engine value the protocol does not type are taken as they are.
fn read_response(command: &Command, data: &serde_json::Value) -> Result<(), serde_json::Error> {
    fn read<T: DeserializeOwned>(data: &serde_json::Value) -> Result<(), serde_json::Error> {
        T::deserialize(data).map(drop)
    }
    match command {
        Command::Info => read::<InfoResponse>(data),
        Command::LoadScene { .. } => read::<LoadSceneResponse>(data),
        Command::SaveScene { .. } => read::<SaveSceneResponse>(data),
        Command::OpenPrefab { .. } | Command::SavePrefab | Command::ClosePrefab { .. } => {
            read::<Option<PrefabState>>(data)
        }
        Command::InstantiatePrefab { .. } | Command::SetParent { .. } => {
            read::<ObjectPlacement>(data)
        }
        Command::UpdatePrefabInstances { .. } => read::<UpdatePrefabInstancesResponse>(data),
        Command::OpenAsset { .. } => read::<OpenAssetResponse>(data),
        Command::SaveAsset { .. } => read::<SaveAssetResponse>(data),
        Command::CreatePostProcessProfile { .. } => read::<CreatePostProcessProfileResponse>(data),
        Command::ListObjects => read::<ListObjectsResponse>(data),
        Command::GetObject { .. } => read::<GetObjectResponse>(data),
        Command::ListComponentTypes => read::<ListComponentTypesResponse>(data),
        Command::GetComponentEnabled { .. } => read::<ComponentEnabledResponse>(data),
        Command::GetSelection => read::<SelectionResponse>(data),
        Command::QueryPanels => read::<QueryPanelsResponse>(data),
        Command::SetTransform { .. } => read::<TransformData>(data),
        Command::CreateObject { .. } => read::<CreateObjectResponse>(data),
        Command::Pick { .. } => read::<PickResponse>(data),
        Command::SetSceneView { .. } => read::<SetSceneViewResponse>(data),
        Command::ViewportCamera { .. } => read::<ViewportCameraResponse>(data),
        Command::Screenshot { .. } => read::<ScreenshotResponse>(data),
        Command::Package { .. } => read::<PackageResponse>(data),
        Command::SetProfilerCapture { .. } => read::<SetProfilerCaptureResponse>(data),
        Command::GetSceneState
        | Command::GetComponent { .. }
        | Command::GetPostProcessProfile { .. }
        | Command::SetPostProcessProfile { .. }
        | Command::ReadProfile { .. } => Ok(()),
        Command::Ping
        | Command::Shutdown
        | Command::Play { .. }
        | Command::Pause
        | Command::Stop
        | Command::StepFrames { .. }
        | Command::DeleteObject { .. }
        | Command::AddComponent { .. }
        | Command::Select { .. }
        | Command::SetComponent { .. }
        | Command::SetComponentEnabled { .. }
        | Command::FocusGame { .. }
        | Command::InjectInput { .. }
        | Command::WaitFrames { .. } => read::<()>(data),
    }
}

/// How long `package` waits for the player's release build, which compiles the
/// whole engine the first time.
const PACKAGE_TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// Extends the base timeout for commands that wait on editor frames
/// (conservatively assuming at least 20 fps).
fn frame_timeout(base: Duration, frames: u32) -> Duration {
    base + Duration::from_millis(frames as u64 * 50)
}

/// Parses a `WIDTHxHEIGHT` size such as `1920x1080`. The editor decides
/// which sizes it can render at.
fn parse_size(value: &str) -> Result<[u32; 2], String> {
    let invalid = || format!("expected WIDTHxHEIGHT in pixels, such as 1920x1080, got `{value}`");
    let (width, height) = value.split_once(['x', 'X']).ok_or_else(invalid)?;
    let parse = |part: &str| part.trim().parse::<u32>().map_err(|_| invalid());
    Ok([parse(width)?, parse(height)?])
}

/// The three values of a `num_args = 3` option.
fn triple(values: &Option<Vec<f32>>) -> Option<[f32; 3]> {
    values.as_ref().map(|v| [v[0], v[1], v[2]])
}

fn build_command(action: &Action, base: Duration) -> Result<(Command, Duration), String> {
    let simple = |command: Command| Ok((command, base));
    match action {
        Action::Launch { .. } => unreachable!("launch is handled before dispatch"),
        Action::Ping => simple(Command::Ping),
        Action::Info => simple(Command::Info),
        Action::Shutdown => simple(Command::Shutdown),
        Action::Play { scene } => simple(Command::Play {
            scene: scene.clone(),
        }),
        Action::Pause => simple(Command::Pause),
        Action::Stop => simple(Command::Stop),
        Action::Step { frames } => Ok((
            Command::StepFrames { frames: *frames },
            frame_timeout(base, *frames),
        )),
        Action::Wait { frames, simulating } => match (frames, simulating) {
            (Some(frames), None) => Ok((
                Command::WaitFrames { frames: *frames },
                frame_timeout(base, *frames),
            )),
            _ => Err("pass exactly one of --frames or --simulating".into()),
        },
        Action::Profiler(profiler) => match profiler {
            ProfilerAction::Compare { .. } => unreachable!("compare is handled before dispatch"),
            // The GPU reports a frame's timings a few frames after it ran.
            ProfilerAction::Read { frames, .. } => Ok((
                Command::ReadProfile { frames: *frames },
                frame_timeout(base, frames.saturating_add(120)),
            )),
            ProfilerAction::Start => simple(Command::SetProfilerCapture { enabled: true }),
            ProfilerAction::Stop => simple(Command::SetProfilerCapture { enabled: false }),
        },
        Action::Package { out, build } => Ok((
            Command::Package {
                output: out.clone(),
                build: (*build).into(),
            },
            base.max(PACKAGE_TIMEOUT),
        )),
        Action::Scene(scene) => match scene {
            SceneAction::Load { path } => simple(Command::LoadScene { path: path.clone() }),
            SceneAction::Save { path } => simple(Command::SaveScene { path: path.clone() }),
            SceneAction::State => simple(Command::GetSceneState),
        },
        Action::Prefab(prefab) => match prefab {
            PrefabAction::Open { path } => simple(Command::OpenPrefab { path: path.clone() }),
            PrefabAction::Save => simple(Command::SavePrefab),
            PrefabAction::Close { discard } => simple(Command::ClosePrefab { discard: *discard }),
            PrefabAction::Instantiate {
                path,
                parent,
                position,
                rotation,
                scale,
            } => simple(Command::InstantiatePrefab {
                path: path.clone(),
                parent: parent.clone(),
                position: triple(position),
                rotation_euler_deg: triple(rotation),
                scale: triple(scale),
            }),
            PrefabAction::Update { path } => {
                simple(Command::UpdatePrefabInstances { path: path.clone() })
            }
        },
        Action::Asset(asset) => match asset {
            AssetAction::Open { path, unsaved } => simple(Command::OpenAsset {
                path: path.clone(),
                unsaved_scene: unsaved.map(Into::into),
            }),
            AssetAction::Save { path } => simple(Command::SaveAsset { path: path.clone() }),
        },
        Action::Profile(profile) => match profile {
            ProfileAction::Create { object, path } => simple(Command::CreatePostProcessProfile {
                object: object.clone(),
                path: path.clone(),
            }),
            ProfileAction::Get { path } => {
                simple(Command::GetPostProcessProfile { path: path.clone() })
            }
            ProfileAction::Set { path, json } => {
                let profile: serde_json::Value = serde_json::from_str(json)
                    .map_err(|error| format!("profile is not valid JSON: {error}"))?;
                simple(Command::SetPostProcessProfile {
                    path: path.clone(),
                    profile,
                })
            }
        },
        Action::Objects => simple(Command::ListObjects),
        Action::Object(object) => match object {
            ObjectAction::Get { object } => simple(Command::GetObject {
                object: object.clone(),
            }),
            ObjectAction::Create { name, parent } => simple(Command::CreateObject {
                name: name.clone(),
                parent: parent.clone(),
            }),
            ObjectAction::Delete { object } => simple(Command::DeleteObject {
                object: object.clone(),
            }),
            ObjectAction::Parent { object, parent, .. } => simple(Command::SetParent {
                object: object.clone(),
                parent: parent.clone(),
            }),
        },
        Action::Component(component) => match component {
            ComponentAction::Get { object, component } => simple(Command::GetComponent {
                object: object.clone(),
                component: component.clone(),
            }),
            ComponentAction::Set {
                object,
                component,
                json,
            } => {
                let value = serde_json::from_str(json)
                    .map_err(|error| format!("invalid component JSON: {error}"))?;
                simple(Command::SetComponent {
                    object: object.clone(),
                    component: component.clone(),
                    value,
                })
            }
            ComponentAction::Add { object, component } => simple(Command::AddComponent {
                object: object.clone(),
                component: component.clone(),
            }),
            ComponentAction::Enabled { object, component } => {
                simple(Command::GetComponentEnabled {
                    object: object.clone(),
                    component: component.clone(),
                })
            }
            ComponentAction::Enable { object, component } => simple(Command::SetComponentEnabled {
                object: object.clone(),
                component: component.clone(),
                enabled: true,
            }),
            ComponentAction::Disable { object, component } => {
                simple(Command::SetComponentEnabled {
                    object: object.clone(),
                    component: component.clone(),
                    enabled: false,
                })
            }
            ComponentAction::Types => simple(Command::ListComponentTypes),
        },
        Action::Transform {
            object,
            position,
            rotation,
            scale,
            world,
        } => simple(Command::SetTransform {
            object: object.clone(),
            position: triple(position),
            rotation_euler_deg: triple(rotation),
            scale: triple(scale),
            space: if *world {
                TransformSpace::World
            } else {
                TransformSpace::Local
            },
        }),
        Action::Select { objects } => simple(Command::Select {
            objects: objects.clone(),
        }),
        Action::Pick {
            x,
            y,
            space,
            target,
        } => simple(Command::Pick {
            x: *x,
            y: *y,
            space: (*space).into(),
            target: (*target).into(),
        }),
        Action::ViewportCamera { position, look_at } => simple(Command::ViewportCamera {
            position: triple(position),
            look_at: triple(look_at),
        }),
        Action::View { view } => simple(Command::SetSceneView {
            view: (*view).into(),
        }),
        Action::FocusGame { release_grab } => simple(Command::FocusGame {
            grab: !release_grab,
        }),
        Action::Input(input) => {
            let events = match input {
                InputAction::Key { key, hold_frames } => vec![InputEventSpec::KeyPress {
                    key: key.clone(),
                    hold_frames: Some(*hold_frames),
                    modifiers: None,
                }],
                InputAction::Click {
                    x,
                    y,
                    space,
                    button,
                } => vec![InputEventSpec::Click {
                    x: *x,
                    y: *y,
                    button: (*button).into(),
                    space: (*space).into(),
                }],
                InputAction::Move { x, y, space } => vec![InputEventSpec::PointerMove {
                    x: *x,
                    y: *y,
                    space: (*space).into(),
                }],
                InputAction::Text { text } => vec![InputEventSpec::Text { text: text.clone() }],
                InputAction::Raw { json } => serde_json::from_str(json)
                    .map_err(|error| format!("invalid input event JSON: {error}"))?,
            };
            let total_frames = events
                .iter()
                .map(|event| match event {
                    InputEventSpec::KeyPress { hold_frames, .. } => hold_frames.unwrap_or(1),
                    InputEventSpec::Wait { frames } => *frames,
                    _ => 1,
                })
                .sum();
            Ok((
                Command::InjectInput { events },
                frame_timeout(base, total_frames),
            ))
        }
        Action::Screenshot { target, out, size } => Ok((
            Command::Screenshot {
                target: (*target).into(),
                path: out.clone(),
                size: *size,
            },
            frame_timeout(base, 150),
        )),
        Action::Raw { json } => {
            let command = serde_json::from_str(json)
                .map_err(|error| format!("invalid command JSON: {error}"))?;
            Ok((command, frame_timeout(base, 300)))
        }
    }
}

#[cfg(test)]
mod tests;
