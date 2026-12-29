//! Inverse kinematics on bare joints: where the joints of a limb go so that its end is on a target,
//! how far a head turns toward something, and where a foot stands. Nothing here knows a scene, a
//! skeleton or physics.

use nalgebra::{Unit, UnitQuaternion};
use nalgebra_glm::{vec3, Vec3};

/// The three joints of two bones, such as shoulder, elbow and wrist.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limb {
    pub root: Vec3,
    pub middle: Vec3,
    pub end: Vec3,
}

impl Limb {
    /// Bends two bones of the `lengths`, upper and lower, from `root` until their end is on
    /// `target`. The middle joint goes to the side that `bend` points to. If the target is too far
    /// or too near, the limb is stretched or folded toward it.
    pub fn solve(root: &Vec3, lengths: [f32; 2], target: &Vec3, bend: &Vec3) -> Self {
        let [upper, lower] = lengths;
        let to = target - root;
        let far = to.norm();
        // A target on the root has no direction. The limb folds to any side of its bend then.
        let way = to
            .try_normalize(1e-6)
            .unwrap_or_else(|| across(&bend.try_normalize(1e-6).unwrap_or_else(Vec3::y)));
        let reach = far.clamp((upper - lower).abs(), upper + lower);
        let side = (bend - way * bend.dot(&way))
            .try_normalize(1e-6)
            .unwrap_or_else(|| across(&way));
        // How far along the way to the target the middle joint is, and how far beside it.
        let along = if reach > 1e-6 {
            (upper * upper - lower * lower + reach * reach) / (2.0 * reach)
        } else {
            0.0
        };
        let beside = (upper * upper - along * along).max(0.0).sqrt();
        Self {
            root: *root,
            middle: root + way * along + side * beside,
            end: root + way * reach,
        }
    }

    /// The lengths of the upper and the lower bone.
    pub fn lengths(&self) -> [f32; 2] {
        [
            (self.middle - self.root).norm(),
            (self.end - self.middle).norm(),
        ]
    }

    /// How near the end of two bones of the `lengths` comes to their root when the middle joint
    /// bends by at most `limit` radians from straight.
    pub fn nearest(lengths: [f32; 2], limit: f32) -> f32 {
        let [upper, lower] = lengths;
        let limit = limit.clamp(0.0, std::f32::consts::PI);
        (upper * upper + lower * lower + 2.0 * upper * lower * limit.cos())
            .max(0.0)
            .sqrt()
    }

    /// The turns that take the upper and the lower bone from how this limb holds them to how `to`
    /// does. Put each in front of the rotation that its bone has in the same space.
    pub fn turns(&self, to: &Limb) -> [UnitQuaternion<f32>; 2] {
        let upper = turn_between(&(self.middle - self.root), &(to.middle - to.root));
        let lower = turn_between(&(upper * (self.end - self.middle)), &(to.end - to.middle));
        [upper, lower * upper]
    }
}

/// The turn that takes the direction `from` toward the direction `to` by the shortest way, but by
/// at most `limit` radians.
pub fn turn_toward(from: &Vec3, to: &Vec3, limit: f32) -> UnitQuaternion<f32> {
    let turn = turn_between(from, to);
    match turn.axis_angle() {
        Some((axis, angle)) if angle > limit => {
            UnitQuaternion::from_axis_angle(&axis, limit.max(0.0))
        }
        _ => turn,
    }
}

/// How far the `hip` has to go down, against `up`, until a leg of the length `leg` reaches the
/// `ankle`. 0 if it does already, or if going down does not help.
pub fn drop_to_reach(hip: &Vec3, ankle: &Vec3, leg: f32, up: &Vec3) -> f32 {
    let to = hip - ankle;
    let high = to.dot(up);
    let beside = (to - up * high).norm_squared();
    let spare = leg * leg - beside;
    if spare <= 0.0 {
        return 0.0;
    }
    (high - spare.sqrt()).max(0.0)
}

/// Any direction square to the unit vector `v`.
fn across(v: &Vec3) -> Vec3 {
    let other = if v.x.abs() < 0.7 {
        Vec3::x()
    } else {
        Vec3::y()
    };
    v.cross(&other).normalize()
}

