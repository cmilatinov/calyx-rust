use super::Curve;
use crate as calyx_engine;
use crate::reflect::Reflect;
use crate::utils::TypeUuid;
use serde::{Deserialize, Serialize};

/// An authored number that is fixed, random or follows a curve. The system
/// that owns the setting documents when it draws the random value and what
/// time it samples the curve at.
///
/// It serializes as its bare content: a number, a `min` and `max`, or a
/// curve's `keys`. A setting that was an `f32`, a range or a [`Curve`] can
/// become a `ScalarValue` and still load its saved data, and saves equal
/// values as equal JSON, which prefab links hash to find overrides. Reading
/// it back needs a self-describing format such as JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "45f1c1f7-d9e7-466d-b301-e709b3419d2c"]
#[serde(untagged, from = "ScalarValueData")]
pub enum ScalarValue {
    /// The same value every time.
    Constant(f32),
    /// A uniform random value between two constants.
    RandomBetween {
        /// Smallest value drawn.
        min: f32,
        /// Largest value drawn.
        max: f32,
    },
    /// The curve's value at the sampled time.
    Curve(Curve),
}

/// A [`ScalarValue`] as it is read. The range rejects unknown fields, so a
/// curve's `keys` fall through to the curve.
#[derive(Deserialize)]
#[serde(untagged)]
enum ScalarValueData {
    Constant(f32),
    RandomBetween(RangeData),
    Curve(Curve),
}

/// A range as it is read. A missing bound is `1.0`.
#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RangeData {
    min: f32,
    max: f32,
}

impl Default for RangeData {
    fn default() -> Self {
        Self { min: 1.0, max: 1.0 }
    }
}

impl From<ScalarValueData> for ScalarValue {
    fn from(data: ScalarValueData) -> Self {
        match data {
            ScalarValueData::Constant(value) => Self::Constant(value),
            ScalarValueData::RandomBetween(RangeData { min, max }) => {
                Self::RandomBetween { min, max }
            }
            ScalarValueData::Curve(curve) => Self::Curve(curve),
        }
    }
}

impl ScalarValue {
    /// The value at `time`. `random` gives a uniform number in `0..=1` and is
    /// called only for a range whose bounds differ.
    pub fn sample(&self, time: f32, random: impl FnOnce() -> f32) -> f32 {
        match self {
            Self::Constant(value) => *value,
            Self::RandomBetween { min, max } if (max - min).abs() <= f32::EPSILON => *min,
            Self::RandomBetween { min, max } => min + random() * (max - min),
            Self::Curve(curve) => curve.evaluate(time),
        }
    }
}

#[cfg(test)]
mod tests;
