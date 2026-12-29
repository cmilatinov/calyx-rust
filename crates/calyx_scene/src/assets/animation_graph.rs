use crate as calyx_engine;
use crate::assets::animation::Animation;
use crate::assets::error::AssetError;
use crate::assets::{Asset, AssetRef, AssetRegistry, LoadedAsset};
use crate::math::Distance;
use crate::registries::Registries;
use crate::ui::UiPoint;
use calyx_engine_derive::TypeUuid;
use lerp::Lerp;
use petgraph::prelude::StableGraph;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Error;
use std::ops::{Deref, DerefMut};
use std::path::Path;
use uuid::Uuid;

/// Blend-tree motion entry keyed by a threshold value.
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct BlendTreeMotion<T: Default + Clone> {
    /// Threshold or coordinate used to weight this motion.
    pub threshold: T,
    /// Motion played when this threshold is selected.
    pub motion: AnimationMotion,
}

/// Motion node stored inside an animation graph.
#[derive(Clone, Serialize, Deserialize)]
pub enum AnimationMotion {
    /// Direct animation clip playback.
    AnimationClip(AnimationClip),
    /// One-dimensional blend tree.
    BlendTree1D(BlendTree<1>),
    /// Two-dimensional blend tree.
    BlendTree2D(BlendTree<2>),
}

/// Leaf motion that plays one animation clip at a configurable speed.
#[derive(Clone, Serialize, Deserialize)]
pub struct AnimationClip {
    /// Playback speed multiplier.
    pub speed: f32,
    /// Referenced animation clip asset.
    pub animation: AssetRef<Animation>,
    /// Whether the clip starts again when it ends. It stays at its last frame otherwise.
    #[serde(default = "looped")]
    pub looped: bool,
}

/// Graphs saved before clips could end play them in loops.
fn looped() -> bool {
    true
}

impl Default for AnimationClip {
    fn default() -> Self {
        Self {
            speed: 1.0,
            animation: Default::default(),
            looped: looped(),
        }
    }
}

/// Generic N-dimensional blend tree.
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct BlendTree<const N: usize>
where
    [f32; N]: Default + Serialize + for<'a> Deserialize<'a>,
{
    /// Parameter UUIDs used to populate the blend-tree coordinate.
    pub parameters: Vec<Uuid>,
    /// Thresholded motions evaluated by the tree.
    pub motions: Vec<BlendTreeMotion<[f32; N]>>,
}

impl<const N: usize> BlendTree<N>
where
    [f32; N]: Default + Serialize + for<'a> Deserialize<'a>,
{
    /// Returns the dimensionality of the blend tree.
    pub const fn dimensions() -> usize
    where
        [f32; N]: Default + Serialize + for<'a> Deserialize<'a>,
    {
        N
    }
}

impl<const N: usize> BlendTree<N>
where
    [f32; N]: Default + Serialize + for<'a> Deserialize<'a>,
{
    /// Returns up to `n` weighted neighbors for the current parameter values.
    pub fn nearest_neighbors(
        &self,
        n: usize,
        parameters: &HashMap<Uuid, AnimationParameterValue>,
    ) -> Vec<(f32, &BlendTreeMotion<[f32; N]>)>
    where
        [f32; N]: Default + Serialize + for<'a> Deserialize<'a>,
    {
        let value: [f32; N] = std::array::from_fn(|idx| {
            self.parameters
                .get(idx)
                .and_then(|pid| match parameters.get(pid) {
                    Some(AnimationParameterValue::Float(value)) => Some(*value),
                    _ => None,
                })
                .unwrap_or(f32::NAN)
        });
        if value.iter().any(|value| value.is_nan()) {
            return vec![];
        }
        let mut motions = self
            .motions
            .iter()
            .map(|motion| {
                let dist = motion.threshold.distance(&value);
                let weight = if dist < f32::EPSILON {
                    f32::INFINITY
                } else {
                    1.0 / dist.powf(2.0)
                };
                (weight, motion)
            })
            .collect::<Vec<_>>();
        motions.sort_by(|a, b| b.0.total_cmp(&a.0));
        motions.truncate(n);
        if motions.is_empty() {
            return motions;
        }
        if motions[0].0 == f32::INFINITY {
            motions[0].0 = 1.0;
            motions.truncate(1);
        } else {
            let total_weight = motions.iter().map(|(d, _)| *d).sum::<f32>();
            for motion in &mut motions {
                motion.0 /= total_weight;
            }
        }
        motions
    }
}

impl Default for AnimationMotion {
    fn default() -> Self {
        Self::AnimationClip(Default::default())
    }
}

/// One state node in an [`AnimationGraph`].
#[derive(Clone, Serialize, Deserialize)]
pub struct AnimationNode {
    /// Stable node UUID.
    pub id: Uuid,
    /// Display name shown in editor tooling.
    pub name: String,
    /// Motion played by this node.
    pub motion: AnimationMotion,
    /// Where the editor's graph view centres the node.
    pub position: UiPoint,
}

/// Runtime animation parameter value.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum AnimationParameterValue {
    /// Floating-point parameter.
    Float(f32),
    /// Integer parameter.
    Int(i32),
    /// Boolean parameter.
    Bool(bool),
    /// A parameter that is set off and then sets off one transition. See
    /// [`ComponentAnimator::parameters`](crate::component::ComponentAnimator).
    Trigger,
}

impl AnimationParameterValue {
    /// Returns `true` when this value is [`AnimationParameterValue::Float`].
    pub fn is_float(&self) -> bool {
        matches!(self, Self::Float(_))
    }