/// The shortest turn from one direction to another, also between opposite ones.
fn turn_between(from: &Vec3, to: &Vec3) -> UnitQuaternion<f32> {
    let (Some(from), Some(to)) = (from.try_normalize(1e-6), to.try_normalize(1e-6)) else {
        return UnitQuaternion::identity();
    };
    let cross = from.cross(&to);
    let angle = cross.norm().atan2(from.dot(&to));
    let axis = Unit::try_new(cross, 1e-6).or_else(|| {
        // Opposite directions leave the axis open.
        (angle > 1.0).then(|| Unit::new_unchecked(across(&from)))
    });
    axis.map_or_else(UnitQuaternion::identity, |axis| {
        UnitQuaternion::from_axis_angle(&axis, angle)
    })
}

/// How a foot is held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FootPose {
    pub ankle: Vec3,
    pub rotation: UnitQuaternion<f32>,
}

/// The surface near a foot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    /// How far above the asked point it is, or below it if negative.
    pub rise: f32,
    /// The direction away from it, one long.
    pub normal: Vec3,
}

impl Ground {
    /// The ground for a whole sole, from that below its ankle and that below its ball, which is
    /// `ball` away along the flat ground. With one of them on an edge the sole is on the higher
    /// one, and where the ground bends upward it touches both.
    pub fn below_sole(
        ankle: Option<Self>,
        toes: Option<Self>,
        ball: &Vec3,
        up: &Vec3,
    ) -> Option<Self> {
        let (Some(heel), Some(front)) = (ankle, toes) else {
            return ankle.or(toes);
        };
        // How much higher the plane of a ground is at the ball than at the ankle.
        let climb = |ground: &Self| -ground.normal.dot(ball) / ground.normal.dot(up).max(1e-3);
        let back = front.rise - climb(&front);
        if back >= heel.rise {
            return Some(Self {
                rise: back,
                ..front
            });
        }
        let most = heel.rise + climb(&heel);
        let length = ball.norm_squared();
        if front.rise <= most || length < 1e-8 {
            return Some(heel);
        }
        let normal = heel.normal / heel.normal.dot(up).max(1e-3);
        let normal = normal - ball * ((front.rise - most) / length);
        Some(Self {
            normal: normal.normalize(),
            ..heel
        })
    }
}

/// One frame of a foot's animation, as it would be on flat ground.
#[derive(Clone, Copy, Debug)]
pub struct FootStep {
    pub pose: FootPose,
    /// From the ankle to the middle of the sole, square to the sole, in the foot's own space. It also
    /// says which way the sole faces, so it is a millimeter or more long.
    pub sole: Vec3,
    /// Away from the flat ground of the animation, one long.
    pub up: Vec3,
    /// How far the sole is above that ground.
    pub height: f32,
    /// How fast the animation moves the foot over the ground, per second. A foot in the air rises
    /// before it comes to an edge on its way.
    pub velocity: Vec3,
    /// Whether the foot stands. It is held where it is from the first frame of this.
    pub down: bool,
    /// Where the leg begins and how long it is. A foot out of its reach lets go.
    pub hip: Vec3,
    pub leg: f32,
}

/// Up to this height above the ground a foot turns with the ground's slope, less the higher it is.
const NEAR: f32 = 0.10;
/// How fast a foot as high as [`NEAR`] follows a change of the ground's height, per second. A lower
/// one is faster.
const FOLLOWS: f32 = 14.0;
/// How many seconds ahead a foot in the air looks for an edge to rise over.
const AHEAD: f32 = 0.12;
/// How much of a rise it takes on from each of the points up to there, evenly spread.
const RISES: [f32; 4] = [1.0, 1.0, 0.66, 0.33];
/// Seconds in which a foot that has let go comes back to its animation.
const LEAVES: f32 = 0.12;

/// What is left of the place where a foot stood, which dies away in [`LEAVES`] seconds.
#[derive(Clone, Copy, Debug)]
struct Left {
    /// How far off along the ground it was from the animation.
    beside: Vec3,
    /// How it was turned against the animation.
    turn: UnitQuaternion<f32>,
    /// How far the ankle was from that of a foot in the air at that place, turned like it.
    way: Vec3,
    /// Seconds since.
    age: f32,
}

/// Keeps one foot on uneven ground and in place while it stands. Use one for each foot.
///
/// In the air the foot follows its animation, raised or lowered by the ground below it. While it
/// is down it stays where it came down, flat on the ground. When it lifts, or when the leg no longer
/// reaches it, it goes back to its animation without a jump.
#[derive(Clone, Copy, Debug, Default)]
pub struct FootPlacement {
    /// How far the ground below is from that of the animation.
    rise: Option<f32>,
    /// Where it stands.
    held: Option<FootPose>,
    /// It was down in the last frame.
    down: bool,
    left: Option<Left>,
}

