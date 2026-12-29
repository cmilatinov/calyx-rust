use std::collections::HashMap;
use std::fs::File;
use std::io::Error;
use std::path::Path;

use crate as calyx_engine;
use crate::math::Transform;
use crate::registries::Registries;
use crate::utils::TypeUuid;
use nalgebra::Unit;
use nalgebra_glm::{Quat, Vec3};
use serde::{Deserialize, Serialize};

use super::error::AssetError;
use super::import::ImportedAnimation;
use super::{Asset, LoadedAsset};

/// Position or scale keyframe sampled from an animation channel.
#[derive(Debug)]
pub struct VectorKeyFrame {
    /// Sampled vector value.
    pub value: Vec3,
    /// Keyframe time in animation ticks.
    pub time: f64,
}

/// Rotation keyframe sampled from an animation channel.
#[derive(Debug)]
pub struct QuatKeyFrame {
    /// Sampled quaternion value.
    pub value: Unit<Quat>,
    /// Keyframe time in animation ticks.
    pub time: f64,
}

/// Per-node animation channel data.
#[derive(Debug)]
pub struct AnimationKeyFrames {
    /// Translation keys.
    pub positions: Vec<VectorKeyFrame>,
    /// Rotation keys.
    pub rotations: Vec<QuatKeyFrame>,
    /// Scale keys.
    pub scaling: Vec<VectorKeyFrame>,
}

/// Standalone skeletal animation clip asset.
#[derive(Default, TypeUuid)]
#[uuid = "627dee5d-c2d6-4e3e-9b9e-80e3e601848d"]
pub struct Animation {
    /// Animation channels keyed by node name.
    pub node_keyframes: HashMap<String, AnimationKeyFrames>,
    /// Clip duration in animation ticks.
    pub duration: f64,
    /// Tick frequency used by the source animation.
    pub ticks_per_second: f64,
}

impl Asset for Animation {
    fn asset_name() -> &'static str
    where
        Self: Sized,
    {
        "Animation"
    }

    fn file_extensions() -> &'static [&'static str] {
        &["cxanimclip"]
    }

    fn from_file(assets: &Registries, path: &Path) -> Result<LoadedAsset<Self>, AssetError> {
        let bytes = assets.assets().source().read(path).map_err(|err| {
            AssetError::LoadError
                .with_path(path)
                .with_type(Self::asset_name())
                .with_source(err)
        })?;
        let data: AnimationData = serde_json::from_reader(bytes.as_slice()).map_err(|err| {
            AssetError::LoadError
                .with_path(path)
                .with_type(Self::asset_name())
                .with_source(err)
        })?;
        Ok(LoadedAsset::new(data.into()))
    }

    fn to_file(&self, path: &Path) -> Result<(), Error> {
        let file = File::create(path)?;
        serde_json::to_writer_pretty(file, &AnimationData::from(self)).map_err(Error::from)
    }
}

impl Animation {
    /// How long the clip plays at its own speed.
    pub fn seconds(&self) -> f32 {
        (self.duration / self.ticks_per_second) as f32
    }

    /// How the bone called `name` is held in its parent `seconds` into the clip, and past an end
    /// as at that end. A bone or a channel that it does not animate keeps the `bind_pose`.
    pub fn bone_transform(&self, name: &str, seconds: f32, bind_pose: &Transform) -> Transform {
        self.node_keyframes.get(name).map_or(*bind_pose, |keys| {
            keys.transform(seconds * self.ticks_per_second as f32, bind_pose)
        })
    }

    /// Builds a clip from an imported animation, whose key times are in seconds.
    pub(crate) fn from_imported(animation: ImportedAnimation) -> Self {
        Self {
            node_keyframes: animation.channels,
            duration: animation.duration_seconds,
            ticks_per_second: 1.0,
        }
    }
}

impl AnimationKeyFrames {
    /// The keys around `ticks`: the last key at or before it and the one after. Of keys sharing
    /// a time, the last is taken from that time on, so a pair of keys at one time switches value
    /// there, as an imported step does.
    fn find_keyframes<T, F: FnMut(&T) -> f32>(
        keyframes: &[T],
        ticks: f32,
        mut accessor: F,
    ) -> Option<(&T, &T)> {
        if keyframes.is_empty() {
            return None;
        }
        let index = keyframes.partition_point(|k| accessor(k) <= ticks) as isize;
        let max_index = (keyframes.len() - 1) as isize;
        let prev = (index - 1).clamp(0, max_index) as usize;
        let next = index.clamp(0, max_index) as usize;
        Some((&keyframes[prev], &keyframes[next]))
    }

    fn progression(prev_time: f32, next_time: f32, time: f32) -> f32 {
        let interval = next_time - prev_time;
        if interval.abs() < 0.00001 {
            return 0.0;
        }
        let time = time.clamp(prev_time, next_time);
        (time - prev_time) / interval
    }

