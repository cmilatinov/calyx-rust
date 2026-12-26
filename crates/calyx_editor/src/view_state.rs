//! How the editor shows the session: the Scene and Game view renderers and
//! the draws they share, the editor camera, the viewport's display options,
//! the rects and responses the panels report each frame, and the window
//! title.

use std::path::PathBuf;

use calyx_engine::render::{DrawCollection, GBufferView, SceneRenderer};
use egui::Vec2;
use rapier3d::prelude::DebugRenderPipeline;
use transform_gizmo_egui::{EnumSet, GizmoMode, GizmoOrientation};

use crate::camera::EditorCamera;
use crate::dock::layouts::Layouts;

/// The editor's view and render state, apart from the session it shows.
pub(crate) struct EditorViewState {
    pub(crate) scene_renderer: SceneRenderer,
    pub(crate) game_renderer: SceneRenderer,
    /// The draws of the scene the views render, collected once a frame and
    /// shared by the Scene and Game views.
    pub(crate) draws: DrawCollection,
    /// How the panels share the window.
    pub(crate) layouts: Layouts,
    pub(crate) physics_debug_pipeline: DebugRenderPipeline,
    pub(crate) camera: EditorCamera,
    pub(crate) game_aspect: Option<(u32, u32)>,
    pub(crate) hovered_game_object: Option<uuid::Uuid>,
    /// Last size of the Scene view's image in logical points. The next frame renders it
    /// at that size, also when the window has another size by then.
    pub(crate) viewport_size: Vec2,
    pub(crate) viewport_response: Option<egui::Response>,
    pub(crate) game_response: Option<egui::Response>,
    /// Last Game image size in logical points, shared by the HUD and input.
    pub(crate) game_size: Vec2,
    pub(crate) gizmo_modes: EnumSet<GizmoMode>,
    pub(crate) gizmo_orientation: GizmoOrientation,
    /// Whether the handle moves, turns and scales in steps. Holding Ctrl does
    /// the same while this is off.
    pub(crate) snaps: bool,
    /// The G-buffer target the Scene view shows in place of the lit image, or
    /// `None` for the lit image. The viewport's picker and the remote
    /// `scene_view` command set it.
    pub(crate) gbuffer_view: Option<GBufferView>,
    /// Whether the edit scene's particles simulate while play is stopped,
    /// the viewport's "Simulate particles in edit mode" option. Kept for the
    /// session only, like the viewport's other display options.
    pub(crate) preview_particles: bool,
    /// Whether the Scene view draws gizmos: colliders, icons and the lines
    /// components draw. Kept for the session only.
    pub(crate) show_gizmos: bool,
    /// Whether the Scene view shows where navigation agents are going. Kept
    /// for the session only.
    pub(crate) show_nav_agents: bool,
    /// The audio clip the inspector plays in this frame.
    pub(crate) audio_preview: Option<uuid::Uuid>,
    /// Where the inspector panel was drawn last frame, if it was.
    pub(crate) inspector_rect: Option<egui::Rect>,
    /// The open scene's name, for the window title and the unsaved-scene
    /// prompt.
    pub(crate) active_scene: ActiveSceneState,
    pub(crate) window_title: String,
    /// Whether an element of the editor's own UI, such as a text field, took the keys of
    /// this frame, so that they are no shortcuts.
    pub(crate) typing_in_ui: bool,
}

#[derive(Debug, Default)]
pub(crate) struct ActiveSceneState {
    label: Option<String>,
}

impl ActiveSceneState {
    pub(crate) fn set_scene(&mut self, asset_name: Option<String>, file: Option<PathBuf>) {
        self.label = asset_name.or_else(|| {
            file.as_ref()
                .and_then(|path| path.file_name())
                .and_then(|name| name.to_str())
                .map(str::to_owned)
        });
    }

    pub(crate) fn scene_label(&self) -> String {
        self.label
            .as_ref()
            .cloned()
            .unwrap_or_else(|| "Untitled Scene".into())
    }

    /// The window title, naming `document_label` instead of the scene when
    /// another document, such as a prefab, is open.
    pub(crate) fn title(
        &self,
        project_name: &str,
        document_label: Option<&str>,
        dirty: bool,
    ) -> String {
        let dirty_marker = if dirty { " *" } else { "" };
        match document_label {
            Some(label) => format!("Calyx - {project_name} - {label}{dirty_marker}"),
            None => format!(
                "Calyx - {project_name} - {}{dirty_marker}",
                self.scene_label()
            ),
        }
    }
}

#[cfg(test)]
mod tests;
