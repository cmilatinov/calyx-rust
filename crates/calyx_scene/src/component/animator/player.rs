//! Runs an animation graph without a scene: which state it is in, how far the state has played,
//! and how the bones are held, also while one state goes over into the next.

use crate::assets::animation::Animation;
use crate::assets::animation_graph::{
    AnimationClip, AnimationCondition, AnimationGraph, AnimationMotion,
    AnimationParameterCondition, AnimationParameterValue, AnimationTransition, BoolCondition,
    FloatCondition, IntCondition,
};
use crate::assets::{AssetAccess, AssetRef};
use crate::math::Transform;
use crate::registries::Registries;
use nalgebra::UnitQuaternion;
use nalgebra_glm::Vec3;
use petgraph::prelude::{EdgeRef, NodeIndex};
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

/// Where an [`AnimationPlayer`] finds the clips that a graph names.
pub trait AnimationClips {
    /// Calls `read` with the clip, if there is one.
    fn with_clip<R>(
        &self,
        clip: &AssetRef<Animation>,
        read: impl FnOnce(&Animation) -> R,
    ) -> Option<R>;
}

impl AnimationClips for Registries {
    fn with_clip<R>(
        &self,
        clip: &AssetRef<Animation>,
        read: impl FnOnce(&Animation) -> R,
    ) -> Option<R> {
        clip.get_ref(self).map(|clip| read(&clip.read()))
    }
}

/// Clips that a game made itself, by the id its graph gives them.
impl AnimationClips for HashMap<Uuid, Arc<Animation>> {
    fn with_clip<R>(
        &self,
        clip: &AssetRef<Animation>,
        read: impl FnOnce(&Animation) -> R,
    ) -> Option<R> {
        self.get(&clip.id()).map(|clip| read(clip))
    }
}

/// Runs the state machine of an [`AnimationGraph`].
///
/// Each frame, call [`step`](Self::step), read the bones with
/// [`bone_transform`](Self::bone_transform), then [`advance`](Self::advance) by the frame's time.
/// [`ComponentAnimator`](super::ComponentAnimator) does so for the skinned meshes of a scene.
///
/// A transition enters its target state at once. For its duration, what is left of the pose and
/// the speed that each bone had in the state before dies away over the new state's motion
/// (inertialization). So neither jumps, also when a transition starts in the middle of another.
#[derive(Default, Clone)]
pub struct AnimationPlayer {
    parameters: HashMap<Uuid, AnimationParameterValue>,
    state: Option<NodeIndex>,
    /// Seconds into the state's motion.
    state_time: f32,
    /// Normalized time the current state's transitions were last checked at, so an exit time that
    /// a frame steps over is still met.
    checked: Option<f32>,
    /// Seconds played in total.
    clock: f64,
    /// How many states were entered from another one. Bones that have seen fewer have to go over.
    entered: u32,
    /// Seconds since the last of them was, and how many it takes to go over.
    fade_time: f32,
    fade_duration: f32,
}

impl AnimationPlayer {
    /// The parameters by id. A trigger is among them while it is set, until a transition that
    /// waits for it begins.
    pub fn parameters(&self) -> &HashMap<Uuid, AnimationParameterValue> {
        &self.parameters
    }

    /// The parameters, to change them.
    pub fn parameters_mut(&mut self) -> &mut HashMap<Uuid, AnimationParameterValue> {
        &mut self.parameters
    }

    /// Sets the parameter called `name` to what `setter` makes of its value. Returns whether
    /// `graph` has one.
    pub fn set_parameter_with(
        &mut self,
        graph: &AnimationGraph,
        name: &str,
        setter: impl FnOnce(Option<AnimationParameterValue>) -> AnimationParameterValue,
    ) -> bool {
        let Some(parameter) = graph.parameters.iter().find(|it| it.name == name) else {
            return false;
        };
        let value = setter(self.parameters.get(&parameter.id).copied());
        self.parameters.insert(parameter.id, value);
        true
    }

    /// The state it is in, from the moment that the transition to it begins.
    pub fn state(&self) -> Option<NodeIndex> {
        self.state
    }

    /// Whether the last transition is still under way.
    pub fn is_fading(&self) -> bool {
        self.fade_time < self.fade_duration
    }

    /// How often the current state's motion has played, so 0.5 is halfway through the first time.
    /// `None` without a state, or if its motion has no length.
    pub fn normalized_time(
        &self,
        graph: &AnimationGraph,
        clips: &impl AnimationClips,
    ) -> Option<f32> {
        let motion = &graph.node_weight(self.state?)?.motion;
        self.motion_length(clips, motion)
            .map(|length| self.state_time / length)
    }

