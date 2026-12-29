//! Brings the images of a prop or a texture toward the vibe: its palette, its
//! roughness and how worn things are.
//!
//! Every step is partial and keeps the order of what it changes, so that
//! materials which differ still differ afterwards.

use image::{Rgb, RgbImage};
use serde::Serialize;

use crate::oklab::{self, Lab};
use crate::plane::Plane;
use crate::vibe::Vibe;

/// How far each color moves to the palette: its hue and strength, and its
/// lightness, which tells materials apart as much as the hue does. Two colors
/// that move to one palette color keep the rest of their distance.
const PALETTE_PULL: [f32; 3] = [0.2, 0.5, 0.5];

/// Palette colors that are about as near as the nearest one share the pull, so
/// that a gradient between them stays a gradient. A distance in OKLab.
const PALETTE_SOFTNESS: f32 = 0.03;

/// How much of what lies outside the roughness range stays outside.
const ROUGHNESS_REST: f32 = 0.3;

/// The contrast of fine stains, scratches and grain, as the standard deviation
/// of the lightness, of surfaces with `wear` 0 and 1. Props that were generated
/// as "worn", which is 0.5, had 0.08 to 0.09.
const CONTRAST: [f32; 2] = [0.02, 0.14];

/// The most that contrast changes, up or down.
const CONTRAST_CHANGE: f32 = 1.3;

/// What counts as fine: changes over less than this share of the width.
const FINE: f32 = 0.02;

/// What the corrections changed, for the record.
#[derive(Clone, Debug, Serialize)]
pub struct Correction {
    /// How far the colors moved on average, in OKLab, where black and white
    /// are 1 apart.
    pub color_moved: f32,
    /// The contrast of fine detail, before and after.
    pub contrast: [f32; 2],
    /// The mean roughness, before and after.
    pub roughness: [f32; 2],
}

/// Corrects `color` and the roughness in the green channel of `orm`. Only the
/// pixels that `shown` accepts are part of the surface and count for averages. With
/// `keep_colors` only the roughness changes.
pub fn correct(
    vibe: &Vibe,
    color: &mut RgbImage,
    orm: &mut RgbImage,
    keep_colors: bool,
    shown: impl Fn(u32, u32) -> bool,
) -> Correction {
    let mask = Plane::from_fn(color.width(), color.height(), |x, y| {
        f32::from(u8::from(shown(x, y)))
    });
    let share = mask.mean().max(1e-6);
    let mean = |plane: &Plane| plane.zip(&mask, |value, mask| value * mask).mean() / share;

    // The colors around each pixel on the same surface, whose lightness decides
    // how much lighter it gets. So the light and dark parts of a grain keep their
    // difference.
    let lab =
        [0, 1, 2].map(|axis| Plane::from_image(color, |pixel| oklab::from_rgb(pixel.0)[axis]));
    let reach = (color.width() as f32 * FINE).max(1.0);
    let near = mask.blur(reach);
    let around = lab.each_ref().map(|plane| {
        plane
            .zip(&mask, |value, mask| value * mask)
            .blur(reach)
            .zip(&near, |sum, share| sum / share.max(1e-3))
    });
    let detail = lab[0].zip(&around[0], |value, around| value - around);
    let contrast = mean(&detail.map(|value| value * value)).sqrt();
    let wanted = CONTRAST[0] + (CONTRAST[1] - CONTRAST[0]) * vibe.wear;
    // Half of the way, as a ratio.
    let change = (wanted / contrast.max(1e-3))
        .sqrt()
        .clamp(1.0 / CONTRAST_CHANGE, CONTRAST_CHANGE);
    let change = if keep_colors { 1.0 } else { change };

    let palette: Vec<Lab> = vibe
        .palette
        .iter()
        .map(|color| oklab::from_rgb(color.0))
        .collect();
    let mut moved = 0.0;
    for (x, y, pixel) in color.enumerate_pixels_mut() {
        if keep_colors {
            break;
        }
        // The pixels just outside a part show at its edges when it is filtered.
        if near.at(x.into(), y.into()) < 1e-3 {
            continue;
        }
        let at = |planes: &[Plane; 3]| planes.each_ref().map(|plane| plane.at(x.into(), y.into()));
        let (before, around) = (at(&lab), at(&around));
        // The hue follows the pixel, so that rust on paint goes to another
        // palette color than the paint. The lightness follows what is around it.
        let mut after = before;
        let target = near_in(&palette, before);
        for axis in 1..3 {
            after[axis] += PALETTE_PULL[axis] * (target[axis] - before[axis]);
        }
        after[0] += PALETTE_PULL[0] * (near_in(&palette, around)[0] - around[0]);
        after[0] += (change - 1.0) * detail.at(x.into(), y.into());
        if shown(x, y) {
            moved += oklab::distance(before, after);
        }
        *pixel = Rgb(oklab::to_rgb(after));
    }

    let [low, high] = vibe.roughness.map(|value| value * 255.0);
    let roughness = |orm: &RgbImage| mean(&Plane::from_image(orm, |p| f32::from(p[1]) / 255.0));
    let rough_before = roughness(orm);
    for pixel in orm.pixels_mut() {
        let value = f32::from(pixel[1]);
        let inside = value.clamp(low, high);
        pixel[1] = (inside + (value - inside) * ROUGHNESS_REST).round() as u8;
    }
    Correction {
        color_moved: moved / (share * (color.width() * color.height()) as f32),
        contrast: [contrast, contrast * change],
        roughness: [rough_before, roughness(orm)],
    }
}

/// The palette color nearest to `color`, blended with those about as near. The
/// lightness counts half, or a dark grey would become rust in a palette whose
/// only grey is light.
fn near_in(palette: &[Lab], color: Lab) -> Lab {
    let flat = |[lightness, a, b]: Lab| [lightness / 2.0, a, b];
    let distances = palette
        .iter()
        .map(|other| oklab::distance(flat(color), flat(*other)));
    let nearest = distances.clone().fold(f32::INFINITY, f32::min);
    let mut blend = [0.0; 3];
    let mut total = 0.0;
    for (other, distance) in palette.iter().zip(distances) {
        let weight = ((nearest - distance) / PALETTE_SOFTNESS).exp();
        total += weight;
        for axis in 0..3 {
            blend[axis] += weight * other[axis];
        }
    }
    blend.map(|sum| sum / total)
}
