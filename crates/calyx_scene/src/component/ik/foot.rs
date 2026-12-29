use super::{bend_of, part, rest_pose, turn_to, Chain};
use crate as calyx_engine;
use crate::component::{component, ComponentGizmos, ComponentReadContext, GroupMask, HookTarget};
use crate::math::ik::{drop_to_reach, FootPlacement, FootPose, FootStep, Ground};
use crate::physics::PhysicsQuery;
use crate::render::{GizmoCategory, Gizmos};
use crate::scene::{GameObject, GameObjectRef, Scene};
use nalgebra::{Isometry3, Point3};
use nalgebra_glm::{vec4, Vec3};

/// How fast the hips follow the drop that the legs need, per second.
const HIPS: f32 = 14.0;
/// How much further than the ground the hips may go down, so that a leg reaches a foot behind.
const SPARE: f32 = 0.05;
/// The steepest ground a foot stands on, as the cosine of its angle: 60 degrees.
const STEEP: f32 = 0.5;
/// A foot stands if its animation moves it slower than this over the ground, in leg lengths per
/// second. Feet swing low just before they come down.
const SWINGS: f32 = 0.7;
/// Over about how many seconds the speed of the object is measured.
const WHILE: f32 = 0.1;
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
    /// How far the ball of the foot is ahead of the ankle, along +Z of the object in the rest pose.
    /// The sole stands on what is below both. Zero for a paw or a hoof.
    #[reflect_attr(min = 0.0, speed = 0.005)]
    pub ball_distance: f32,
    /// A foot whose sole is animated lower than this above the ground stands, unless it swings.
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
            ball_distance: 0.14,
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
    /// Where the ankles were animated to, in the space of the object, and nothing on the first
    /// frame.
    ankles: Vec<Option<Point3<f32>>>,
    /// How far the object has carried each ankle lately, and in how many seconds. Both fade over
    /// [`WHILE`].
    ways: Vec<Vec3>,
    seconds: f32,
    /// How far the hips are down.
    drop: f32,
    last: Option<Last>,
    /// Where the feet have found ground, for the gizmos.
    contacts: Vec<(Vec3, Vec3)>,
}

/// The frame before.
#[derive(Clone)]
struct Last {
    seconds: f32,
    /// The animator's clock at its end.
    clock: f32,
    body: Isometry3<f32>,
}

/// One foot as it is animated.
struct Leg {
    chain: Chain,
    /// Its place among the feet of the component.
    index: usize,
    step: FootStep,
    /// From the ankle to the ball along the flat ground.
    ball: Vec3,
    ground: Option<Ground>,
}

impl Walk {
    /// How fast the ankle of the foot at `index` goes over the ground, unless this is its first
    /// frame. The object is at `body` now.
    fn velocity(
        &mut self,
        index: usize,
        ankle: &Vec3,
        body: &Isometry3<f32>,
        seconds: f32,
    ) -> Option<Vec3> {
        let ankle = Point3::from(*ankle);
        let was = self.ankles[index].replace(body.inverse() * ankle)?;
        let last = self.last.as_ref()?;
        let carried = body * was;
        // The clip shows what the last frame's seconds have added to its clock.
        let animated = (ankle - carried) / last.seconds.max(1e-4);
        // Physics moves the object in steps of its own, and other code before or after the animator,
        // so its way in one frame does not fit that frame's seconds. Over a while it does.
        let way = &mut self.ways[index];
        *way = *way * (-seconds / WHILE).exp() + (carried - last.body * was);
        Some(animated + *way / self.seconds.max(1e-4))
    }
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
        let last = self.state.last.take().filter(|last| {
            let way = body.position - last.body.translation.vector;
            (clock - last.clock).abs() < 1e-4 && way.norm() < longest
        });
        if last.is_none() || self.state.feet.len() != self.feet.len() {
            self.state = Walk {
                feet: vec![FootPlacement::default(); self.feet.len()],
                ankles: vec![None; self.feet.len()],
                ways: vec![Vec3::zeros(); self.feet.len()],
                ..Default::default()
            };
        }
        let now = Isometry3::from_parts(body.position.into(), body.rotation);
        if last.is_some() {
            self.state.seconds = self.state.seconds * (-seconds / WHILE).exp() + seconds;
        }
        self.state.last = last;
        for leg in &mut legs {
            let ankle = &leg.step.pose.ankle;
            if let Some(way) = self.state.velocity(leg.index, ankle, &now, seconds) {
                leg.step.velocity = way - up * way.dot(&up);
                leg.step.down &= leg.step.velocity.norm() <= SWINGS * leg.step.leg;
            }
        }
        self.state.last = Some(Last {
            seconds,
            clock: clock + seconds,
            body: now,
        });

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
            let mut placement = self.state.feet[leg.index];
            let pose = placement.step(&leg.step, seconds, |below| {
                self.below_sole(scene, animator, below, &leg.ball, &up)
            });
            self.state.feet[leg.index] = placement;
            if let Some(held) = placement.held() {
                let point = held.ankle + held.rotation * leg.step.sole;
                let normal = -(held.rotation * leg.step.sole).normalize();
                self.state.contacts.push((point, normal));
            } else if let Some(ground) = leg.ground {
                let sole = leg.step.pose.ankle + leg.step.pose.rotation * leg.step.sole;
                let point = sole + up * (ground.rise - leg.step.height);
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
            // It is never zero long, since it also says which way the sole faces.
            let sole_height = self.sole_height.max(1e-3);
            let sole = rest.inverse() * Vec3::y() * -sole_height;
            let height = (foot.position - floor).dot(up) - sole_height;
            let step = FootStep {
                pose: FootPose {
                    ankle: foot.position,
                    rotation: foot.rotation,
                },
                sole,
                up: *up,
                velocity: Vec3::zeros(),
                height: (foot.position + foot.rotation * sole - floor).dot(up),
                down: height < self.lift_height,
                hip: limb.root,
                leg: limb.lengths().iter().sum::<f32>() * LEG,
            };
            let below = foot.position + foot.rotation * sole - up * step.height;
            let front = foot.rotation * rest.inverse() * Vec3::z();
            let front = (front - up * front.dot(up)).try_normalize(1e-3);
            let ball = front.map_or_else(Vec3::zeros, |front| front * self.ball_distance);
            let ground = self.below_sole(scene, animator, &below, &ball, up);
            Some(Leg {
                chain,
                index,
                step,
                ball,
                ground,
            })
        })
        .collect()
    }

    /// The ground for a sole whose ankle is above `point`.
    fn below_sole(
        &self,
        scene: &Scene,
        animator: GameObject,
        point: &Vec3,
        ball: &Vec3,
        up: &Vec3,
    ) -> Option<Ground> {
        let ground =
            |at: &Vec3| Self::ground(scene, animator, self.ground, self.step_height, at, up);
        let ankle = ground(point);
        if *ball == Vec3::zeros() {
            return ankle;
        }
        Ground::below_sole(ankle, ground(&(point + ball)), ball, up)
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
        (hit.distance > 0.0 && hit.normal.dot(up) > STEEP).then_some(Ground {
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