impl FootPlacement {
    /// Where the foot stands, while it does.
    pub fn held(&self) -> Option<&FootPose> {
        self.held.as_ref()
    }

    /// Moves on by `seconds` and gives the foot. `ground` finds the surface nearest to a point along
    /// [`FootStep::up`], if there is one that the foot can stand on. It is asked for the point below
    /// the foot first, and in the air for some points ahead.
    pub fn step(
        &mut self,
        step: &FootStep,
        seconds: f32,
        ground: impl FnMut(&Vec3) -> Option<Ground>,
    ) -> FootPose {
        let lands = step.down && !self.down;
        self.down = step.down;
        let reaches = |pose: &FootPose| (pose.ankle - step.hip).norm() <= step.leg;
        if let Some(held) = self.held {
            if step.down && reaches(&held) {
                return held;
            }
            self.held = None;
            let off = held.ankle + held.rotation * step.sole
                - (step.pose.ankle + step.pose.rotation * step.sole);
            let beside = off - step.up * off.dot(&step.up);
            let turn = held.rotation * step.pose.rotation.inverse();
            let (free, _) = self.free(step, &beside, &turn, seconds, ground);
            self.left = Some(Left {
                beside,
                turn,
                way: held.ankle - free.ankle,
                age: 0.0,
            });
            return held;
        }
        self.left = self.left.and_then(|left| {
            let age = left.age + seconds;
            (age < LEAVES).then_some(Left { age, ..left })
        });
        let (mut beside, mut turn, mut way) =
            (Vec3::zeros(), UnitQuaternion::identity(), Vec3::zeros());
        if let Some(left) = self.left {
            let share = 1.0 - smooth(left.age / LEAVES);
            beside = left.beside * share;
            turn = turn.try_slerp(&left.turn, share, 1e-6).unwrap_or(turn);
            way = left.way * share;
        }
        let (mut pose, stands) = self.free(step, &beside, &turn, seconds, ground);
        if lands && stands && reaches(&pose) {
            // It stands as it is turned by now, and what was left of its height ends on the ground.
            self.held = Some(pose);
            self.left = None;
        } else {
            pose.ankle += way;
        }
        pose
    }

    /// The foot as animated but turned by `turn` and `beside` it along the ground, and whether it is on the ground.
    fn free(
        &mut self,
        step: &FootStep,
        beside: &Vec3,
        turn: &UnitQuaternion<f32>,
        seconds: f32,
        mut ground: impl FnMut(&Vec3) -> Option<Ground>,
    ) -> (FootPose, bool) {
        let FootPose { ankle, rotation } = step.pose;
        let height = if step.down { 0.0 } else { step.height.max(0.0) };
        // The point of the flat ground that is below the sole.
        let below = ankle + beside + rotation * step.sole - step.up * step.height;
        let rotation = turn * rotation;
        let found = ground(&below);
        let here = found.map_or(0.0, |ground| ground.rise);
        let mut goal = here;
        if !step.down {
            let way = step.velocity - step.up * step.velocity.dot(&step.up);
            let way = way.cap_magnitude(step.leg / 2.0 / AHEAD) * AHEAD;
            for (point, share) in (1..).zip(RISES) {
                let point = below + way * point as f32 / RISES.len() as f32;
                if let Some(ahead) = ground(&point) {
                    goal = goal.max(here + (ahead.rise - here) * share);
                }
            }
        }
        let was = self.rise.unwrap_or(goal);
        // Low feet follow at once and high ones slowly, so that a step below a foot in the air
        // does not make it jump.
        let share = if height > 0.0 {
            1.0 - (-FOLLOWS * seconds * NEAR / height).exp()
        } else {
            1.0
        };
        let rise = was + (goal - was) * share;
        self.rise = Some(rise);
        let sole = step
            .sole
            .try_normalize(1e-6)
            .unwrap_or_else(|| vec3(0.0, -1.0, 0.0));
        let normal = found.map_or(step.up, |ground| ground.normal);
        let flat = turn_between(&(rotation * -sole), &normal) * rotation;
        let turned = match found {
            Some(_) => rotation
                .try_slerp(&flat, 1.0 - smooth(height / NEAR), 1e-6)
                .unwrap_or(flat),
            None => rotation,
        };
        let on = below + step.up * (rise + if found.is_some() { height } else { step.height });
        let pose = FootPose {
            ankle: on - turned * step.sole,
            rotation: turned,
        };
        (pose, step.down && found.is_some())
    }
}

/// From 0 to 1, slow at both ends.
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests;