    /// Goes over to the state called `name` within `duration` seconds, from any state and in the
    /// middle of any transition. The state begins at `offset`, a fraction of its motion. Returns
    /// whether `graph` has such a state.
    pub fn cross_fade(
        &mut self,
        graph: &AnimationGraph,
        clips: &impl AnimationClips,
        name: &str,
        duration: f32,
        offset: f32,
    ) -> bool {
        let Some(state) = graph.node_indices().find(|it| graph[*it].name == name) else {
            return false;
        };
        self.init(graph);
        self.enter(graph, clips, state, duration, offset);
        true
    }

    /// Enters the start state of `graph` if it is in none yet.
    fn init(&mut self, graph: &AnimationGraph) {
        // The editor can remove the state it is in.
        if self.state.is_some_and(|it| graph.contains_node(it)) {
            return;
        }
        // A parameter that is set already keeps its value. A trigger is not set at first.
        for param in graph.parameters.iter().filter(|it| !it.value.is_trigger()) {
            self.parameters.entry(param.id).or_insert(param.value);
        }
        self.state = graph
            .start_node
            .and_then(|id| graph.node_indices().find(|it| graph[*it].id == id));
        self.state_time = 0.0;
        self.checked = None;
    }

    /// Starts the first transition out of the current state that may start now, if any. While one
    /// is under way no other starts by itself.
    pub fn step(&mut self, graph: &AnimationGraph, clips: &impl AnimationClips) {
        self.init(graph);
        if self.is_fading() {
            return;
        }
        let Some(state) = self.state else {
            return;
        };
        let motion = &graph[state].motion;
        let normalized_time = self.normalized_time(graph, clips);
        let checked = std::mem::replace(&mut self.checked, normalized_time);
        let begun = graph.edges(state).find(|edge| {
            let transition = edge.weight();
            exit_time_reached(transition, loops(motion), checked, normalized_time)
                && transition
                    .conditions
                    .iter()
                    .all(|it| condition_satisfied(&self.parameters, it))
        });
        let Some(begun) = begun else {
            return;
        };
        let (target, transition) = (begun.target(), begun.weight());
        // It takes back the triggers it waited for, so that each sets off one transition.
        for condition in &transition.conditions {
            if matches!(condition.condition, AnimationCondition::Trigger) {
                self.parameters.remove(&condition.parameter);
            }
        }
        self.enter(graph, clips, target, transition.duration, transition.offset);
    }

    fn enter(
        &mut self,
        graph: &AnimationGraph,
        clips: &impl AnimationClips,
        state: NodeIndex,
        duration: f32,
        offset: f32,
    ) {
        let length = self.motion_length(clips, &graph[state].motion);
        self.state = Some(state);
        self.state_time = offset * length.unwrap_or(0.0);
        self.checked = length.map(|_| offset);
        self.entered = self.entered.wrapping_add(1);
        self.fade_time = 0.0;
        self.fade_duration = duration.max(0.0);
    }

    /// Lets `seconds` pass.
    pub fn advance(&mut self, seconds: f32) {
        self.clock += f64::from(seconds);
        self.state_time += seconds;
        self.fade_time += seconds;
    }

    /// How the bone called `name` is held in its parent now. `skeleton` remembers how its bones
    /// moved: use the same one each frame, and one for each skeleton. A bone that the motion does
    /// not animate has its `bind_pose`. `None` without a state.
    pub fn bone_transform(
        &self,
        graph: &AnimationGraph,
        clips: &impl AnimationClips,
        skeleton: &mut SkeletonMotion,
        name: &str,
        bind_pose: &Transform,
    ) -> Option<Transform> {
        let motion = &graph.node_weight(self.state?)?.motion;
        let now = self.motion_transform(clips, motion, name, self.state_time, bind_pose);
        let Some(bone) = skeleton.bones.get_mut(name) else {
            let bone = BoneMotion {
                held: now,
                speed: BoneSpeed::default(),
                clock: self.clock,
                entered: self.entered,
                left: None,
            };
            skeleton.bones.insert(name.to_owned(), bone);
            return Some(now);
        };
        let passed = (self.clock - bone.clock) as f32;
        let own_speed = || self.motion_speed(clips, motion, name, self.state_time, bind_pose);
        if bone.entered != self.entered {
            bone.entered = self.entered;
            if self.fade_duration > 0.0 {
                // Where it would be by now had it gone on, against where the new state has it.
                let was = bone.speed.after(&bone.held, passed.min(self.fade_duration));
                bone.left = Some(BoneRest::new(
                    &was,
                    &bone.speed,
                    &now,
                    &own_speed(),
                    self.fade_duration,
                ));
            } else {
                // The jump itself is no speed.
                bone.left = None;
                bone.speed = own_speed();
                bone.held = now;
                bone.clock = self.clock;
                return Some(now);
            }
        }
        if !self.is_fading() {
            bone.left = None;
        }
        let held = bone.left.as_ref().map_or(now, |left| {
            left.over(&now, self.fade_time / self.fade_duration)
        });
        // Without time passed, as in a pause, it still has the speed it had. So it has where a clip
        // starts again: the way from its last pose to its first is no speed.
        if passed > 0.0 && !self.starts_again(clips, motion, self.state_time - passed) {
            bone.speed = BoneSpeed::between(&bone.held, &held, passed);
        }
        bone.held = held;
        bone.clock = self.clock;
        Some(held)
    }

