use super::{bend_of, bones_with, part, rest_pose, turn_to, Chain};
use crate as calyx_engine;
use crate::component::{component, ComponentGizmos, ComponentReadContext, HookTarget};
use crate::math::ik::Limb;
use crate::render::{GizmoCategory, Gizmos};
use crate::scene::{GameObject, GameObjectRef, Scene};
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec4, Vec3};

const GIZMO_TARGET_RADIUS: f32 = 0.04;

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
        let mut bend = bend_of(&limb);
        if let Some(toward) = self.bend_toward.game_object(scene) {
            let to = scene.world_transform(toward).position - limb.root;
            let share = |way: Vec3| way.try_normalize(1e-6).unwrap_or(way);
            bend = share(bend) * (1.0 - weight) + share(to) * weight;
        }
        let nearest = Limb::nearest(limb.lengths(), self.max_bend.to_radians());
        let aim = no_nearer(&limb, &target.position, nearest);
        // On the way there it folds no further either, unless it is animated to.
        let nearest = nearest.min((limb.end - limb.root).norm());
        let goal = no_nearer(&limb, &(limb.end + (aim - limb.end) * weight), nearest);
        chain.reach(scene, &goal, &bend);
        if self.match_rotation {
            let to = self.within_turn(scene, chain, &target.rotation);
            turn_to(scene, chain.end, &part(&was, &to, weight));
        }
    }

    /// `rotation` for the bone at the end, or as much of it as `max_turn` allows.
    fn within_turn(
        &self,
        scene: &Scene,
        chain: &Chain,
        rotation: &UnitQuaternion<f32>,
    ) -> UnitQuaternion<f32> {
        let limit = self.max_turn.to_radians();
        let rest = scene.world_transform(chain.middle).rotation
            * rest_pose(scene, chain.middle, chain.end).rotation;
        let angle = rest.angle_to(rotation);
        if angle > limit {
            part(&rest, rotation, limit / angle)
        } else {
            *rotation
        }
    }
}

/// `place`, or if it is nearer to the root of `limb` than `nearest`, the place that far away.
fn no_nearer(limb: &Limb, place: &Vec3, nearest: f32) -> Vec3 {
    let to = place - limb.root;
    if to.norm() >= nearest {
        return *place;
    }
    let way = to.try_normalize(1e-6);
    let way = way.or_else(|| (limb.end - limb.root).try_normalize(1e-6));
    way.map_or(*place, |way| limb.root + way * nearest)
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
