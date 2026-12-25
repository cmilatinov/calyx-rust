//! The anti-aliasing effect component, read by the FXAA and TAA passes.

use super::{PostProcessEffect, ReflectPostProcessEffect};
use crate as calyx_engine;
use crate::component::component;
use crate::reflect::Reflect;
use crate::utils::TypeUuid;
use serde::{Deserialize, Serialize};

/// Screen-space anti-aliasing.
// A disabled effect component switches its pass off.
#[component(uuid = "c19ff2b7-c3ed-4f04-9dfa-e026efdedf82", can_disable)]
#[derive(Clone, Copy, Debug, PartialEq, PostProcessEffect)]
#[reflect(PostProcessEffect)]
#[reflect_attr(name = "Anti-Aliasing", category = "Post Processing")]
#[serde(default)]
pub struct ComponentAntiAliasing {
    /// How edges are smoothed. The fields after it belong to one method each.
    pub method: AntiAliasingMethod,
    /// Minimum local contrast, relative to the brightest neighbour, that FXAA
    /// treats as an edge. Lower smooths more edges and costs more.
    #[reflect_attr(min = 0.063, max = 0.333, speed = 0.001)]
    pub edge_threshold: f32,
    /// How much sub-pixel aliasing FXAA removes, from 0 (none) to 1
    /// (softest).
    #[reflect_attr(min = 0.0, max = 1.0, speed = 0.01)]
    pub subpixel: f32,
    /// How far FXAA searches along an edge, and how faint an edge it treats.
    pub quality: FxaaQuality,
    /// How much of each frame's TAA image comes from the frames before it.
    /// Higher is steadier and smoother, but follows changes in lighting more
    /// slowly and blurs more in motion.
    #[reflect_attr(min = 0.0, max = 0.98, speed = 0.01)]
    pub feedback: f32,
    /// How much TAA sharpens the image it shows, from 0 (not at all) to 1,
    /// to make up for the blur of blending frames.
    #[reflect_attr(min = 0.0, max = 1.0, speed = 0.01)]
    pub sharpness: f32,
}

impl Default for ComponentAntiAliasing {
    fn default() -> Self {
        Self {
            method: AntiAliasingMethod::Fxaa,
            // FXAA 3.11's default quality settings.
            edge_threshold: 0.166,
            subpixel: 0.75,
            quality: FxaaQuality::Low,
            feedback: 0.95,
            sharpness: 0.25,
        }
    }
}

/// How [`ComponentAntiAliasing`] smooths edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "f37578ea-e2c7-4b1d-868c-126d398f52b6"]
pub enum AntiAliasingMethod {
    /// Finds edges in each frame's image and smooths them. Works in every
    /// view and costs little, but thin geometry still crawls as the camera
    /// moves.
    #[default]
    Fxaa,
    /// Temporal anti-aliasing: shifts the camera by less than a pixel each
    /// frame and blends the frames together, which keeps thin geometry
    /// steady in motion. Only the game's own view blends frames; the editor's
    /// Scene view, thumbnails and single captures use FXAA instead, with the
    /// settings here.
    Taa,
}

/// FXAA 3.11 Quality presets: how far the search along an edge reaches, in
/// how fine steps, and the contrast below which nothing is an edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "c3746dce-29bb-435b-b2f5-e862a487fa71"]
pub enum FxaaQuality {
    /// Preset 12, the reference's default: 5 search steps reaching 20.5
    /// pixels each way, sampled up to 8.5, and no edge below a contrast of
    /// 0.0833.
    #[default]
    Low,
    /// Preset 39, the reference's highest: 12 search steps reaching 26.5
    /// pixels each way, sampled one pixel at a time for the first 5 and up
    /// to 18.5, and edges down to a contrast of 0.0312. Smooths long, thin
    /// and dark edges that `Low` leaves aliased, at a higher cost.
    High,
}

impl FxaaQuality {
    /// The longest search a preset takes, in steps.
    pub const MAX_SEARCH_STEPS: usize = 12;

    /// The preset's search step sizes along the edge, in pixels.
    pub fn search_step_sizes(self) -> &'static [f32] {
        match self {
            Self::Low => &[1.0, 1.5, 2.0, 4.0, 12.0],
            Self::High => &[1.0, 1.0, 1.0, 1.0, 1.0, 1.5, 2.0, 2.0, 2.0, 2.0, 4.0, 8.0],
        }
    }

    /// Local contrast below which nothing is an edge, whatever the edge
    /// threshold, so dark noise is left alone.
    pub fn edge_threshold_min(self) -> f32 {
        match self {
            Self::Low => 0.0833,
            Self::High => 0.0312,
        }
    }
}
