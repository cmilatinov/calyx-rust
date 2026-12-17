use crate as calyx_engine;
use crate::component::{
    Component, ComponentGizmos, ComponentReadContext, HookTarget, ReflectComponent,
    ReflectComponentGizmos,
};
use crate::reflect::{Reflect, ReflectDefault};
use crate::render::{Camera, GizmoIcon, Gizmos};
use crate::utils::{ReflectTypeUuidDynamic, TypeUuid};
use egui::Color32;
use nalgebra_glm::Vec4;
use serde::{Deserialize, Serialize};

/// Scene component that marks a game object as a render camera. A disabled
/// camera is never selected as the scene's main camera.
#[derive(TypeUuid, Serialize, Deserialize, Component, Reflect)]
#[uuid = "a85867d2-3e68-42b2-b943-ea78c7c6ddb5"]
#[reflect(Default, TypeUuidDynamic, Component, ComponentGizmos)]
#[reflect_attr(name = "Camera")]
#[serde(default)]
pub struct ComponentCamera {
    /// Horizontal field of view in radians: the angle between the left and
    /// right edges of the view. The vertical angle follows from the aspect
    /// of the view the camera renders into. Views build their projection
    /// from it through [`ComponentCamera::camera`].
    #[reflect_attr(angle, min = 30.0, max = 160.0, speed = 0.1)]
    pub fov: f32,
    /// Near clipping plane distance.
    #[reflect_attr(min = 0.01, speed = 0.01)]
    pub near_plane: f32,
    /// Far clipping plane distance.
    #[reflect_attr(min = 20.0, max = 1000.0, speed = 1.0)]
    pub far_plane: f32,
    /// Clear color used when this camera renders.
    pub clear_color: Color32,
}

impl Default for ComponentCamera {
    fn default() -> Self {
        Self {
            fov: 70.0f32.to_radians(),
            near_plane: 0.1,
            far_plane: 100.0,
            clear_color: Color32::BLACK,
        }
    }
}

impl ComponentCamera {
    /// The render camera this component projects through at `aspect`
    /// (width over height): `fov` stays the horizontal angle at every
    /// aspect, so a taller view shows more above and below. Every view of a
    /// scene camera, the game view, thumbnails and the camera gizmo, builds
    /// its projection here.
    pub fn camera(&self, aspect: f32) -> Camera {
        Camera::new(aspect, self.fov, self.near_plane, self.far_plane)
    }
}

impl Component for ComponentCamera {
    /// Main camera selection skips a disabled camera.
    fn can_disable(&self) -> bool {
        true
    }
}

impl ComponentGizmos for ComponentCamera {
    fn draw_gizmos(this: HookTarget<Self>, ctx: ComponentReadContext, gizmos: &mut Gizmos) {
        let ComponentReadContext {
            scene, game_object, ..
        } = ctx;
        this.read(scene, |component| {
            let transform = scene.world_transform(game_object);
            gizmos.set_color(&Vec4::new(1.0, 1.0, 1.0, 1.0));
            gizmos.icon(GizmoIcon::Camera, &transform.position, 1.0);
            let camera = component.camera(gizmos.game_view_aspect());
            gizmos.wire_frustum(&transform, &camera);
        });
    }
}

#[cfg(test)]
mod tests;
