//! The `data` of each command's success response.
//!
//! The editor builds these and `calyx_ctl` reads them. Each type names the
//! commands that answer with it. Commands not named here answer with `null`,
//! except five whose data is an engine value the protocol does not type:
//! `get_scene_state` (the scene file JSON), `get_component` (the component's
//! serialized state), `get_post_process_profile` and
//! `set_post_process_profile` (the profile as its file holds it) and
//! `read_profile` (the engine's `ProfileReport`).

use serde::{Deserialize, Serialize};

use crate::SceneView;

/// Answers `info`: editor and session metadata.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InfoResponse {
    /// Where input is going, to debug injected input.
    pub input_debug: InputDebug,
    /// The editor's crate version.
    pub version: String,
    /// The open project's directory.
    pub project_path: String,
    /// Whether the project's assembly has loaded.
    pub assemblies_loaded: bool,
    /// Whether the simulation is running.
    pub is_simulating: bool,
    /// Whether a simulation scene exists, running or paused.
    pub has_simulation_scene: bool,
    /// Editor frames since the remote server started.
    pub frame_index: u64,
    /// The open scene's file, if it has one.
    pub scene_file: Option<String>,
    /// The open scene's asset name, if it has one.
    pub scene_name: Option<String>,
    /// Objects in the active scene.
    pub object_count: usize,
    /// How many assets the asset registry's cache holds.
    pub loaded_assets: usize,
    /// The open prefab, or `null` outside prefab mode.
    pub prefab: Option<PrefabState>,
    /// The port the remote server listens on.
    pub port: u16,
}

/// The input state `info` reports.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InputDebug {
    /// Whether the Game panel holds gameplay input focus.
    pub game_focused: bool,
    /// Names of the keys held down.
    pub keys_down: Vec<String>,
    /// The pointer's last position in window points.
    pub pointer_pos: Option<[f32; 2]>,
    /// Whether the Game panel's rect is known.
    pub game_rect_known: bool,
}

/// The open prefab. `open_prefab`, `save_prefab` and `close_prefab` answer
/// with it, or with `null` once no prefab is open.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PrefabState {
    /// The prefab's asset path.
    pub asset_path: String,
    /// The prefab's file.
    pub file: String,
    /// Whether the prefab has unsaved changes.
    pub dirty: bool,
}

/// Answers `load_scene`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LoadSceneResponse {
    /// The loaded scene's file.
    pub scene_file: Option<String>,
    /// Objects in the loaded scene.
    pub object_count: usize,
}

/// Answers `save_scene`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SaveSceneResponse {
    /// The file the scene was written to.
    pub scene_file: String,
}

/// Answers `update_prefab_instances` with what the update changed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UpdatePrefabInstancesResponse {
    /// Instances updated.
    pub instances: usize,
    /// Objects added to instances.
    pub added: usize,
    /// Objects removed from instances.
    pub removed: usize,
    /// Objects unlinked from the prefab.
    pub unlinked: usize,
    /// Overrides kept.
    pub kept_overrides: usize,
    /// Components dropped because they would not deserialize.
    pub dropped_components: usize,
}

/// What `open_asset` did.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OpenAssetOutcome {
    /// The asset opened: a scene loaded, a prefab opened, and so on.
    Opened,
    /// The asset was selected for the inspector.
    Selected,
    /// The unsaved-scene prompt is open in the editor.
    Prompted,
}

/// Answers `open_asset`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OpenAssetResponse {
    /// What the open did.
    pub outcome: OpenAssetOutcome,
    /// The opened asset's id.
    pub asset_id: String,
    /// The selected asset's id, if an asset is selected.
    pub selection: Option<String>,
    /// The open scene's file, if it has one.
    pub scene_file: Option<String>,
    /// Whether the open scene has unsaved changes.
    pub scene_dirty: bool,
    /// The open prefab, or `null` outside prefab mode.
    pub prefab: Option<PrefabState>,
}

/// Answers `save_asset`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SaveAssetResponse {
    /// The saved asset's id.
    pub asset_id: String,
}

/// Answers `create_post_process_profile`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CreatePostProcessProfileResponse {
    /// The new profile's asset id.
    pub id: String,
    /// The profile's file, as the request gave it.
    pub path: String,
}

/// Answers `list_objects`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ListObjectsResponse {
    /// Every game object in the active scene.
    pub objects: Vec<ObjectSummary>,
}

/// One game object in `list_objects`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ObjectSummary {
    /// The object's id.
    pub id: String,
    /// The object's name.
    pub name: String,
    /// The parent's id, the scene root's at the top level.
    pub parent: Option<String>,
    /// Type names of the object's components.
    pub components: Vec<String>,
}

