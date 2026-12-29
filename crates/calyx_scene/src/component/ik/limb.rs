use super::{bend_of, bones_with, part, rest_pose, turn_to, Chain};
use crate as calyx_engine;
use crate::component::{component, ComponentGizmos, ComponentReadContext, HookTarget};
use crate::math::ik::Limb;
use crate::render::{GizmoCategory, Gizmos};
use crate::scene::{GameObject, GameObjectRef, Scene};
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec4, Vec3};

const GIZMO_TARGET_RADIUS: f32 = 0.04;
/// Degrees from which on a limit is none.
const OFF: f32 = 180.0;

/// Brings a hand, a foot or the end of any other limb to a target object, by bending the two bones
/// above it. It sits on the bone at the end, under a [`ComponentAnimator`] that plays a graph.
///
/// It works during Play only. A target that another component moves in the same frame may be one
/// frame old, but not one that a bone of the same skeleton carries.
///
/// [`ComponentAnimator`]: crate::component::ComponentAnimator
#[component(
    uuid = "5d0c3a1e-7b64-4f0e-9a57-2c8f61e4b390",
    hooks(Gizmos),
    can_disable
)]
#[derive(Clone)]
#[reflect_attr(name = "Limb IK", category = "Animation")]
#[serde(default)]
pub struct ComponentLimbIk {
    /// Where the bone goes. Without one the limb stays as animated.
    pub target: GameObjectRef,
    /// What the elbow or knee points to. Without one it bends the way it is animated.
    pub bend_toward: GameObjectRef,
    /// The bone where the limb begins, such as the upper arm. Without one it is the parent of the
    /// lower bone.
    pub upper: GameObjectRef,
    /// The bone that bends against the upper one, such as the forearm. Without one it is the parent
    /// of this bone, which is wrong if there is a twist bone between them.
    pub lower: GameObjectRef,
    /// Whether the bone also takes the target's rotation.
    pub match_rotation: bool,
    /// How far the elbow or knee bends from straight to reach the target, at most. The bone stops
    /// short of a target that is nearer.
    #[reflect_attr(min = 0.0, max = 180.0, speed = 0.5, unit = "°")]
    pub max_bend: f32,
    /// How far the bone turns from its rest pose to take the target's rotation, at most. It is
    /// measured against the lower bone, so it limits a wrist or an ankle.
    #[reflect_attr(min = 0.0, max = 180.0, speed = 0.5, unit = "°")]
    pub max_turn: f32,
    /// How much of the correction is applied, from 0 to 1.
    #[reflect_attr(min = 0.0, max = 1.0, speed = 0.01)]
    pub weight: f32,
}

impl Default for ComponentLimbIk {
    fn default() -> Self {
        Self {
            target: Default::default(),
            bend_toward: Default::default(),
            upper: Default::default(),
            lower: Default::default(),
            match_rotation: false,
            max_bend: 180.0,
            max_turn: 180.0,
            weight: 1.0,
        }
    }
}

impl ComponentLimbIk {
    fn chain(&self, scene: &Scene, end: GameObject) -> Option<Chain> {
        let [upper, lower] = [&self.upper, &self.lower].map(|bone| bone.game_object(scene));
        Chain::through(scene, end, upper, lower)
    }

    pub(super) fn apply(scene: &mut Scene, animator: GameObject) -> bool {
        let mut limbs: Vec<(Self, Chain, GameObject)> = bones_with::<Self>(scene, animator)
            .into_iter()
            .filter_map(|end| {
                let limb = scene.read_component::<Self, _, _>(end, Clone::clone)?;
                let target = limb.target.game_object(scene)?;
                let chain = limb.chain(scene, end)?;
                Some((limb, chain, target))
            })
            .collect();
        let any = !limbs.is_empty();
        while !limbs.is_empty() {
            // A target that another limb carries moves with it, so that limb comes first.
            let free = |target: GameObject, own: GameObject| {
                !limbs.iter().any(|(_, other, _)| {
                    other.end != own && scene.is_descendant(other.root, target)
                })
            };
            let next = limbs
                .iter()
                .position(|(_, it, target)| free(*target, it.end));
            // Two that carry each other's targets have no first one.
            let (limb, chain, target) = limbs.remove(next.unwrap_or(0));
            limb.bend(scene, &chain, target);
        }
        any
    }

    fn bend(&self, scene: &mut Scene, chain: &Chain, target: GameObject) {
        let weight = self.weight.clamp(0.0, 1.0);
        if weight == 0.0 {
            return;
        }
        let limb = chain.limb(scene);
        let target = scene.world_transform(target);
        let was = scene.world_transform(chain.end).rotation;
        let toward = self.bend_toward.game_object(scene);
        let toward = toward.map(|it| scene.world_transform(it).position);
        // How the hand is held against the forearm: animated, and at full weight. Between two poses
        // that keep to the limit it does so too, whatever the arm does.
        let limited = self.match_rotation && self.max_turn < OFF;
        let held = limited.then(|| {
            let animated = held_at_rest(scene, chain).inverse() * was;
            let bones = [chain.root, chain.middle];
            let before = bones.map(|it| scene.transform(it).matrix());
            let (goal, bend) = self.aim(&limb, &target.position, toward, 1.0);
            chain.reach(scene, &goal, &bend);
            let full = held_at_rest(scene, chain).inverse() * target.rotation;
            for (bone, matrix) in bones.iter().zip(&before) {
                scene.set_transform(*bone, matrix);
            }
            (animated, full)
        });
        let (goal, bend) = self.aim(&limb, &target.position, toward, weight);
        chain.reach(scene, &goal, &bend);
        if let Some((animated, full)) = held {
            let limit = self.max_turn.to_radians();
            let held = part(&animated, &within(&full, limit), weight);
            let held = within(&held, limit.max(animated.angle()));
            let rotation = held_at_rest(scene, chain) * held;
            turn_to(scene, chain.end, &rotation);
        } else if self.match_rotation {
            turn_to(scene, chain.end, &part(&was, &target.rotation, weight));
        }
    }

