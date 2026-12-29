//! The inverse kinematics demo's walker: a person who walks around a course and slides a hand
//! along its rails.

use calyx_engine::assets::animation_graph::AnimationParameterValue;
use calyx_engine::component::{
    component, ComponentAnimator, ComponentEventContext, ComponentLimbIk, ComponentUpdate,
    HookTarget,
};
use calyx_engine::input::Input;
use calyx_engine::math::Transform;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, GameObjectRef, Scene};
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec3, Vec3};

/// How near the walker comes to a stop before it heads for the next one.
const NEAR: f32 = 0.7;
/// How fast it turns, in radians per second.
const TURN: f32 = 1.9;
/// How fast its height follows the course, per second.
const RISE: f32 = 12.0;
/// How far ahead of the shoulder the hand holds the rail.
const AHEAD: f32 = 0.36;
/// Seconds until the hand is on a rail, or back at its side.
const GRAB: f32 = 0.35;
/// How far the hand is raised on its way to a rail, so that it comes down on the rail from above.
const OVER: f32 = 0.1;
/// How far beside the rail, toward the body, the hand rises.
const BESIDE: f32 = 0.15;
/// How far the wrist is above a rail that the palm lies on.
const PALM: f32 = 0.035;

/// Walks its object from stop to stop around a course, and brings a hand to a rail that is near.
///
/// It moves the object and the hand's target. The IK components on the object do the rest.
#[component(uuid = "6a0e9d53-81cf-4d27-9f16-2b7c4e58a3d0", hooks(Update))]
#[derive(Clone)]
#[reflect_attr(name = "Course Walker")]
#[serde(default)]
pub struct ComponentCourseWalker {
    /// The object whose children are the stops, in hierarchy order. The last leads to the first.
    pub course: GameObjectRef,
    /// The object whose children are the rails. Each is as long as its scale along Z.
    pub rails: GameObjectRef,
    /// The hand bone, which has a Limb IK.
    pub hand: GameObjectRef,
    /// The bone where the arm of that hand begins.
    pub shoulder: GameObjectRef,
    /// The object that slides along the rail. Its child is the target of the hand.
    pub grip: GameObjectRef,
    /// In meters per second. The feet of the clip slide at any other speed than its own.
    #[reflect_attr(min = 0.0, speed = 0.01, unit = "m/s")]
    pub speed: f32,
    /// How far from the shoulder it takes hold of a rail.
    #[reflect_attr(min = 0.0, speed = 0.01, unit = "m")]
    pub reach: f32,
    #[serde(skip)]
    #[reflect_skip]
    next: usize,
}

impl Default for ComponentCourseWalker {
    fn default() -> Self {
        Self {
            course: Default::default(),
            rails: Default::default(),
            hand: Default::default(),
            shoulder: Default::default(),
            grip: Default::default(),
            speed: 1.29,
            reach: 0.7,
            next: 1,
        }
    }
}

/// The places of the children of `parent`, in hierarchy order.
fn children(scene: &Scene, parent: &GameObjectRef) -> Vec<Transform> {
    let parent = parent.game_object(scene);
    parent.map_or_else(Vec::new, |parent| {
        let children = scene.children_ordered(parent);
        children.map(|it| scene.world_transform(it)).collect()
    })
}

fn flat(way: Vec3) -> Vec3 {
    vec3(way.x, 0.0, way.z)
}

impl ComponentCourseWalker {
    /// The next place of an object that is at `place`, `seconds` later.
    fn walk(&mut self, stops: &[Vec3], place: &Transform, seconds: f32) -> Transform {
        let count = stops.len();
        let mut to = stops[self.next % count];
        if flat(to - place.position).norm() < NEAR {
            self.next = (self.next + 1) % count;
            to = stops[self.next];
        }
        let goal = UnitQuaternion::face_towards(&flat(to - place.position), &Vec3::y());
        let left = place.rotation.angle_to(&goal);
        let share = (TURN * seconds / left.max(1e-4)).min(1.0);
        let rotation = place.rotation.slerp(&goal, share);
        let mut position = place.position + rotation * Vec3::z() * self.speed * seconds;

        let from = stops[(self.next + count - 1) % count];
        let way = flat(to - from);
        let along = (position - from).dot(&way) / way.norm_squared().max(1e-6);
        let height = from.y + (to.y - from.y) * along.clamp(0.0, 1.0);
        position.y += (height - position.y) * (1.0 - (-RISE * seconds).exp());
        Transform::from_components(position, rotation, place.scale)
    }

