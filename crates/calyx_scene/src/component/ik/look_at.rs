use super::{bones_with, part, rest_pose, turn};
use crate as calyx_engine;
use crate::component::{
    component, ComponentAnimator, ComponentBone, ComponentGizmos, ComponentReadContext, HookTarget,
};
use crate::math::ik::turn_toward;
use crate::render::{GizmoCategory, Gizmos};
use crate::scene::{GameObject, GameObjectRef, Scene};
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec4, Vec3};

const GIZMO_LENGTH: f32 = 0.5;
const GIZMO_TARGET_RADIUS: f32 = 0.06;

/// Turns a head, an eye or any other bone toward a target object. It sits on that bone, under a
/// [`ComponentAnimator`] that plays a graph, and works during Play only.
///
/// The bone looks where the animator's object faces, along +Z, when the skeleton is in its rest
/// pose.
#[component(
    uuid = "a3f1d2c8-0e95-4d6b-8b1a-94c7e05d2f76",
    hooks(Gizmos),
    can_disable
)]
#[derive(Clone)]
#[reflect_attr(name = "Look At IK", category = "Animation")]
#[serde(default)]
pub struct ComponentLookAtIk {
    /// What it looks at. Without one it looks where it is animated to.
    pub target: GameObjectRef,
    /// How far it turns away from where it is animated to look, at most.
    #[reflect_attr(min = 0.0, max = 180.0, speed = 0.5, unit = "°")]
    pub max_angle: f32,
    /// How many bones above it turn along, such as the neck and the chest. All turn by the same
    /// share.
    pub bones_above: u32,
    /// How fast it turns to a new target, at most.
    #[reflect_attr(min = 0.0, speed = 1.0, unit = "°/s")]
    pub speed: f32,
    /// How much of the correction is applied, from 0 to 1.
    #[reflect_attr(min = 0.0, max = 1.0, speed = 0.01)]
    pub weight: f32,
    /// The turn it has reached, against the animator's object.
    #[reflect_skip]
    #[serde(skip)]
    turned: UnitQuaternion<f32>,
}

impl Default for ComponentLookAtIk {
    fn default() -> Self {
        Self {
            target: Default::default(),
            max_angle: 70.0,
            bones_above: 1,
            speed: 360.0,
            weight: 1.0,
            turned: UnitQuaternion::identity(),
        }
    }
}

impl ComponentLookAtIk {
    pub(super) fn apply(scene: &mut Scene, animator: GameObject, seconds: f32) -> bool {
        let heads = bones_with::<Self>(scene, animator);
        for head in &heads {
            let look = scene.read_component::<Self, _, _>(*head, Clone::clone);
            let Some(mut look) = look else {
                continue;
            };
            look.look(scene, animator, *head, seconds);
            scene.write_component::<Self, _>(*head, |it| it.turned = look.turned);
        }
        !heads.is_empty()
    }

    fn look(&mut self, scene: &mut Scene, animator: GameObject, head: GameObject, seconds: f32) {
        let body = scene.world_transform(animator).rotation;
        let rest = rest_pose(scene, animator, head).rotation;
        let looks = |scene: &Scene| {
            let head = scene.world_transform(head);
            (head.rotation * rest.inverse() * Vec3::z(), head.position)
        };
        let (way, eye) = looks(scene);
        let limit = self.max_angle.to_radians();
        let goal = self
            .target
            .game_object(scene)
            .map_or_else(UnitQuaternion::identity, |target| {
                let to = scene.world_transform(target).position - eye;
                body.inverse() * turn_toward(&way, &to, limit) * body
            });
        let left = self.turned.angle_to(&goal);
        let step = self.speed.to_radians() * seconds;
        self.turned = if left > step {
            part(&self.turned, &goal, step / left)
        } else {
            goal
        };

        let weight = self.weight.clamp(0.0, 1.0);
        let whole = part(&UnitQuaternion::identity(), &self.turned, weight);
        let mut bones: Vec<_> = scene
            .ancestors(head)
            .take_while(|it| scene.has::<ComponentBone>(*it))
            .take(self.bones_above as usize)
            .collect();
        bones.insert(0, head);
        let share = part(
            &UnitQuaternion::identity(),
            &whole,
            1.0 / bones.len() as f32,
        );
        let share = body * share * body.inverse();
        // Each one takes those below it along, so the head ends up with the whole turn.
        for bone in bones {
            turn(scene, bone, &share);
        }
    }
}

impl ComponentGizmos for ComponentLookAtIk {
    const CATEGORY: GizmoCategory = GizmoCategory::Animation;

    /// Where it looks and where its target is.
    fn draw_gizmos(this: HookTarget<Self>, ctx: ComponentReadContext, gizmos: &mut Gizmos) {
        let ComponentReadContext {
            scene, game_object, ..
        } = ctx;
        let Some(animator) = scene.ancestor_with::<ComponentAnimator>(game_object) else {
            return;
        };
        if !scene.is_component_enabled::<Self>(game_object) {
            return;
        }
        let head = scene.world_transform(game_object);
        let rest = rest_pose(scene, animator, game_object).rotation;
        this.read(scene, |look| {
            gizmos.set_depth_test_enabled(false);
            gizmos.set_color(&vec4(0.2, 0.9, 1.0, 1.0));
            let way = head.rotation * rest.inverse() * Vec3::z();
            gizmos.line(&head.position, &(head.position + way * GIZMO_LENGTH));
            if let Some(target) = look.target.game_object(scene) {
                let target = scene.world_transform(target).position;
                gizmos.set_color(&vec4(1.0, 0.85, 0.1, 1.0));
                gizmos.wire_sphere(&target, GIZMO_TARGET_RADIUS);
                gizmos.line(&head.position, &target);
            }
            gizmos.set_depth_test_enabled(true);
        });
    }
}
