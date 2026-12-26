//! Which level of detail a view draws an object with, from its size in that view.

use nalgebra_glm::{Mat4, Vec3};

use crate::math::Transform;
use crate::render::Camera;

/// The share of the view's height below which an object leaves its most detailed level. Each
/// further level starts at half the share of the one before it.
const FIRST_LEVEL_HEIGHT: f32 = 0.25;

/// Measures how large objects look in one view.
pub(crate) struct LodView {
    position: Vec3,
    /// How far a unit reaches up the view, in half heights, at distance one or, under an
    /// orthographic projection, at any distance.
    height_scale: f32,
    orthographic: bool,
}

impl LodView {
    pub fn new(camera: &Camera, camera_transform: &Transform) -> Self {
        Self {
            position: camera_transform.position,
            height_scale: camera.projection[(1, 1)].abs(),
            orthographic: camera.projection[(3, 2)] == 0.0,
        }
    }

    /// The level, at most `last_level`, of an object at `transform` whose sphere is at `center`
    /// with `radius` in its own space. The size does not depend on where the camera looks, so an
    /// object keeps its level, and its shadow, as the camera turns.
    pub fn level(
        &self,
        transform: &[[f32; 4]; 4],
        (center, radius): (Vec3, f32),
        last_level: usize,
    ) -> usize {
        let transform = Mat4::from(*transform);
        let center = transform.transform_point(&center.into()).coords;
        let scale = (0..3)
            .map(|axis| transform.fixed_view::<3, 1>(0, axis).norm())
            .fold(0.0, f32::max);
        let distance = if self.orthographic {
            1.0
        } else {
            (center - self.position).norm()
        };
        // Compared as products, so an object at the camera divides by no distance.
        let height = radius * scale * self.height_scale;
        let mut least = FIRST_LEVEL_HEIGHT * distance;
        let mut level = 0;
        while level < last_level && height < least {
            level += 1;
            least /= 2.0;
        }
        level
    }
}

#[cfg(test)]
mod tests;
