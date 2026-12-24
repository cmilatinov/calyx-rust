//! The fog of war effect: its component, the sight it darkens by and how a
//! volume blends it. The [`pass`] draws it.

use super::line_of_sight::{self, GroundRect, SightBorder};
use calyx_engine::component::{component, PostProcessEffect, ReflectPostProcessEffect};
use calyx_engine::math::Color;
use calyx_engine::render::postprocess::{lerp, lerp_color, switch, BlendEffect};
use nalgebra_glm::Vec2;

pub mod pass;

/// Fog of war: darkens every surface a side cannot see, after tone mapping.
///
/// What the side sees is game state, not a setting: game code hands it to
/// the effect in [`Self::sight`] every frame, as the side's viewers and the
/// blockers that cast their shadows. Each pixel is fogged by the ground
/// position, `(x, z)`, of the surface it shows, rebuilt from the scene
/// depth, so a wall a viewer sees is lit up to its top while the ground
/// behind it, wherever it lands on screen, stays dark. While no game code
/// supplies a sight, as in edit mode, the effect draws nothing.
// A disabled effect component switches its pass off.
#[component(uuid = "0592aa8e-ecd0-4aa4-9509-b4c030e7794c", can_disable)]
#[derive(Clone, Debug, PartialEq, PostProcessEffect)]
#[reflect(PostProcessEffect)]
#[reflect_attr(name = "Fog Of War", category = "Post Processing")]
#[serde(default)]
pub struct ComponentFogOfWar {
    /// The colour unseen surfaces are darkened towards, sRGB.
    pub color: Color,
    /// The share of the fog colour a surface nobody sees takes, from 0 (no
    /// fog) to 1. It mixes in sRGB-encoded colour, as a translucent overlay
    /// drawn over the image would.
    #[reflect_attr(min = 0.0, max = 1.0, speed = 0.01)]
    pub opacity: f32,
    /// What the side sees this frame. Game code sets it every frame; while
    /// it is `None` the effect draws nothing. It is runtime state: never
    /// saved, and a profile's copy of the effect has none.
    #[serde(skip)]
    #[reflect_skip]
    pub sight: Option<FogOfWarSight>,
}

impl Default for ComponentFogOfWar {
    fn default() -> Self {
        Self {
            color: Color::BLACK,
            opacity: 0.64,
            sight: None,
        }
    }
}

impl BlendEffect for ComponentFogOfWar {
    fn copy_in_place(&mut self, source: &Self) {
        self.color = source.color;
        self.opacity = source.opacity;
        // Reuses the viewer and blocker storage once warm.
        self.sight.clone_from(&source.sight);
    }

    /// The colour and opacity interpolate. The sight is game state, not a
    /// look, so it switches to the target's at 0.5, and stays where the
    /// target has none.
    fn blend(&self, target: &Self, factor: f32) -> Self {
        let sight = match (&self.sight, &target.sight) {
            (Some(_), None) => self.sight.clone(),
            _ => switch(&self.sight, &target.sight, factor).clone(),
        };
        Self {
            color: lerp_color(self.color, target.color, factor),
            opacity: lerp(self.opacity, target.opacity, factor),
            sight,
        }
    }

    /// No darkening.
    fn neutral(target: &Self) -> Option<Self> {
        Some(Self {
            opacity: 0.0,
            ..target.clone()
        })
    }

    fn reset_neutral_in_place(&mut self) -> bool {
        self.opacity = 0.0;
        true
    }
}

/// Everything a side sees: the union of its viewers' sight over the
/// ground, with the blockers that cast its shadows.
///
/// A viewer sees a ground point when nothing blocks the line from the
/// viewer to it, as much as its distance fade and weight leave. Sight
/// carries on through the run of touching blockers it meets first, so a
/// blocker the side sees is lit, along with the blocks it touches, while
/// the ground behind them is in shadow. Lines of sight are traced per
/// point, so shadow sides are exact lines from the viewer past each
/// blocker's corners, wherever the viewer stands. A [`SightBorder`]
/// bounds what the side can see at all.
#[derive(Debug, Default, PartialEq)]
pub struct FogOfWarSight {
    /// The side's viewers. With none, the side sees nothing.
    pub viewers: Vec<FogOfWarViewer>,
    /// What blocks sight.
    pub blockers: Vec<GroundRect>,
    /// The wall round the playable area, if it has one: nothing past it is
    /// ever seen.
    pub border: SightBorder,
}

impl Clone for FogOfWarSight {
    fn clone(&self) -> Self {
        Self {
            viewers: self.viewers.clone(),
            blockers: self.blockers.clone(),
            border: self.border.clone(),
        }
    }

