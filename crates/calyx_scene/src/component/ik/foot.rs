use super::{bend_of, part, rest_pose, turn_to, Chain};
use crate as calyx_engine;
use crate::component::{component, ComponentGizmos, ComponentReadContext, GroupMask, HookTarget};
use crate::math::ik::{drop_to_reach, FootPlacement, FootPose, FootStep, Ground};
use crate::physics::PhysicsQuery;
use crate::render::{GizmoCategory, Gizmos};
use crate::scene::{GameObject, GameObjectRef, Scene};
use nalgebra_glm::{vec4, Vec3};

/// How fast the hips follow the drop that the legs need, per second.
const HIPS: f32 = 14.0;
/// How much further than the ground the hips may go down, so that a leg reaches a foot behind.
const SPARE: f32 = 0.05;
/// The steepest ground a foot stands on, as the cosine of its angle: 60 degrees.
const STEEP: f32 = 0.5;
/// How much of a leg's length is used. The last bit straightens a knee with a snap.
const LEG: f32 = 0.998;
const GIZMO_CROSS: f32 = 0.12;

/// Puts the feet of a character on the colliders below them, and keeps each foot in place while it
/// stands. It sits on the object with the [`ComponentAnimator`], which has to play a graph, and
/// works during Play only.
///
/// The animation is taken for one on flat ground at the height of that object, and +Y of the object
/// is up. Any number of feet will do. Each bends the two bones above it.
///
/// [`ComponentAnimator`]: crate::component::ComponentAnimator
#[component(
    uuid = "e8b7046d-1f3a-49c2-b6d5-70a92e4c15fb",
    hooks(Gizmos),
    can_disable
)]
#[derive(Clone)]
#[reflect_attr(name = "Foot IK", category = "Animation")]
#[serde(default)]
pub struct ComponentFootIk {
    /// The foot bones, at the ankles.
    pub feet: Vec<GameObjectRef>,
    /// The bone that goes down when a leg is too short. Without one the feet do what they can.
    pub hips: GameObjectRef,
    /// How far the sole is below the ankle.
    #[reflect_attr(min = 0.0, speed = 0.005)]
    pub sole_height: f32,
    /// A foot whose sole is animated lower than this above the ground stands.
    #[reflect_attr(min = 0.0, speed = 0.005)]
    pub lift_height: f32,
    /// How far above or below the object's height a foot looks for ground.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub step_height: f32,
    /// The collision groups that are ground. The colliders of the character itself never are.
    pub ground: GroupMask,
    /// How much of the correction is applied, from 0 to 1.
    #[reflect_attr(min = 0.0, max = 1.0, speed = 0.01)]
    pub weight: f32,
    #[reflect_skip]
    #[serde(skip)]
    state: Walk,
}

impl Default for ComponentFootIk {
    fn default() -> Self {
        Self {
            feet: Vec::new(),
            hips: Default::default(),
            sole_height: 0.08,
            lift_height: 0.03,
            step_height: 0.4,
            ground: GroupMask::ALL,
            weight: 1.0,
            state: Walk::default(),
        }
    }
}

/// What it remembers from frame to frame.
#[derive(Clone, Default)]
struct Walk {
    feet: Vec<FootPlacement>,
    /// How far the hips are down.
    drop: f32,
    /// The animator's clock and place then.
    last: Option<(f32, Vec3)>,
    /// Where the feet have found ground, for the gizmos.
    contacts: Vec<(Vec3, Vec3)>,
}

/// One foot as it is animated.
struct Leg {
    chain: Chain,
    /// Its place among the feet of the component.
    index: usize,
    step: FootStep,
    ground: Option<Ground>,
}

impl ComponentFootIk {
    pub(super) fn apply(scene: &mut Scene, animator: GameObject, seconds: f32, clock: f32) -> bool {
        if !scene.is_component_enabled::<Self>(animator) {
            return false;
        }
        let Some(mut ik) = scene.write_component::<Self, _>(animator, std::mem::take) else {
            return false;
        };
        ik.place(scene, animator, seconds, clock);
        scene.write_component::<Self, _>(animator, |it| *it = ik);
        true
    }

