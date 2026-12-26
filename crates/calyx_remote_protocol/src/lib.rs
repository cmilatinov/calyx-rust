//! Wire protocol shared between the remote control server of the editor and
//! the standalone player and the `calyx_ctl` CLI.
//!
//! The transport is newline-delimited JSON over TCP on localhost: each request
//! and each response is a single JSON object on its own line. Requests carry a
//! client-chosen `id` that the matching response echoes back, so responses may
//! arrive out of order (commands such as [`Command::StepFrames`] complete
//! several frames after they were issued).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub mod response;

/// A single request line sent from a client to the editor.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RequestEnvelope {
    /// Client-chosen correlation id echoed back in the response.
    pub id: u64,
    /// The command to execute.
    #[serde(flatten)]
    pub command: Command,
}

/// A single response line sent from the editor back to a client.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ResponseEnvelope {
    /// The request id this response answers, or `0` when the request line
    /// could not be parsed far enough to recover an id.
    pub id: u64,
    /// Success or failure payload.
    #[serde(flatten)]
    pub payload: ResponsePayload,
}

/// Success or failure payload of a response.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ResponsePayload {
    /// The command succeeded; `data` holds command-specific results.
    Ok {
        /// The command's response from [`response`], or `null`; see that
        /// module for which commands answer with which type.
        data: serde_json::Value,
    },
    /// The command failed.
    Error {
        /// Machine-readable failure category.
        kind: ErrorKind,
        /// Human-readable failure description.
        message: String,
    },
}

impl ResponseEnvelope {
    /// Builds a success response for `id`.
    pub fn ok(id: u64, data: serde_json::Value) -> Self {
        Self {
            id,
            payload: ResponsePayload::Ok { data },
        }
    }

    /// Builds an error response for `id`.
    pub fn error(id: u64, kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            id,
            payload: ResponsePayload::Error {
                kind,
                message: message.into(),
            },
        }
    }
}

/// Machine-readable failure categories.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// The request line was not valid JSON or not a valid request envelope.
    Parse,
    /// The command was understood but its arguments are invalid in the current
    /// editor state.
    BadRequest,
    /// A referenced object, component, asset, or panel does not exist.
    NotFound,
    /// A name selector matched more than one candidate.
    Ambiguous,
    /// The command is not supported in the current configuration.
    Unsupported,
    /// A deferred operation did not complete within its frame deadline.
    Timeout,
    /// A deferred operation was abandoned before completing because the editor
    /// state it depended on was changed by another command or from the editor
    /// UI.
    Cancelled,
    /// An unexpected internal failure.
    Internal,
}