    /// Returns `true` when this value is [`AnimationParameterValue::Int`].
    pub fn is_int(&self) -> bool {
        matches!(self, Self::Int(_))
    }

    /// Returns `true` when this value is [`AnimationParameterValue::Bool`].
    pub fn is_bool(&self) -> bool {
        matches!(self, Self::Bool(_))
    }

    /// Returns `true` when this value is [`AnimationParameterValue::Trigger`].
    pub fn is_trigger(&self) -> bool {
        matches!(self, Self::Trigger)
    }
}

impl Lerp<f32> for AnimationParameterValue {
    fn lerp(self, other: Self, t: f32) -> Self {
        match (self, other) {
            (AnimationParameterValue::Float(current), AnimationParameterValue::Float(other)) => {
                AnimationParameterValue::Float(current.lerp(other, t))
            }
            (AnimationParameterValue::Int(current), AnimationParameterValue::Int(other)) => {
                AnimationParameterValue::Int((current as f32).lerp(other as f32, t) as i32)
            }
            (AnimationParameterValue::Bool(current), AnimationParameterValue::Bool(other)) => {
                AnimationParameterValue::Bool(if t >= 0.5 { other } else { current })
            }
            (_, other) => other,
        }
    }
}

/// Transition edge between two animation nodes.
#[derive(Clone, Serialize, Deserialize)]
pub struct AnimationTransition {
    /// Stable transition UUID.
    pub id: Uuid,
    /// Display name shown in editor tooling.
    pub name: String,
    /// Whether the transition waits for an exit time on the source state.
    pub has_exit_time: bool,
    /// Normalized exit time on the source state.
    pub exit_time: f32,
    /// Seconds in which the source state's pose goes over into the target state's. The target
    /// state is entered, and plays, from the start of them.
    pub duration: f32,
    /// Where in its motion the target state begins, from 0 to 1.
    #[serde(default)]
    pub offset: f32,
    /// Conditions that must pass for the transition to trigger.
    pub conditions: Vec<AnimationParameterCondition>,
}

/// One parameter comparison used by an animation transition.
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct AnimationParameterCondition {
    /// Parameter UUID to inspect.
    pub parameter: Uuid,
    /// Comparison applied to that parameter.
    pub condition: AnimationCondition,
}

/// Supported transition condition kinds.
#[derive(Default, Clone, Copy, Serialize, Deserialize)]
pub enum AnimationCondition {
    #[default]
    /// No condition.
    None,
    /// Floating-point comparison.
    Float(FloatCondition),
    /// Integer comparison.
    Int(IntCondition),
    /// Boolean comparison.
    Bool(BoolCondition),
    /// Trigger condition.
    Trigger,
}

/// Floating-point comparisons supported by transition conditions.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum FloatCondition {
    /// Passes when the parameter is less than the threshold.
    Less(f32),
    /// Passes when the parameter is greater than the threshold.
    Greater(f32),
}

/// Integer comparisons supported by transition conditions.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum IntCondition {
    /// Passes when the parameter is less than the threshold.
    Less(i32),
    /// Passes when the parameter is greater than the threshold.
    Greater(i32),
    /// Passes when the parameter equals the threshold.
    Equal(i32),
    /// Passes when the parameter does not equal the threshold.
    NotEqual(i32),
}

/// Boolean comparisons supported by transition conditions.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum BoolCondition {
    /// Passes when the parameter is `true`.
    True,
    /// Passes when the parameter is `false`.
    False,
}

/// Named animation parameter definition.
#[derive(Clone, Serialize, Deserialize)]
pub struct AnimationParameter {
    /// Stable parameter UUID.
    pub id: Uuid,
    /// Display name shown in editor tooling.
    pub name: String,
    /// Default runtime value.
    pub value: AnimationParameterValue,
}

impl Default for AnimationParameter {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: String::from("Untitled Parameter"),
            value: AnimationParameterValue::Float(0.0),
        }
    }
}

/// Serializable animation state machine asset.
#[derive(TypeUuid, Default, Clone, Serialize, Deserialize)]
#[uuid = "5796ef05-4a2c-4cbf-b70a-4e6e1f2c418a"]
pub struct AnimationGraph {
    /// Graph of animation states and transitions.
    pub graph: StableGraph<AnimationNode, AnimationTransition>,
    /// Parameter definitions used by conditions and blend trees.
    pub parameters: Vec<AnimationParameter>,
    /// Optional UUID of the start node.
    pub start_node: Option<Uuid>,
}

impl Deref for AnimationGraph {
    type Target = StableGraph<AnimationNode, AnimationTransition>;

    fn deref(&self) -> &Self::Target {
        &self.graph
    }
}

impl DerefMut for AnimationGraph {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.graph
    }
}

impl Asset for AnimationGraph {
    fn asset_name() -> &'static str
    where
        Self: Sized,
    {
        "AnimationGraph"
    }

    fn file_extensions() -> &'static [&'static str]
    where
        Self: Sized,
    {
        &["cxanim"]
    }

    fn from_file(assets: &Registries, path: &Path) -> Result<LoadedAsset<Self>, AssetError>
    where
        Self: Sized,
    {
        LoadedAsset::<Self>::from_json_file(assets, path)
    }

    fn to_file(&self, path: &Path) -> Result<(), Error> {
        AssetRegistry::write_to_file(self, path)
    }
}

#[cfg(test)]
mod tests;