    fn place(&mut self, scene: &mut Scene, animator: GameObject, seconds: f32, clock: f32) {
        let body = scene.world_transform(animator);
        let up = body.rotation * Vec3::y();
        let mut legs = self.legs(scene, animator, &body.position, &up);
        let longest = legs.iter().map(|leg| leg.step.leg).fold(0.0, f32::max);
        // After a pause of its own or a jump of the object, the old places mean nothing.
        let goes_on = self.state.last.is_some_and(|(then, there)| {
            clock - then <= seconds * 1.5 + 1e-4 && (body.position - there).norm() < longest
        });
        if !goes_on || self.state.feet.len() != self.feet.len() {
            self.state = Walk {
                feet: vec![FootPlacement::default(); self.feet.len()],
                ..Default::default()
            };
        }
        self.state.last = Some((clock, body.position));

        let weight = self.weight.clamp(0.0, 1.0);
        // The hips go down no further than the lowest ground under a foot that stands asks for.
        let deepest = legs
            .iter()
            .filter(|leg| leg.step.down)
            .filter_map(|leg| leg.ground)
            .map(|ground| -ground.rise)
            .fold(0.0, f32::max);
        let most = deepest + SPARE;
        let mut need: f32 = 0.0;
        let mut poses = Vec::new();
        self.state.contacts.clear();
        for leg in &mut legs {
            let hip = leg.step.hip;
            leg.step.hip = hip - up * most;
            let mut found = None;
            let placement = &mut self.state.feet[leg.index];
            let pose = placement.step(&leg.step, seconds, |below| {
                found = Self::ground(scene, animator, self.ground, self.step_height, below, &up)
                    .map(|ground| (below + up * ground.rise, ground));
                found.map(|(_, ground)| ground)
            });
            if let Some(held) = placement.held() {
                let point = held.ankle + held.rotation * leg.step.sole;
                let normal = -(held.rotation * leg.step.sole).normalize();
                self.state.contacts.push((point, normal));
            } else if let Some((point, ground)) = found {
                self.state.contacts.push((point, ground.normal));
            }
            let was = leg.step.pose;
            let pose = FootPose {
                ankle: was.ankle + (pose.ankle - was.ankle) * weight,
                rotation: part(&was.rotation, &pose.rotation, weight),
            };
            need = need.max(drop_to_reach(&hip, &pose.ankle, leg.step.leg, &up).min(most));
            poses.push(pose);
        }

        self.state.drop += (need - self.state.drop) * (1.0 - (-HIPS * seconds).exp());
        if let Some(hips) = self.hips.game_object(scene) {
            let mut at = scene.world_transform(hips);
            at.position -= up * self.state.drop;
            scene.set_world_transform(hips, at.matrix());
        }
        for (leg, pose) in legs.iter().zip(poses) {
            let mut bend = bend_of(&leg.chain.limb(scene));
            if bend.norm() < 1e-3 {
                bend = body.rotation * Vec3::z();
            }
            leg.chain.reach(scene, &pose.ankle, &bend);
            turn_to(scene, leg.chain.end, &pose.rotation);
        }
    }

    /// The feet as they are animated, and the ground below each.
    fn legs(&self, scene: &Scene, animator: GameObject, floor: &Vec3, up: &Vec3) -> Vec<Leg> {
        let feet = self.feet.iter().enumerate();
        feet.filter_map(|(index, foot)| {
            let chain = Chain::ending_in(scene, foot.game_object(scene)?)?;
            let limb = chain.limb(scene);
            let foot = scene.world_transform(chain.end);
            // The sole is flat on the ground in the rest pose.
            let rest = rest_pose(scene, animator, chain.end).rotation;
            let sole = rest.inverse() * Vec3::y() * -self.sole_height;
            let height = (foot.position - floor).dot(up) - self.sole_height;
            let step = FootStep {
                pose: FootPose {
                    ankle: foot.position,
                    rotation: foot.rotation,
                },
                sole,
                up: *up,
                height: (foot.position + foot.rotation * sole - floor).dot(up),
                down: height < self.lift_height,
                hip: limb.root,
                leg: limb.lengths().iter().sum::<f32>() * LEG,
            };
            let below = foot.position + foot.rotation * sole - up * step.height;
            let ground = Self::ground(scene, animator, self.ground, self.step_height, &below, up);
            Some(Leg {
                chain,
                index,
                step,
                ground,
            })
        })
        .collect()
    }

    /// The ground at most `step` above or below `point`.
    fn ground(
        scene: &Scene,
        animator: GameObject,
        groups: GroupMask,
        step: f32,
        point: &Vec3,
        up: &Vec3,
    ) -> Option<Ground> {
        let others = |object: GameObject| {
            !scene.is_descendant(animator, object)
                && !scene.ancestors(animator).any(|it| it == object)
                && scene
                    .read_component::<crate::component::ComponentCollider, _, _>(object, |it| {
                        it.groups.memberships & groups.0 != 0
                    })
                    .unwrap_or(false)
        };
        let query = PhysicsQuery::default().filtered(&others);
        let from = point + up * step;
        let hit = scene
            .physics()
            .cast_ray(from, -up, 2.0 * step, true, query)?;
        // A ray that begins in a collider meets a step too high to stand on.
        (hit.distance > 0.0 && hit.normal.dot(up) > STEEP).then(|| Ground {
            rise: step - hit.distance,
            normal: hit.normal,
        })
    }
}

impl ComponentGizmos for ComponentFootIk {
    const CATEGORY: GizmoCategory = GizmoCategory::Animation;

    /// The legs, and in Play a cross on the ground of each foot with the ground's normal.
    fn draw_gizmos(this: HookTarget<Self>, ctx: ComponentReadContext, gizmos: &mut Gizmos) {
        let ComponentReadContext {
            scene, game_object, ..
        } = ctx;
        if !scene.is_component_enabled::<Self>(game_object) {
            return;
        }
        this.read(scene, |ik| {
            gizmos.set_depth_test_enabled(false);
            gizmos.set_color(&vec4(0.2, 0.9, 1.0, 1.0));
            for foot in ik.feet.iter().filter_map(|foot| foot.game_object(scene)) {
                if let Some(chain) = Chain::ending_in(scene, foot) {
                    let limb = chain.limb(scene);
                    gizmos.line(&limb.root, &limb.middle);
                    gizmos.line(&limb.middle, &limb.end);
                }
            }
            gizmos.set_color(&vec4(0.2, 1.0, 0.35, 1.0));
            for (point, normal) in &ik.state.contacts {
                let side = if normal.x.abs() < 0.7 {
                    normal.cross(&Vec3::x()).normalize()
                } else {
                    normal.cross(&Vec3::z()).normalize()
                };
                for way in [side, normal.cross(&side)] {
                    let way = way * GIZMO_CROSS;
                    gizmos.line(&(point - way), &(point + way));
                }
                gizmos.line(point, &(point + normal * GIZMO_CROSS * 2.0));
            }
            gizmos.set_depth_test_enabled(true);
        });
    }
}