    fn interpolate_vector(prev: &VectorKeyFrame, next: &VectorKeyFrame, ticks: f32) -> Vec3 {
        let progression = Self::progression(prev.time as f32, next.time as f32, ticks);
        prev.value.lerp(&next.value, progression)
    }

    fn interpolate_quat(prev: &QuatKeyFrame, next: &QuatKeyFrame, ticks: f32) -> Unit<Quat> {
        let progression = Self::progression(prev.time as f32, next.time as f32, ticks);
        prev.value.slerp(&next.value, progression)
    }

    /// The transform at `ticks`. Channels without keyframes keep the bind pose value.
    pub(crate) fn transform(&self, ticks: f32, bind_pose: &Transform) -> Transform {
        let position = Self::find_keyframes(&self.positions, ticks, |k| k.time as f32)
            .map(|(prev, next)| Self::interpolate_vector(prev, next, ticks))
            .unwrap_or(bind_pose.position);
        let rotation = Self::find_keyframes(&self.rotations, ticks, |k| k.time as f32)
            .map(|(prev, next)| Self::interpolate_quat(prev, next, ticks))
            .unwrap_or(bind_pose.rotation);
        let scale = Self::find_keyframes(&self.scaling, ticks, |k| k.time as f32)
            .map(|(prev, next)| Self::interpolate_vector(prev, next, ticks))
            .unwrap_or(bind_pose.scale);

        Transform {
            position,
            rotation,
            scale,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct AnimationData {
    node_keyframes: HashMap<String, AnimationKeyFramesData>,
    duration: f64,
    ticks_per_second: f64,
}

#[derive(Serialize, Deserialize)]
struct AnimationKeyFramesData {
    positions: Vec<VectorKeyFrameData>,
    rotations: Vec<QuatKeyFrameData>,
    scaling: Vec<VectorKeyFrameData>,
}

#[derive(Serialize, Deserialize)]
struct VectorKeyFrameData {
    value: [f32; 3],
    time: f64,
}

#[derive(Serialize, Deserialize)]
struct QuatKeyFrameData {
    value: [f32; 4],
    time: f64,
}

impl From<AnimationData> for Animation {
    fn from(value: AnimationData) -> Self {
        Self {
            node_keyframes: value
                .node_keyframes
                .into_iter()
                .map(|(node, keyframes)| (node, keyframes.into()))
                .collect(),
            duration: value.duration,
            ticks_per_second: value.ticks_per_second,
        }
    }
}

impl From<AnimationKeyFramesData> for AnimationKeyFrames {
    fn from(value: AnimationKeyFramesData) -> Self {
        Self {
            positions: value.positions.into_iter().map(Into::into).collect(),
            rotations: value.rotations.into_iter().map(Into::into).collect(),
            scaling: value.scaling.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<VectorKeyFrameData> for VectorKeyFrame {
    fn from(value: VectorKeyFrameData) -> Self {
        Self {
            value: Vec3::new(value.value[0], value.value[1], value.value[2]),
            time: value.time,
        }
    }
}

impl From<QuatKeyFrameData> for QuatKeyFrame {
    fn from(value: QuatKeyFrameData) -> Self {
        Self {
            value: Unit::<Quat>::from_quaternion(Quat::new(
                value.value[0],
                value.value[1],
                value.value[2],
                value.value[3],
            )),
            time: value.time,
        }
    }
}

impl From<&Animation> for AnimationData {
    fn from(value: &Animation) -> Self {
        Self {
            node_keyframes: value
                .node_keyframes
                .iter()
                .map(|(node, keyframes)| (node.clone(), keyframes.into()))
                .collect(),
            duration: value.duration,
            ticks_per_second: value.ticks_per_second,
        }
    }
}

impl From<&AnimationKeyFrames> for AnimationKeyFramesData {
    fn from(value: &AnimationKeyFrames) -> Self {
        Self {
            positions: value.positions.iter().map(Into::into).collect(),
            rotations: value.rotations.iter().map(Into::into).collect(),
            scaling: value.scaling.iter().map(Into::into).collect(),
        }
    }
}

impl From<&VectorKeyFrame> for VectorKeyFrameData {
    fn from(value: &VectorKeyFrame) -> Self {
        Self {
            value: value.value.into(),
            time: value.time,
        }
    }
}

impl From<&QuatKeyFrame> for QuatKeyFrameData {
    fn from(value: &QuatKeyFrame) -> Self {
        let quat = value.value.quaternion();
        Self {
            value: [quat.w, quat.i, quat.j, quat.k],
            time: value.time,
        }
    }
}

#[cfg(test)]
mod tests;