/// Commands accepted by the remote control server.
///
/// The editor runs all of them. The standalone player runs [`Command::Ping`],
/// [`Command::Info`], [`Command::Shutdown`], [`Command::Play`],
/// [`Command::Pause`], [`Command::StepFrames`], [`Command::WaitFrames`],
/// [`Command::ListObjects`], [`Command::GetObject`],
/// [`Command::GetComponent`], [`Command::InjectInput`] and
/// [`Command::Screenshot`], and answers the others with [`ErrorKind::Unsupported`].
///
/// Object selectors (`object` fields) accept either a game-object UUID or a
/// game-object name; component selectors (`component` fields) accept either a
/// component type UUID or a type name (matched against the fully qualified and
/// unqualified Rust type name).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// Liveness probe; responds immediately with `null`.
    Ping,
    /// Returns editor/session metadata: version, project path, simulation
    /// state, frame index, scene file, and object count.
    Info,
    /// Closes the editor window after acknowledging the request.
    Shutdown,

    /// Starts (or resumes) scene simulation as the top bar's play button does,
    /// running the scene open in the editor on a fresh start.
    Play {
        /// Scene file to run on a fresh start instead of the open scene,
        /// absolute or relative to the editor's working directory. Refused
        /// while a simulation scene exists.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scene: Option<PathBuf>,
    },
    /// Pauses simulation, keeping the simulation scene copy.
    Pause,
    /// Stops simulation and discards the simulation scene copy.
    Stop,
    /// Ensures simulation is running, advances exactly `frames` editor frames,
    /// then pauses. Responds after the last frame.
    StepFrames {
        /// Number of frames to advance.
        frames: u32,
    },
    /// Loads a `.cxscene` file into the authoring slot (stops any simulation).
    LoadScene {
        /// Path to the scene file, absolute or relative to the editor's
        /// working directory.
        path: PathBuf,
    },
    /// Saves the authoring scene. Uses the scene's current file when `path` is
    /// omitted.
    SaveScene {
        /// Optional explicit destination path.
        path: Option<PathBuf>,
    },

    /// Opens a `.cxprefab` asset in prefab mode: the open scene is set aside
    /// and the prefab becomes the authoring scene every other command
    /// edits. Refused while the open prefab has unsaved changes.
    OpenPrefab {
        /// Path to the prefab file, absolute or relative to the editor's
        /// working directory.
        path: PathBuf,
    },
    /// Saves the open prefab to its asset file. Scene instances of the
    /// prefab change only when `update_prefab_instances` runs.
    SavePrefab,
    /// Closes the open prefab and returns to the scene set aside.
    ClosePrefab {
        /// Drop unsaved prefab changes instead of refusing to close.
        #[serde(default)]
        discard: bool,
    },
    /// Instantiates a prefab asset in the authoring scene, linked to the
    /// prefab so `update_prefab_instances` can update it later, as one undo
    /// step: under `parent`, or at the scene root without one. The instance
    /// root keeps the prefab root's local transform except for the parts
    /// given. Responds with the instance's root object id and transforms.
    InstantiatePrefab {
        /// Path to the prefab file, absolute or relative to the editor's
        /// working directory.
        path: PathBuf,
        /// Game-object selector (UUID or name) of the parent, when given.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
        /// Local position of the instance root, when given.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position: Option<[f32; 3]>,
        /// Local rotation of the instance root as XYZ Euler angles in
        /// degrees, when given.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rotation_euler_deg: Option<[f32; 3]>,
        /// Local scale of the instance root, when given.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scale: Option<[f32; 3]>,
    },
    /// Updates the open scene's instances of a prefab from the prefab asset
    /// as last saved, as one undo step: of every prefab with instances in
    /// the scene when `path` is omitted. Refused while a prefab is open or a
    /// simulation scene exists.
    UpdatePrefabInstances {
        /// Path to the prefab file, absolute or relative to the editor's
        /// working directory.
        #[serde(default)]
        path: Option<PathBuf>,
    },

    /// Opens an asset as a double-click in the content browser does, through
    /// the editor's open-asset dispatch: a scene loads into the scene view, a
    /// prefab opens in prefab mode, an animation graph opens in the Animator
    /// panel, a shader opens in the OS default app (a headless editor refuses
    /// it), and any other asset is selected for the inspector. Responds with what the open did.
    OpenAsset {
        /// Path to the asset file, absolute or relative to the editor's
        /// working directory.
        path: PathBuf,
        /// How to answer the prompt about the open scene's unsaved changes
        /// when opening a scene raises it. Without it the prompt stays open
        /// in the editor and the response reports `prompted`, or a headless
        /// editor refuses the open.
        #[serde(default)]
        unsaved_scene: Option<UnsavedSceneAnswer>,
    },
    /// Writes the loaded asset at `path` back to its file, as Save in the
    /// asset inspector's menu does. Refused for an asset that is not loaded.
    SaveAsset {
        /// Path to the asset file, absolute or relative to the editor's
        /// working directory.
        path: PathBuf,
    },

    /// Creates a post-processing profile asset at `path` from the volume on
    /// `object`, as "Create Profile" in the volume's inspector does, as one
    /// undo step: the volume's effect components move into the profile,
    /// which the volume then references. Responds with the profile's asset
    /// `id` and `path`.
    CreatePostProcessProfile {
        /// Game object UUID or unique name of the volume.
        object: String,
        /// Where to write the profile, inside an asset root.
        path: PathBuf,
    },
    /// Responds with the loaded post-processing profile at `path`, as its
    /// file holds it after a save.
    GetPostProcessProfile {
        /// Path to the `.cxpostfx` file.
        path: PathBuf,
    },
    /// Replaces the loaded post-processing profile at `path` with `profile`,
    /// as edits in its asset inspector do: every volume that uses it renders
    /// the new value on the next frame, and the file is unchanged until
    /// `save_asset`. Fields missing from `profile` take their defaults.
    SetPostProcessProfile {
        /// Path to the `.cxpostfx` file.
        path: PathBuf,
        /// The whole profile, as `get_post_process_profile` prints it.
        profile: serde_json::Value,
    },

    /// Returns the full active scene serialized as scene-file JSON.
    GetSceneState,
    /// Lists all game objects: id, name, parent, and component type names.
    ListObjects,
    /// Returns one object's id, name, parent, transforms, and components.
    GetObject {
        /// Game-object selector (UUID or name).
        object: String,
    },
    /// Returns one component's serialized JSON state.
    GetComponent {
        /// Game-object selector (UUID or name).
        object: String,
        /// Component type selector (UUID or type name).
        component: String,
    },
    /// Lists all registered component types (UUID and type name).
    ListComponentTypes,
    /// Returns whether one component is enabled, as `{ "enabled": bool }`.
    GetComponentEnabled {
        /// Game-object selector (UUID or name).
        object: String,
        /// Component type selector (UUID or type name).
        component: String,
    },
    /// Returns the current editor selection.
    GetSelection,
    /// Returns window geometry, `pixels_per_point`, and the last known panel
    /// rects (egui points, window space).
    QueryPanels,

    /// Replaces a component's state from serialized JSON.
    SetComponent {
        /// Game-object selector (UUID or name).
        object: String,
        /// Component type selector (UUID or type name).
        component: String,
        /// Full serialized component value, as produced by `get_component`.
        value: serde_json::Value,
    },
    /// Enables or disables one component. `ComponentID` and
    /// `ComponentTransform` cannot be disabled.
    SetComponentEnabled {
        /// Game-object selector (UUID or name).
        object: String,
        /// Component type selector (UUID or type name).
        component: String,
        /// The state to set.
        enabled: bool,
    },
    /// Overwrites parts of an object's transform.
    SetTransform {
        /// Game-object selector (UUID or name).
        object: String,
        /// New position, when given.
        position: Option<[f32; 3]>,
        /// New rotation as XYZ Euler angles in degrees, when given.
        rotation_euler_deg: Option<[f32; 3]>,
        /// New scale, when given.
        scale: Option<[f32; 3]>,
        /// Which space the values are expressed in.
        #[serde(default)]
        space: TransformSpace,
    },
    /// Creates an empty game object and returns its id.
    CreateObject {
        /// Name for the new object.
        name: String,
        /// Optional parent selector (UUID or name).
        parent: Option<String>,
    },
    /// Deletes a game object and its descendants, as one undo step. The
    /// objects go at the end of the editor frame, and the reply comes after.
    DeleteObject {
        /// Game-object selector (UUID or name).
        object: String,
    },
    /// Moves an object, with its descendants, under another object or to
    /// the scene root, keeping its world transform, as one undo step. The
    /// object goes after the new parent's existing children. Refused when the
    /// new parent is the object itself or one of its descendants, has zero
    /// scale on an axis, or would shear the object.
    SetParent {
        /// Game-object selector (UUID or name) of the object to move.
        object: String,
        /// Game-object selector (UUID or name) of the new parent; the scene
        /// root when omitted.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
    },
    /// Adds a default-constructed component to an object.
    AddComponent {
        /// Game-object selector (UUID or name).
        object: String,
        /// Component type selector (UUID or type name).
        component: String,
    },
    /// Replaces the editor selection with the given objects.
    Select {
        /// Game-object selectors (UUID or name).
        objects: Vec<String>,
    },

    /// Returns the game object rendered at a pixel of the viewport or game
    /// panel texture.
    Pick {
        /// Horizontal coordinate in `space`.
        x: f32,
        /// Vertical coordinate in `space`.
        y: f32,
        /// Coordinate space of `x`/`y`.
        #[serde(default)]
        space: CoordSpace,
        /// Which render target to pick from.
        #[serde(default)]
        target: PickTarget,
    },
    /// Sets what the editor's scene view shows: the lit image, or one
    /// G-buffer target in its place. Responds with the view now shown.
    SetSceneView {
        /// The view to show.
        view: SceneView,
    },
    /// Places the editor's viewport camera, then responds with where it is
    /// and the direction it faces. Without `position` or `look_at` it only
    /// reports them.
    ViewportCamera {
        /// New world position, when given.
        #[serde(default)]
        position: Option<[f32; 3]>,
        /// World point to face, when given.
        #[serde(default)]
        look_at: Option<[f32; 3]>,
    },
    /// Activates the Game tab and sets the cursor-grab flag so gameplay input
    /// reaches the simulation.
    FocusGame {
        /// Whether the game panel should hold input focus.
        grab: bool,
    },

    /// Schedules synthetic input events over the coming frames. Responds after
    /// the last scheduled event has been delivered.
    InjectInput {
        /// Event script, executed against a frame cursor.
        events: Vec<InputEventSpec>,
    },

    /// Captures a screenshot to a PNG file. Responds once the file is written.
    Screenshot {
        /// What to capture.
        #[serde(default)]
        target: CaptureTarget,
        /// Destination PNG path, absolute or relative to the working directory
        /// of the editor or player.
        path: PathBuf,
        /// `[width, height]` in pixels to render the game view at offscreen,
        /// with the HUD painted over it, instead of the size of the
        /// Game tab or the player's window. Only for the `game` target.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<[u32; 2]>,
    },
    /// Responds after `frames` further editor frames have run.
    WaitFrames {
        /// Number of frames to wait.
        frames: u32,
    },

    /// Packages the project, as saved on disk, into a folder that runs on
    /// another PC. Responds with `path` once the release build and the
    /// folder are done, which takes minutes after an engine change. An error
    /// leaves the output folder as it was.
    Package {
        /// The package's folder, absolute or relative to the editor's working
        /// directory; `dist/<game name>-<build>` in the project when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<PathBuf>,
        /// Which kind of package to make.
        #[serde(default)]
        build: PackageBuild,
    },

    /// Turns the frame profiler's capture on or off from the next frame on,
    /// as the profiler panel's checkbox does. Turning it off
    /// leaves it on for a pending `read_profile` or the player's
    /// `CALYX_PROFILE`. Responds with `capturing`.
    SetProfilerCapture {
        /// Whether to capture.
        enabled: bool,
    },
    /// Profiles the next `frames` frames, with capture on for them, and
    /// responds with their profile once the GPU
    /// has reported their timings: frame, CPU and GPU time and every CPU
    /// scope per thread and GPU pass, each as averages, maximums and last
    /// values in milliseconds.
    ReadProfile {
        /// Number of frames to profile, at most the 600 the profiler keeps.
        frames: u32,
    },
}