    /// Reuses the viewer and blocker storage, so a sight game code hands
    /// over every frame does not allocate once warm.
    fn clone_from(&mut self, source: &Self) {
        self.viewers.clone_from(&source.viewers);
        self.blockers.clone_from(&source.blockers);
        self.border.clone_from(&source.border);
    }
}

impl FogOfWarSight {
    /// Where the fog of war pass samples sight inside a pixel, in pixels
    /// from its centre: a rotated grid, so near-horizontal and
    /// near-vertical shadow sides each cross four distinct sample rows.
    pub const PIXEL_SAMPLES: [[f32; 2]; 4] = [
        [0.125, 0.375],
        [0.375, -0.125],
        [-0.125, -0.375],
        [-0.375, 0.125],
    ];

    /// How much of the ground point `point`, `(x, z)`, the side sees, from 0
    /// to 1: the most any viewer sees of it. A viewer outside the border
    /// sees nothing.
    pub fn visibility(&self, point: Vec2) -> f32 {
        let mut seen = 0.0f32;
        for viewer in &self.viewers {
            let sight = viewer.sight((point - viewer.position).norm());
            if sight > seen && self.clear_line(viewer.position, point) {
                seen = sight;
            }
        }
        seen
    }

    /// How much of a pixel the side sees, as the fog of war pass computes
    /// it: the mean [`Self::visibility`] at [`Self::PIXEL_SAMPLES`] around
    /// the ground point `point` the pixel's centre shows, a pixel to the
    /// right on screen lying `dx` further on the ground and a pixel down
    /// `dy`. Averaging at the pixel's own scale antialiases shadow sides
    /// without softening them.
    pub fn pixel_visibility(&self, point: Vec2, dx: Vec2, dy: Vec2) -> f32 {
        Self::PIXEL_SAMPLES
            .iter()
            .map(|&[x, y]| self.visibility(point + dx * x + dy * y))
            .sum::<f32>()
            / Self::PIXEL_SAMPLES.len() as f32
    }

    /// Whether the blockers and the border let sight reach from `from` to
    /// `to`; see [`line_of_sight::clear_line`].
    pub fn clear_line(&self, from: Vec2, to: Vec2) -> bool {
        line_of_sight::clear_line(&self.blockers, &self.border, from, to)
    }
}

/// One viewer's sight over the ground: where it stands, how its sight
/// fades with distance, and how much of its sight it lends the side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogOfWarViewer {
    /// The viewer's ground position, `(x, z)`.
    pub position: Vec2,
    /// Distance from the viewer, in world units, where its sight starts to
    /// fade.
    pub fade_start: f32,
    /// Distance where its sight has faded out. At or below `fade_start`,
    /// sight ends sharply at `fade_start`.
    pub fade_end: f32,
    /// Steepness of the fade: over it, sight is
    /// `1 - (e^(k t) - 1) / (e^k - 1)` at `t` from 0 at `fade_start` to 1 at
    /// `fade_end`, so a positive `k` keeps sight bright for longer and drops
    /// it faster near the end. 0 fades linearly.
    pub fade_curve: f32,
    /// How much of its sight the viewer lends the side, from 0 to 1, so a
    /// viewer joining or leaving the side fades its sight in or out.
    pub weight: f32,
}

impl Default for FogOfWarViewer {
    fn default() -> Self {
        Self {
            position: Vec2::zeros(),
            fade_start: 0.0,
            fade_end: 0.0,
            fade_curve: 0.0,
            weight: 1.0,
        }
    }
}

impl FogOfWarViewer {
    /// How much the viewer sees at `distance` from it, cover aside: 1 up
    /// to `fade_start`, falling along the fade curve to 0 at `fade_end`.
    pub fn range_fade(&self, distance: f32) -> f32 {
        let t = if self.fade_end <= self.fade_start {
            if distance >= self.fade_start {
                1.0
            } else {
                0.0
            }
        } else {
            ((distance - self.fade_start) / (self.fade_end - self.fade_start)).clamp(0.0, 1.0)
        };
        let k = self.fade_curve;
        if k.abs() < 1e-4 {
            return 1.0 - t;
        }
        1.0 - (k * t).exp_m1() / k.exp_m1()
    }

    /// How much the viewer lends the side at `distance` from it, cover
    /// aside: its [`Self::range_fade`] scaled by its weight.
    pub fn sight(&self, distance: f32) -> f32 {
        self.range_fade(distance) * self.weight.clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests;