    /// Seconds one loop of `motion` lasts. A blend tree lasts the average of its clips' lengths,
    /// weighted by their current blend weights, as in Unity.
    fn motion_length(&self, clips: &impl AnimationClips, motion: &AnimationMotion) -> Option<f32> {
        if let AnimationMotion::AnimationClip(clip) = motion {
            return clips
                .with_clip(&clip.animation, |animation| {
                    animation.seconds() / clip.speed.abs()
                })
                .filter(|length| length.is_finite() && *length > 0.0);
        }
        let (weighted, total) = self
            .blended(motion)
            .into_iter()
            .filter_map(|(weight, motion)| Some((weight, self.motion_length(clips, motion)?)))
            .fold((0.0, 0.0), |(weighted, total), (weight, length)| {
                (weighted + weight * length, total + weight)
            });
        let length = weighted / total;
        (length.is_finite() && length > 0.0).then_some(length)
    }

    /// The motions that a blend tree mixes now, each with its weight.
    fn blended<'a>(&self, motion: &'a AnimationMotion) -> Vec<(f32, &'a AnimationMotion)> {
        match motion {
            AnimationMotion::AnimationClip(_) => vec![(1.0, motion)],
            AnimationMotion::BlendTree1D(tree) => tree
                .nearest_neighbors(2, &self.parameters)
                .into_iter()
                .map(|(weight, neighbor)| (weight, &neighbor.motion))
                .collect(),
            AnimationMotion::BlendTree2D(tree) => tree
                .nearest_neighbors(4, &self.parameters)
                .into_iter()
                .map(|(weight, neighbor)| (weight, &neighbor.motion))
                .collect(),
        }
    }

    /// Whether a clip of `motion` started again since the state's time was `before`.
    fn starts_again(
        &self,
        clips: &impl AnimationClips,
        motion: &AnimationMotion,
        before: f32,
    ) -> bool {
        if let AnimationMotion::AnimationClip(clip) = motion {
            return clip.looped
                && clips
                    .with_clip(&clip.animation, |animation| {
                        let lap = |time: f32| (clip.speed * time / animation.seconds()).floor();
                        lap(before) != lap(self.state_time)
                    })
                    .unwrap_or(false);
        }
        self.blended(motion)
            .into_iter()
            .any(|(_, motion)| self.starts_again(clips, motion, before))
    }

    /// How fast `motion` moves a bone at `time`.
    fn motion_speed(
        &self,
        clips: &impl AnimationClips,
        motion: &AnimationMotion,
        name: &str,
        time: f32,
        bind_pose: &Transform,
    ) -> BoneSpeed {
        if let AnimationMotion::AnimationClip(clip) = motion {
            return clips
                .with_clip(&clip.animation, |animation| {
                    let now = seconds_into(clip, animation, time);
                    let step = clip.speed * SPEED_STEP;
                    // Where the clip starts again, it is measured up to there and not across.
                    let ends = !(0.0..=animation.seconds()).contains(&(now + step));
                    let from = if clip.looped && ends { now - step } else { now };
                    let at = |time| animation.bone_transform(name, time, bind_pose);
                    BoneSpeed::between(&at(from), &at(from + step), SPEED_STEP)
                })
                .unwrap_or_default();
        }
        self.blended(motion)
            .into_iter()
            .fold(BoneSpeed::default(), |sum, (weight, motion)| {
                let speed = self.motion_speed(clips, motion, name, time, bind_pose);
                BoneSpeed {
                    way: sum.way + speed.way * weight,
                    turn: sum.turn + speed.turn * weight,
                }
            })
    }

    fn motion_transform(
        &self,
        clips: &impl AnimationClips,
        motion: &AnimationMotion,
        name: &str,
        time: f32,
        bind_pose: &Transform,
    ) -> Transform {
        if let AnimationMotion::AnimationClip(clip) = motion {
            return clips
                .with_clip(&clip.animation, |animation| {
                    animation.bone_transform(name, seconds_into(clip, animation, time), bind_pose)
                })
                .unwrap_or(*bind_pose);
        }
        let blended = self.blended(motion);
        if blended.is_empty() {
            crate::logging::warn_once(format!("empty-blend-tree:{motion:p}"), || {
                "Blend tree has no motions or no parameter; using bind pose".to_string()
            });
            return *bind_pose;
        }
        Transform::nlerp(blended.into_iter().map(|(weight, motion)| {
            let transform = self.motion_transform(clips, motion, name, time, bind_pose);
            (weight, transform)
        }))
    }
}