    /// Where a hand holds the nearest rail, if the shoulder is near enough.
    fn hold(&self, rails: &[Transform], shoulder: &Vec3, body: &Transform) -> Option<Transform> {
        let ahead = shoulder + body.rotation * Vec3::z() * AHEAD;
        let holds = rails.iter().filter_map(|rail| {
            let way = rail.rotation * Vec3::z();
            let half = rail.scale.z / 2.0;
            let along = (ahead - rail.position).dot(&way);
            if along.abs() > half {
                return None;
            }
            let top = rail.rotation * Vec3::y() * (rail.scale.y / 2.0);
            let forward = way * way.dot(&(body.rotation * Vec3::z())).signum();
            let rotation = UnitQuaternion::face_towards(&forward, &Vec3::y());
            let place = rail.position + way * along + top;
            Some(Transform::from_components(
                place,
                rotation,
                Vec3::repeat(1.0),
            ))
        });
        let far = |hold: &Transform| (hold.position - shoulder).norm();
        holds
            .min_by(|a, b| far(a).total_cmp(&far(b)))
            .filter(|hold| far(hold) < self.reach)
    }

    /// Moves the grip along the rail and the hand to it or away. The body has gone `way`.
    fn grab(&self, scene: &mut Scene, body: &Transform, way: &Vec3, seconds: f32) -> Option<()> {
        let hand = self.hand.game_object(scene)?;
        let grip = self.grip.game_object(scene)?;
        let shoulder = scene.world_transform(self.shoulder.game_object(scene)?);
        let shoulder = shoulder.position;
        let hold = self.hold(&children(scene, &self.rails), &shoulder, body);
        let holds = hold.is_some();
        let step = if holds { seconds } else { -seconds } / GRAB;
        // Once let go, it goes along with the body, so that the hand does not reach back for it.
        let place = hold.unwrap_or_else(|| {
            let mut place = scene.world_transform(grip);
            place.position += way;
            place
        });
        scene.set_world_transform(grip, place.matrix());
        let share = scene.write_component::<ComponentLimbIk, _>(hand, |ik| {
            ik.weight = (ik.weight + step).clamp(0.0, 1.0);
            ik.weight
        })?;
        let target = scene.children_ordered(grip).next()?;
        let mut palm = scene.transform(target);
        palm.position.x = -BESIDE * (1.0 - share);
        // It lets go past the end of a rail, with nothing to rise over.
        let over = if holds { OVER } else { 0.0 };
        palm.position.y = PALM + over * (share * std::f32::consts::PI).sin();
        scene.set_transform(target, &palm.matrix());
        Some(())
    }
}

impl ComponentUpdate for ComponentCourseWalker {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            registries,
            scene,
            game_object,
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let Some(mut walker) = this.read(scene, Clone::clone) else {
            return;
        };
        let stops = children(scene, &walker.course);
        if stops.len() < 2 {
            return;
        }
        let stops: Vec<_> = stops.iter().map(|stop| stop.position).collect();
        let seconds = resources.time.delta_time();
        let before = scene.world_transform(game_object);
        let place = walker.walk(&stops, &before, seconds);
        scene.set_world_transform(game_object, place.matrix());
        walker.grab(scene, &place, &(place.position - before.position), seconds);
        this.write(scene, |it| it.next = walker.next);
        set_walking(registries, scene, game_object);
    }
}

fn set_walking(
    registries: &calyx_engine::registries::Registries,
    scene: &mut Scene,
    walker: GameObject,
) {
    scene.write_component::<ComponentAnimator, _>(walker, |animator| {
        animator.set_parameter(registries, "walking", AnimationParameterValue::Bool(true));
    });
}
