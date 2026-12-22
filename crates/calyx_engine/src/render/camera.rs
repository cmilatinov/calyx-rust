use crate::math::{self, Transform};
use egui::Color32;
use nalgebra_glm::{Mat4, Vec2, Vec3, Vec4};

/// World-space ray produced by unprojecting a screen position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ray {
    /// Camera position the ray starts from.
    pub origin: Vec3,
    /// Normalized direction the ray travels in.
    pub direction: Vec3,
}

/// What a view is rendered through: its projection and the color behind the
/// scene, derived from scene camera components.
#[derive(Clone)]
pub struct Camera {
    /// Projection matrix.
    pub projection: Mat4,
    /// Aspect ratio used to build the projection.
    pub aspect: f32,
    /// Horizontal field of view in radians.
    pub fov_x: f32,
    /// Near clipping plane distance.
    pub near_plane: f32,
    /// Far clipping plane distance.
    pub far_plane: f32,
    /// Color the view clears to, seen wherever the scene draws nothing.
    pub clear_color: Color32,
}

impl Default for Camera {
    fn default() -> Self {
        Camera::new(16.0 / 9.0, 70f32.to_radians(), 0.1, 1000.0)
    }
}

impl Camera {
    /// Creates a camera projection with the supplied parameters, clearing to
    /// transparent black.
    pub fn new(aspect: f32, fov_x: f32, near_plane: f32, far_plane: f32) -> Self {
        let mut camera = Self {
            projection: Mat4::identity(),
            aspect,
            fov_x,
            near_plane,
            far_plane,
            clear_color: Color32::TRANSPARENT,
        };
        camera.update_projection();
        camera
    }

    /// The same camera clearing to `clear_color`.
    pub fn with_clear_color(mut self, clear_color: Color32) -> Self {
        self.clear_color = clear_color;
        self
    }

    /// Rebuilds the projection matrix from the current camera parameters.
    pub fn update_projection(&mut self) {
        self.projection = nalgebra_glm::perspective_lh::<f32>(
            self.aspect,
            math::to_fov_y(self.aspect, self.fov_x),
            self.near_plane,
            self.far_plane,
        );
    }

    /// Unprojects a pixel position into a world-space ray.
    ///
    /// `screen_position` is measured in pixels from the top-left corner of a viewport of
    /// `viewport_size`. Returns `None` for an empty viewport or a degenerate view.
    pub fn screen_ray(
        &self,
        camera_transform: &Transform,
        screen_position: Vec2,
        viewport_size: Vec2,
    ) -> Option<Ray> {
        if viewport_size.x <= 0.0 || viewport_size.y <= 0.0 {
            return None;
        }

        let ndc_x = (screen_position.x / viewport_size.x) * 2.0 - 1.0;
        let ndc_y = 1.0 - (screen_position.y / viewport_size.y) * 2.0;
        let view_projection = self.projection * camera_transform.inverse_matrix();
        let inverse_view_projection = view_projection.try_inverse()?;

        let near = unproject(&inverse_view_projection, Vec4::new(ndc_x, ndc_y, 0.0, 1.0))?;
        let far = unproject(&inverse_view_projection, Vec4::new(ndc_x, ndc_y, 1.0, 1.0))?;
        let direction = (far - near).try_normalize(f32::EPSILON)?;
        Some(Ray {
            origin: camera_transform.position,
            direction,
        })
    }
}

/// Maps a clip-space point back to world space by perspective division.
fn unproject(inverse_view_projection: &Mat4, clip: Vec4) -> Option<Vec3> {
    let world = inverse_view_projection * clip;
    (world.w.abs() > f32::EPSILON).then(|| world.xyz() / world.w)
}
#[cfg(test)]
mod tests;
