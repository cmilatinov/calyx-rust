use crate as calyx_engine;
use crate::component::{component, ComponentGizmos, ComponentReadContext, GroupMask, HookTarget};
use crate::navigation::{Agent, WalkBox};
use crate::render::{GizmoCategory, Gizmos};
use nalgebra_glm::{vec3, vec4, Vec3};

/// How far above the ground the gizmo draws the mesh.
const GIZMO_LIFT: f32 = 0.05;

/// Generates a navigation mesh, the ground an agent of one size can walk on,
/// from the colliders in a box.
///
/// Every enabled collider in the box and in `groups` counts, unless it moves:
/// one on a dynamic or kinematic body is left out. Terrain has no collider and
/// is left out too. The mesh is there when the scene starts, before any start
/// hook runs, so it holds the colliders the scene was saved with. A surface
/// added during play gets its mesh in the next frame. A static surface keeps
/// that mesh, and a [`Self::dynamic`] one follows its colliders. Read the mesh with
/// [`Scene::nav_mesh`](crate::scene::Scene::nav_mesh).
///
/// While the object is selected in the editor, the Scene view shows the mesh.
#[component(uuid = "4d1f7c0a-93b6-4e8e-a5d2-6c07b1e9f348", hooks(Gizmos))]
#[derive(Clone, Debug, PartialEq)]
#[reflect_attr(name = "Navigation Surface", category = "Navigation")]
#[serde(default)]
pub struct ComponentNavMeshSurface {
    /// The box's centre, from the object's position in world units. The box
    /// does not turn or scale with the object.
    #[reflect_attr(speed = 0.1)]
    pub center: Vec3,
    /// The box's size in world units.
    #[reflect_attr(speed = 0.1)]
    pub size: Vec3,
    /// The agent's radius. The mesh keeps this far from walls and ledges. A
    /// smaller radius gives a finer mesh that takes longer to generate.
    #[reflect_attr(min = 0.05, speed = 0.01)]
    pub agent_radius: f32,
    /// The clearance the agent needs above the ground.
    #[reflect_attr(min = 0.05, speed = 0.01)]
    pub agent_height: f32,
    /// The highest step the agent climbs.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub step_height: f32,
    /// The steepest ground the agent walks on, in degrees from level.
    #[reflect_attr(min = 0.0, max = 89.0, speed = 0.1, unit = "°")]
    pub max_slope: f32,
    /// The collision groups that count: a collider counts when it belongs to
    /// one of them.
    pub groups: GroupMask,
    /// Whether the mesh follows changes to its colliders during play. Use it
    /// where code spawns, moves or removes colliders that stand still
    /// afterwards, such as walls and doors.
    pub dynamic: bool,
}

impl Default for ComponentNavMeshSurface {
    fn default() -> Self {
        Self {
            center: Vec3::zeros(),
            size: vec3(20.0, 10.0, 20.0),
            agent_radius: 0.5,
            agent_height: 2.0,
            step_height: 0.4,
            max_slope: 45.0,
            groups: GroupMask::ALL,
            dynamic: false,
        }
    }
}

impl ComponentNavMeshSurface {
    /// The agent that walks on the mesh.
    pub fn agent(&self) -> Agent {
        Agent {
            radius: self.agent_radius,
            height: self.agent_height,
            step_height: self.step_height,
            max_slope: self.max_slope.to_radians(),
        }
    }

    /// The box in world space, for an object at `position`.
    pub fn walk_box(&self, position: Vec3) -> WalkBox {
        let center = position + self.center;
        WalkBox {
            min: center - self.size * 0.5,
            max: center + self.size * 0.5,
        }
    }
}

impl ComponentGizmos for ComponentNavMeshSurface {
    const CATEGORY: GizmoCategory = GizmoCategory::Navigation;

    /// While the object is selected: the box and the mesh.
    fn draw_gizmos(this: HookTarget<Self>, ctx: ComponentReadContext, gizmos: &mut Gizmos) {
        let ComponentReadContext {
            scene, game_object, ..
        } = ctx;
        if gizmos.selected_object() != Some(scene.uuid(game_object)) {
            return;
        }
        let position = scene.world_transform(game_object).position;
        let Some(walk_box) = this.read(scene, |surface| surface.walk_box(position)) else {
            return;
        };
        gizmos.set_color(&vec4(0.6, 0.85, 1.0, 1.0));
        gizmos.wire_cube(
            &((walk_box.min + walk_box.max) * 0.5),
            &(walk_box.max - walk_box.min),
        );
        let Some(mesh) = scene.nav_mesh(game_object) else {
            return;
        };
        gizmos.set_color(&vec4(0.1, 0.75, 1.0, 1.0));
        let lift = vec3(0.0, GIZMO_LIFT, 0.0);
        for [a, b, c] in mesh.ground() {
            let [a, b, c] = [a + lift, b + lift, c + lift];
            gizmos.line(&a, &b);
            gizmos.line(&b, &c);
            gizmos.line(&c, &a);
        }
    }
}
