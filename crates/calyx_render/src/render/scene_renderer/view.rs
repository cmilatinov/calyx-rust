use super::environment::SceneEnvironment;
use crate::math::Transform;
use crate::render::{Camera, GBufferView, GizmoOptions};
use uuid::Uuid;

/// What one render shows: where the scene is seen from, and how this frame
/// shows it. Every render takes its own, so no setting carries over from the
/// frame before. The settings a renderer keeps are its
/// [`SceneRendererOptions`](super::SceneRendererOptions).
pub struct SceneView<'a> {
    /// The camera the scene is seen through.
    pub camera: &'a Camera,
    /// The camera's world transform.
    pub camera_transform: &'a Transform,
    /// Lighting this view uses in place of the scene's sky lights, such as
    /// the editor's prefab mode. It belongs to the view, never to the scene.
    pub environment: Option<SceneEnvironment>,
    /// The debug gizmos to draw, with what the view tells them, or `None`
    /// to draw no gizmos.
    pub gizmos: Option<GizmoOptions>,
    /// The G-buffer target the view shows in place of the lit image, or
    /// `None` for the lit image. The G-buffer is the one the frame shades
    /// from.
    pub gbuffer_view: Option<GBufferView>,
    /// Whether the renderer draws this view frame after frame, as a running
    /// game's, so TAA can blend its frames. Otherwise, and in a view that
    /// shows a G-buffer target, the volume's TAA becomes FXAA: one frame
    /// alone is a jittered image with nothing to blend. Leave it off in a
    /// view with editor overlays too, which test against a depth the jitter
    /// would shift under them every frame.
    pub continuous: bool,
    /// Whether lights that cast shadows get them in this view. It adds none to a renderer
    /// whose [`SceneRendererOptions::shadows`](super::SceneRendererOptions::shadows) is off.
    pub shadows: bool,
    /// The type ids of the post-process effects that stay off in this view, whatever the
    /// scene's volumes say. The volumes keep their settings.
    pub effects_off: &'a [Uuid],
}

impl<'a> SceneView<'a> {
    /// The lit scene through `camera` at `camera_transform`, under the
    /// scene's own sky and without gizmos, drawn once.
    pub fn new(camera: &'a Camera, camera_transform: &'a Transform) -> Self {
        Self {
            camera,
            camera_transform,
            environment: None,
            gizmos: None,
            gbuffer_view: None,
            continuous: false,
            shadows: true,
            effects_off: &[],
        }
    }
}
