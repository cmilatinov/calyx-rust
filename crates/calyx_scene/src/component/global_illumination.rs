use crate as calyx_engine;
use crate::component::{component, ComponentGizmos, ComponentReadContext, HookTarget};
use crate::render::{GizmoCategory, Gizmos};
use nalgebra_glm::{vec3, vec4, Vec3};

/// Lights every surface in a box with the light that bounces off the fixed
/// objects around it: a glowing panel lights the wall opposite, and a red
/// wall reddens the floor beside it.
///
/// In the box a surface gets only the sky light that the fixed objects let
/// through, so a closed room gets none.
///
/// The light is measured at probes, points that fill the box in a grid and
/// that the scene never holds as objects. Moving objects in the box receive
/// the light and add none. A scene uses one volume, its first enabled one.
///
/// `docs/design/rendering/global-illumination.md` says which objects count as
/// fixed and where the light can be wrong.
#[component(
    uuid = "5b0e6c52-1f0a-4e0c-9d5f-3a7f6b8c2d41",
    hooks(Gizmos),
    can_disable
)]
#[derive(Clone, Copy, Debug, PartialEq)]
#[reflect_attr(name = "Global Illumination Volume", category = "Rendering")]
#[serde(default)]
pub struct ComponentGlobalIlluminationVolume {
    /// The box's centre, from the object's position in world units. The box
    /// does not turn or scale with the object.
    #[reflect_attr(speed = 0.1)]
    pub center: Vec3,
    /// The box's size in world units. Surfaces on its sides are in it, so it
    /// may fit a room exactly.
    #[reflect_attr(speed = 0.1)]
    pub size: Vec3,
    /// The greatest distance between two neighbouring probes, in world units.
    /// Closer probes show finer changes of the light and take longer to
    /// compute.
    #[reflect_attr(min = 0.25, speed = 0.05)]
    pub probe_spacing: f32,
    /// Multiplier on the bounced light. It does not change the sky light.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub strength: f32,
}

impl Default for ComponentGlobalIlluminationVolume {
    fn default() -> Self {
        Self {
            center: Vec3::zeros(),
            size: vec3(20.0, 10.0, 20.0),
            probe_spacing: 2.0,
            strength: 1.0,
        }
    }
}

impl ComponentGizmos for ComponentGlobalIlluminationVolume {
    const CATEGORY: GizmoCategory = GizmoCategory::Lights;

    /// While the object is selected: the box.
    fn draw_gizmos(this: HookTarget<Self>, ctx: ComponentReadContext, gizmos: &mut Gizmos) {
        let ComponentReadContext {
            scene, game_object, ..
        } = ctx;
        if gizmos.selected_object() != Some(scene.uuid(game_object)) {
            return;
        }
        let position = scene.world_transform(game_object).position;
        if let Some((center, size)) = this.read(scene, |volume| (volume.center, volume.size)) {
            gizmos.set_color(&vec4(1.0, 0.85, 0.4, 1.0));
            gizmos.wire_cube(&(position + center), &size);
        }
    }
}