/// Answers `get_object`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GetObjectResponse {
    /// The object's id.
    pub id: String,
    /// The object's name.
    pub name: String,
    /// The parent's id, the scene root's at the top level.
    pub parent: Option<String>,
    /// The transform relative to the parent.
    pub local_transform: TransformData,
    /// The transform in world space.
    pub world_transform: TransformData,
    /// Type names of the object's components.
    pub components: Vec<String>,
    /// Type names of the components the object holds disabled.
    pub disabled_components: Vec<String>,
    /// The prefab object this object instantiates, if it is part of a
    /// linked prefab instance.
    pub prefab_link: Option<PrefabLinkData>,
}

/// An object's link to the prefab object it instantiates.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PrefabLinkData {
    /// The prefab's asset id.
    pub prefab: String,
    /// The object's id inside the prefab.
    pub object: String,
}

/// Where an object sits after `instantiate_prefab` or `set_parent`: its id,
/// its parent's id and its transforms, as `get_object` names them.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ObjectPlacement {
    /// The object's id.
    pub id: String,
    /// The parent's id, the scene root's at the top level.
    pub parent: Option<String>,
    /// The transform relative to the parent.
    pub local_transform: TransformData,
    /// The transform in world space.
    pub world_transform: TransformData,
}

/// A transform. `set_transform` answers with the one it set, in the space
/// it set it in.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TransformData {
    /// Position.
    pub position: [f32; 3],
    /// Rotation as a quaternion, `[i, j, k, w]`.
    pub rotation_quat: [f32; 4],
    /// Rotation as XYZ Euler angles in degrees.
    pub rotation_euler_deg: [f32; 3],
    /// Scale.
    pub scale: [f32; 3],
}

/// Answers `list_component_types`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ListComponentTypesResponse {
    /// Every registered component type.
    pub component_types: Vec<ComponentTypeEntry>,
}

/// One registered component type.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ComponentTypeEntry {
    /// The type's UUID.
    pub uuid: String,
    /// The fully qualified type name, or the UUID when it has none.
    pub name: String,
}

/// Answers `get_component_enabled`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ComponentEnabledResponse {
    /// Whether the component is enabled.
    pub enabled: bool,
}

/// Answers `get_selection`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SelectionResponse {
    /// What the selection holds, such as `GameObject` or `Asset`.
    #[serde(rename = "type")]
    pub selection_type: String,
    /// Ids of the selected items.
    pub objects: Vec<String>,
}

/// Answers `query_panels`. Rects are in egui points, window space.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct QueryPanelsResponse {
    /// Physical pixels per egui point.
    pub pixels_per_point: f32,
    /// The window's inner rect, when known.
    pub window_inner_rect: Option<PanelRect>,
    /// The last known Game and Viewport panel rects.
    pub panels: PanelRects,
    /// Editor frames since the remote server started.
    pub frame_index: u64,
}

/// The Game and Viewport panel rects, each `null` until the panel is laid
/// out.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PanelRects {
    /// The Game panel's image rect.
    #[serde(rename = "Game")]
    pub game: Option<PanelRect>,
    /// The Viewport panel's image rect.
    #[serde(rename = "Viewport")]
    pub viewport: Option<PanelRect>,
}

/// A rect in egui points.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PanelRect {
    /// The top-left corner.
    pub min: [f32; 2],
    /// The bottom-right corner.
    pub max: [f32; 2],
    /// Width and height.
    pub size: [f32; 2],
}

/// Answers `create_object`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CreateObjectResponse {
    /// The new object's id.
    pub id: String,
}

/// Answers `pick`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PickResponse {
    /// The id of the object at the pixel, if any.
    pub object: Option<String>,
    /// That object's name.
    pub name: Option<String>,
    /// The render target pixel picked.
    pub pixel: [u32; 2],
}

/// Answers `set_scene_view`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SetSceneViewResponse {
    /// The view the scene view now shows.
    pub view: SceneView,
}

/// Answers `viewport_camera`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ViewportCameraResponse {
    /// The camera's world position.
    pub position: [f32; 3],
    /// The world direction it faces.
    pub forward: [f32; 3],
}

/// Answers `screenshot`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ScreenshotResponse {
    /// The PNG's absolute path.
    pub path: String,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

/// Answers `package`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PackageResponse {
    /// The package folder's absolute path.
    pub path: String,
}

/// Answers `set_profiler_capture`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SetProfilerCaptureResponse {
    /// Whether the profiler now captures, for this command or anything else.
    pub capturing: bool,
}

#[cfg(test)]
mod tests;