    /// Where the end of `limb` goes at a `weight`, and which way its middle joint is bent then.
    fn aim(&self, limb: &Limb, target: &Vec3, toward: Option<Vec3>, weight: f32) -> (Vec3, Vec3) {
        let animated = bend_of(limb);
        let to = toward.map(|it| it - limb.root);
        if self.max_bend < OFF {
            let nearest = Limb::nearest(limb.lengths(), self.max_bend.to_radians());
            return part_round(limb, target, nearest, &to.unwrap_or(animated), weight);
        }
        let share = |way: Vec3| way.try_normalize(1e-6).unwrap_or(way);
        let bend = to.map_or(animated, |to| {
            share(animated) * (1.0 - weight) + share(to) * weight
        });
        (limb.end + (target - limb.end) * weight, bend)
    }
}

/// How the lower bone of `chain` holds the end bone in the rest pose, in the world.
fn held_at_rest(scene: &Scene, chain: &Chain) -> UnitQuaternion<f32> {
    scene.world_transform(chain.middle).rotation
        * rest_pose(scene, chain.middle, chain.end).rotation
}

/// `turn`, or as much of it as `limit` radians allow.
fn within(turn: &UnitQuaternion<f32>, limit: f32) -> UnitQuaternion<f32> {
    let angle = turn.angle();
    if angle > limit {
        part(&UnitQuaternion::identity(), turn, limit / angle)
    } else {
        *turn
    }
}

/// The place `weight` of the way from the end of `limb` to `target`, but no nearer to its root
/// than `nearest`, and the side its middle joint is on then. The limb turns there as a whole: on
/// the straight way, which may lead past its root, it would fold.
fn part_round(limb: &Limb, target: &Vec3, nearest: f32, bend: &Vec3, weight: f32) -> (Vec3, Vec3) {
    let (from, to) = (limb.end - limb.root, target - limb.root);
    let far = from.norm() + (to.norm().max(nearest) - from.norm()) * weight;
    let frame = |way: &Vec3, side: &Vec3| UnitQuaternion::face_towards(way, side);
    let way = from.try_normalize(1e-6).unwrap_or_else(Vec3::z);
    // A straight limb bends to where it will be bent.
    let side = [bend_of(limb), *bend, Vec3::y(), Vec3::x()]
        .into_iter()
        .find(|side| way.cross(side).norm() > 1e-4 * side.norm().max(1e-2))
        .unwrap_or_else(Vec3::y);
    let was = frame(&way, &side);
    let way = to.try_normalize(1e-6).unwrap_or(way);
    let side = if way.cross(bend).norm() > 1e-4 {
        *bend
    } else {
        was * Vec3::y()
    };
    let now = part(&was, &frame(&way, &side), weight);
    (limb.root + now * Vec3::z() * far, now * Vec3::y())
}

impl ComponentGizmos for ComponentLimbIk {
    const CATEGORY: GizmoCategory = GizmoCategory::Animation;

    /// The two bones, a line to the target, and one from the middle joint to what it bends toward.
    fn draw_gizmos(this: HookTarget<Self>, ctx: ComponentReadContext, gizmos: &mut Gizmos) {
        let ComponentReadContext {
            scene, game_object, ..
        } = ctx;
        if !scene.is_component_enabled::<Self>(game_object) {
            return;
        }
        this.read(scene, |ik| {
            let Some(chain) = ik.chain(scene, game_object) else {
                return;
            };
            let limb = chain.limb(scene);
            gizmos.set_depth_test_enabled(false);
            gizmos.set_color(&vec4(0.2, 0.9, 1.0, 1.0));
            gizmos.line(&limb.root, &limb.middle);
            gizmos.line(&limb.middle, &limb.end);
            if let Some(target) = ik.target.game_object(scene) {
                let target = scene.world_transform(target).position;
                gizmos.set_color(&vec4(1.0, 0.85, 0.1, 1.0));
                gizmos.wire_sphere(&target, GIZMO_TARGET_RADIUS);
                gizmos.line(&limb.end, &target);
            }
            if let Some(toward) = ik.bend_toward.game_object(scene) {
                gizmos.set_color(&vec4(1.0, 0.35, 0.9, 1.0));
                gizmos.line(&limb.middle, &scene.world_transform(toward).position);
            }
            gizmos.set_depth_test_enabled(true);
        });
    }
}
