//! The tone-mapping effect component, read by the tone-map pass.

use super::{PostProcessEffect, ReflectPostProcessEffect};
use crate as calyx_engine;
use crate::component::component;
use crate::reflect::Reflect;
use crate::utils::TypeUuid;
use serde::{Deserialize, Serialize};

/// Tone-mapping curve and exposure, as an effect component on a
/// post-process volume's game object.
// A disabled tone-mapping component leaves the defaults in effect.
#[component(uuid = "68ac12ac-fc9a-489e-b305-363eaf593966", can_disable)]
#[derive(Clone, Copy, Debug, PartialEq, PostProcessEffect)]
#[reflect(PostProcessEffect)]
#[reflect_attr(name = "Tone Mapping", category = "Post Processing")]
#[serde(default)]
pub struct ComponentTonemap {
    /// Curve that maps linear HDR color to the display range.
    pub preset: TonemappingPreset,
    /// Exposure in stops: the scene is scaled by `2^exposure_ev` before the
    /// curve.
    #[reflect_attr(speed = 0.05)]
    pub exposure_ev: f32,
}

impl Default for ComponentTonemap {
    fn default() -> Self {
        Self {
            preset: TonemappingPreset::Aces,
            exposure_ev: 0.0,
        }
    }
}

impl ComponentTonemap {
    /// The linear factor the scene is scaled by before the curve.
    pub fn exposure_scale(&self) -> f32 {
        self.exposure_ev.exp2()
    }
}

/// Tone-mapping curves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "a4d6b439-bdc2-4aeb-aaf7-1f14f147255b"]
pub enum TonemappingPreset {
    /// Stephen Hill's fit of the ACES reference rendering and output
    /// transforms.
    #[default]
    #[reflect_attr(name = "ACES")]
    Aces,
    /// Display-range color unchanged: every color whose channels are all in
    /// `[0, 1]` reaches the display as it is. A brighter color is scaled
    /// down by its largest channel, keeping its hue, and moved toward white
    /// the further it was over 1, as the highlights of Khronos PBR Neutral
    /// are.
    Neutral,
}

impl TonemappingPreset {
    /// The value the tone-map shader switches on.
    #[doc(hidden)]
    pub fn shader_index(self) -> u32 {
        match self {
            Self::Aces => 0,
            Self::Neutral => 1,
        }
    }
}