/// How far into `animation` a state that plays it as `clip` is after `time`.
fn seconds_into(clip: &AnimationClip, animation: &Animation, time: f32) -> f32 {
    let (time, length) = (clip.speed * time, animation.seconds());
    if clip.looped {
        time.rem_euclid(length)
    } else if clip.speed < 0.0 {
        length + time
    } else {
        time
    }
}

/// Whether `motion` starts again when it ends. A blend tree does if one of its motions does.
fn loops(motion: &AnimationMotion) -> bool {
    match motion {
        AnimationMotion::AnimationClip(clip) => clip.looped,
        AnimationMotion::BlendTree1D(tree) => tree.motions.iter().any(|it| loops(&it.motion)),
        AnimationMotion::BlendTree2D(tree) => tree.motions.iter().any(|it| loops(&it.motion)),
    }
}

/// Whether `transition` may start at `normalized_time`, the time in its source state over
/// the state's length. As in Unity, an exit time below 1 is met at that fraction of every
/// loop, and one of 1 or more is met once that many loops have played and then at the same
/// fraction of each later loop. An exit point that a frame steps over since
/// `checked_normalized_time`, the normalized time last checked in this state, is met too,
/// even when the frame lands in the next loop before the exit fraction. A state without a
/// length, such as one whose clip is missing, does not hold its transitions back. A motion that
/// does not loop stays at its end, past every exit time up to there.
fn exit_time_reached(
    transition: &AnimationTransition,
    looped: bool,
    checked_normalized_time: Option<f32>,
    normalized_time: Option<f32>,
) -> bool {
    if !transition.has_exit_time {
        return true;
    }
    let Some(normalized_time) = normalized_time else {
        return true;
    };
    let exit_time = transition.exit_time;
    if normalized_time >= exit_time && (!looped || normalized_time.fract() >= exit_time.fract()) {
        return true;
    }
    // The exit points are `exit_time + k` for every whole k >= 0. Find the first one after
    // the last check and see whether this frame has reached it.
    checked_normalized_time.is_some_and(|checked| {
        let next_exit_point = if checked < exit_time {
            exit_time
        } else {
            exit_time + (checked - exit_time).floor() + 1.0
        };
        next_exit_point <= normalized_time
    })
}

fn condition_satisfied(
    parameters: &HashMap<Uuid, AnimationParameterValue>,
    condition: &AnimationParameterCondition,
) -> bool {
    parameters
        .get(&condition.parameter)
        .map(|p| match (p, &condition.condition) {
            (_, AnimationCondition::None) => false,
            (
                AnimationParameterValue::Float(param),
                AnimationCondition::Float(FloatCondition::Less(value)),
            ) => *param < *value,
            (
                AnimationParameterValue::Float(param),
                AnimationCondition::Float(FloatCondition::Greater(value)),
            ) => *param > *value,
            (
                AnimationParameterValue::Int(param),
                AnimationCondition::Int(IntCondition::Less(value)),
            ) => *param < *value,
            (
                AnimationParameterValue::Int(param),
                AnimationCondition::Int(IntCondition::Greater(value)),
            ) => *param > *value,
            (
                AnimationParameterValue::Int(param),
                AnimationCondition::Int(IntCondition::Equal(value)),
            ) => *param == *value,
            (
                AnimationParameterValue::Int(param),
                AnimationCondition::Int(IntCondition::NotEqual(value)),
            ) => *param != *value,
            (
                AnimationParameterValue::Bool(param),
                AnimationCondition::Bool(BoolCondition::True),
            ) => *param,
            (
                AnimationParameterValue::Bool(param),
                AnimationCondition::Bool(BoolCondition::False),
            ) => !*param,
            (AnimationParameterValue::Trigger, AnimationCondition::Trigger) => true,
            _ => false,
        })
        .unwrap_or(false)
}