/// Which kind of package `package` makes. Both hold the same optimized build.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PackageBuild {
    /// No console, logs at `info`.
    #[default]
    Release,
    /// A console, logs at `debug`.
    Debug,
}

/// How to answer the editor's prompt about the open scene's unsaved changes.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UnsavedSceneAnswer {
    /// Save the open scene to its file, then open the other scene. Refused
    /// when the open scene has no file yet.
    Save,
    /// Open the other scene without saving; the changes stay in the open
    /// scene's recovery autosave.
    Discard,
    /// Keep the open scene.
    Cancel,
}

/// What the editor's scene view shows, as its view mode menu lists it.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SceneView {
    /// The lit, post-processed scene.
    #[default]
    Lit,
    /// The G-buffer's base color.
    Albedo,
    /// The G-buffer's view-space shading normals.
    Normals,
    /// The G-buffer's metallic, roughness and ambient occlusion.
    Material,
    /// The G-buffer's emission.
    Emissive,
}

/// Coordinate spaces for pointer coordinates.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CoordSpace {
    /// Egui points in window space (what `query_panels` reports).
    #[default]
    Window,
    /// Normalized 0..1 within the Game panel's image rect.
    Game,
    /// Normalized 0..1 within the Viewport panel's image rect.
    Viewport,
}