/// Seconds over which the speed of a state's motion is measured as the state is entered.
const SPEED_STEP: f32 = 1.0 / 120.0;

/// How the bones of one skeleton moved up to now. See [`AnimationPlayer::bone_transform`].
#[derive(Default, Clone)]
pub struct SkeletonMotion {
    bones: HashMap<String, BoneMotion>,
}

#[derive(Clone)]
struct BoneMotion {
    held: Transform,
    speed: BoneSpeed,
    /// What the player's clock and count of entered states were then.
    clock: f64,
    entered: u32,
    left: Option<BoneRest>,
}

/// Per second: a way, and a turn about an axis as long as its angle.
#[derive(Default, Clone, Copy)]
struct BoneSpeed {
    way: Vec3,
    turn: Vec3,
}

impl BoneSpeed {
    fn between(from: &Transform, to: &Transform, seconds: f32) -> Self {
        Self {
            way: (to.position - from.position) / seconds,
            turn: turn_between(&from.rotation, &to.rotation) / seconds,
        }
    }

    fn after(&self, from: &Transform, seconds: f32) -> Transform {
        Transform {
            position: from.position + self.way * seconds,
            rotation: UnitQuaternion::new(self.turn * seconds) * from.rotation,
            scale: from.scale,
        }
    }
}

/// The turn that takes `from` to `to` the short way round.
fn turn_between(from: &UnitQuaternion<f32>, to: &UnitQuaternion<f32>) -> Vec3 {
    let turn = to * from.inverse();
    let turn = if turn.w < 0.0 {
        UnitQuaternion::new_unchecked(-turn.into_inner())
    } else {
        turn
    };
    turn.scaled_axis()
}

/// How far a bone was from where a new state has it, as the state was entered.
#[derive(Clone)]
struct BoneRest {
    way: Fading,
    turn: Fading,
    scale: Fading,
}

impl BoneRest {
    fn new(
        was: &Transform,
        was_speed: &BoneSpeed,
        now: &Transform,
        now_speed: &BoneSpeed,
        duration: f32,
    ) -> Self {
        let turn = turn_between(&now.rotation, &was.rotation);
        Self {
            way: Fading::new(
                was.position - now.position,
                (was_speed.way - now_speed.way) * duration,
            ),
            turn: Fading::new(turn, (was_speed.turn - now_speed.turn) * duration),
            scale: Fading::new(was.scale - now.scale, Vec3::zeros()),
        }
    }

    /// The transform `target` with what is left at `at`, from 0 to 1 over the transition.
    fn over(&self, target: &Transform, at: f32) -> Transform {
        Transform {
            position: target.position + self.way.at(at),
            rotation: UnitQuaternion::new(self.turn.at(at)) * target.rotation,
            scale: target.scale + self.scale.at(at),
        }
    }
}

/// Goes from a value with a speed to zero at rest, within 1.
#[derive(Clone)]
struct Fading {
    from: Vec3,
    speed: Vec3,
    /// How long the speed takes to die away.
    brake: f32,
}

impl Fading {
    /// The speed may take it about this many times as far as it is from zero. A higher one dies
    /// away sooner, or the bone would swing far past before it turns round.
    const FAR: f32 = 5.0;
    /// The speed takes this long at least, so that it never stops with a jerk.
    const LEAST: f32 = 0.5;

    fn new(from: Vec3, speed: Vec3) -> Self {
        let brake =
            (from.norm() * Self::FAR / speed.norm().max(f32::EPSILON)).clamp(Self::LEAST, 1.0);
        Self { from, speed, brake }
    }

    fn at(&self, t: f32) -> Vec3 {
        let k = (t / self.brake).min(1.0);
        let from = 1.0 - 10.0 * t.powi(3) + 15.0 * t.powi(4) - 6.0 * t.powi(5);
        let speed = k - 6.0 * k.powi(3) + 8.0 * k.powi(4) - 3.0 * k.powi(5);
        self.from * from + self.speed * (self.brake * speed)
    }
}

#[cfg(test)]
mod tests;