/// Render targets for `pick`.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PickTarget {
    /// The editor viewport renderer.
    #[default]
    Viewport,
    /// The game camera renderer.
    Game,
}

/// Capture targets for `screenshot`.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CaptureTarget {
    /// The whole editor window including UI.
    #[default]
    Window,
    /// The game camera render texture.
    Game,
    /// The editor viewport render texture.
    Viewport,
}

/// Spaces for `set_transform` values.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TransformSpace {
    /// Relative to the object's parent.
    #[default]
    Local,
    /// Absolute world space.
    World,
}

/// Pointer buttons for synthetic pointer events.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PointerButtonSpec {
    /// Left mouse button.
    #[default]
    Primary,
    /// Right mouse button.
    Secondary,
    /// Middle mouse button.
    Middle,
}

/// Modifier keys held during a synthetic key event.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModifiersSpec {
    /// Alt key.
    #[serde(default)]
    pub alt: bool,
    /// Ctrl key.
    #[serde(default)]
    pub ctrl: bool,
    /// Shift key.
    #[serde(default)]
    pub shift: bool,
}

/// One step of an `inject_input` script.
///
/// Events execute against a frame cursor that starts at the next editor frame:
/// each event fires at the cursor's frame, and only [`InputEventSpec::Wait`]
/// and the hold/release halves of [`InputEventSpec::KeyPress`] and
/// [`InputEventSpec::Click`] advance or extend the schedule.
///
/// Pointer events (move, down, up and click) take a frame each, as a real
/// mouse delivers them: one that would share a frame with an earlier pointer
/// event moves to the next frame, and the cursor follows it. The release of
/// [`InputEventSpec::PointerUp`] comes one frame after its move, so a press,
/// moves and release written without waits reach the game as a drag.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InputEventSpec {
    /// Presses a key (and keeps it held until a matching `key_up`).
    KeyDown {
        /// Key name in egui notation, e.g. `"W"`, `"Space"`, `"Escape"`.
        key: String,
        /// Modifiers held during the event.
        modifiers: Option<ModifiersSpec>,
    },
    /// Releases a key.
    KeyUp {
        /// Key name in egui notation.
        key: String,
        /// Modifiers held during the event.
        modifiers: Option<ModifiersSpec>,
    },
    /// Presses a key now and releases it `hold_frames` frames later
    /// (default 1).
    KeyPress {
        /// Key name in egui notation.
        key: String,
        /// How many frames to hold the key.
        hold_frames: Option<u32>,
        /// Modifiers held during the press and the release.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modifiers: Option<ModifiersSpec>,
    },
    /// Emits text input (for text fields).
    Text {
        /// The text to type.
        text: String,
    },
    /// Moves the pointer.
    PointerMove {
        /// Horizontal coordinate in `space`.
        x: f32,
        /// Vertical coordinate in `space`.
        y: f32,
        /// Coordinate space of `x`/`y`.
        #[serde(default)]
        space: CoordSpace,
    },
    /// Moves the pointer and presses a button.
    PointerDown {
        /// Horizontal coordinate in `space`.
        x: f32,
        /// Vertical coordinate in `space`.
        y: f32,
        /// Button to press.
        #[serde(default)]
        button: PointerButtonSpec,
        /// Coordinate space of `x`/`y`.
        #[serde(default)]
        space: CoordSpace,
    },
    /// Moves the pointer, then releases a button the next frame.
    PointerUp {
        /// Horizontal coordinate in `space`.
        x: f32,
        /// Vertical coordinate in `space`.
        y: f32,
        /// Button to release.
        #[serde(default)]
        button: PointerButtonSpec,
        /// Coordinate space of `x`/`y`.
        #[serde(default)]
        space: CoordSpace,
    },
    /// Moves the pointer, presses a button, and releases it the next frame.
    Click {
        /// Horizontal coordinate in `space`.
        x: f32,
        /// Vertical coordinate in `space`.
        y: f32,
        /// Button to click.
        #[serde(default)]
        button: PointerButtonSpec,
        /// Coordinate space of `x`/`y`.
        #[serde(default)]
        space: CoordSpace,
    },
    /// Scrolls by the given delta in egui points.
    Scroll {
        /// Horizontal scroll delta.
        dx: f32,
        /// Vertical scroll delta.
        dy: f32,
    },
    /// Advances the frame cursor without emitting an event.
    Wait {
        /// Number of frames to skip.
        frames: u32,
    },
}

/// A program that remote control can drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteHost {
    /// The editor.
    Editor,
    /// The editor started without a window.
    HeadlessEditor,
    /// The standalone player.
    Player,
}

impl RemoteHost {
    /// The discovery file this program writes for the project in
    /// `project_directory`. Each has its own, so an editor, a headless
    /// editor and a player on one project can all be found.
    pub fn discovery_path(self, project_directory: &Path) -> PathBuf {
        let file = match self {
            Self::Editor => "remote.json",
            Self::HeadlessEditor => "remote-headless.json",
            Self::Player => "remote-player.json",
        };
        project_directory.join(".calyx").join(file)
    }
}

impl std::fmt::Display for RemoteHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Editor => "editor",
            Self::HeadlessEditor => "headless editor",
            Self::Player => "player",
        })
    }
}

/// Contents of the [discovery file](RemoteHost::discovery_path) the editor
/// and the player write next to the project while remote control is enabled.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DiscoveryInfo {
    /// TCP port the server is listening on (localhost only).
    pub port: u16,
    /// Process id of the editor or the player.
    pub pid: u32,
}

#[cfg(test)]
mod tests;
