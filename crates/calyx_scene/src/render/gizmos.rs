use crate::assets::mesh::Mesh;
use crate::math::{self, compose_transform, Transform};
use crate::render::Camera;
use nalgebra::UnitQuaternion;
use nalgebra_glm as glm;
use nalgebra_glm::{vec2, vec3, vec4, Mat4, Vec3, Vec4};
use uuid::Uuid;

const MIN_ICON_SIZE_PIXELS: f32 = 24.0;
const MAX_ICON_SIZE_PIXELS: f32 = 48.0;

/// The aspect a camera's frustum gizmo takes when the view has no game view
/// aspect, such as before the editor's Game tab is first shown.
pub const FALLBACK_GAME_VIEW_ASPECT: f32 = 16.0 / 9.0;

/// Built-in camera-facing editor icon shapes.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GizmoIcon {
    /// Camera object icon.
    Camera,
    /// Light object icon.
    Light,
}

/// What gizmos are about. The scene view shows and hides each category on its own.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GizmoCategory {
    /// The physics' colliders, joints and contacts.
    Colliders,
    /// Lights and how far they reach.
    Lights,
    /// Cameras and the paths they fly.
    Cameras,
    /// Navigation surfaces, and where agents are going.
    Navigation,
    /// Skeletons, and the targets and contacts that correct their poses.
    Animation,
    /// Everything else, such as sounds, particles, volumes and a game's own gizmos.
    Informational,
}

impl GizmoCategory {
    pub const ALL: [Self; 6] = [
        Self::Colliders,
        Self::Lights,
        Self::Cameras,
        Self::Navigation,
        Self::Animation,
        Self::Informational,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Colliders => "Colliders",
            Self::Lights => "Lights",
            Self::Cameras => "Cameras",
            Self::Navigation => "Navigation",
            Self::Animation => "Animation",
            Self::Informational => "Informational",
        }
    }
}

/// The gizmo categories a view shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GizmoCategories([bool; GizmoCategory::ALL.len()]);

impl GizmoCategories {
    pub const ALL: Self = Self([true; GizmoCategory::ALL.len()]);
    pub const NONE: Self = Self([false; GizmoCategory::ALL.len()]);

    pub fn contains(self, category: GizmoCategory) -> bool {
        self.0[category as usize]
    }

    /// Shows `category` when it is hidden, and hides it otherwise.
    pub fn toggle(&mut self, category: GizmoCategory) {
        self.0[category as usize] ^= true;
    }
}

impl Default for GizmoCategories {
    fn default() -> Self {
        Self::ALL
    }
}

/// What the view tells component gizmos about the editor around it, read
/// through [`Gizmos`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GizmoOptions {
    /// The game view's aspect, which a camera's frustum gizmo takes; 16:9 when `None`.
    pub game_view_aspect: Option<f32>,
    /// The game object selected in the editor, for gizmos that only draw while
    /// their object, or one related to it, is selected (a camera path's).
    pub selected: Option<Uuid>,
    /// The categories that draw.
    pub categories: GizmoCategories,
}

/// Per-instance draw data for gizmo rendering.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GizmoInstance {
    /// Instance transform.
    pub transform: [[f32; 4]; 4],
    /// Instance color.
    pub color: [f32; 4],
    /// Whether circle gizmos should face the camera.
    pub enable_normals: i32,
    /// Whether vertex UVs should be interpreted as colors.
    pub use_uv_colors: i32,
    /// Whether it shows through everything in front of it.
    pub on_top: i32,
    /// Padding for alignment.
    pub _padding: u32,
}

/// Immediate-mode helper used by components to emit debug gizmo geometry.
pub struct Gizmos<'a> {
    #[doc(hidden)]
    pub camera: &'a Camera,
    #[doc(hidden)]
    pub camera_transform: &'a Transform,
    #[doc(hidden)]
    pub viewport_size: [f32; 2],
    /// The game view's aspect and the editor's selection.
    #[doc(hidden)]
    pub options: GizmoOptions,
    #[doc(hidden)]
    pub object_id: u32,
    #[doc(hidden)]
    pub color: Vec4,
    #[doc(hidden)]
    pub opacity: f32,
    #[doc(hidden)]
    pub depth_test_enabled: bool,
    #[doc(hidden)]
    pub circle_list: &'a mut Vec<GizmoInstance>,
    #[doc(hidden)]
    pub cube_list: &'a mut Vec<GizmoInstance>,
    #[doc(hidden)]
    pub lines_mesh: &'a mut Mesh,
    #[doc(hidden)]
    pub points_mesh: &'a mut Mesh,
    #[doc(hidden)]
    pub icons_mesh: &'a mut Mesh,
}

impl Gizmos<'_> {
    /// The game view's aspect (width over height), which a camera's frustum
    /// gizmo takes, else [`FALLBACK_GAME_VIEW_ASPECT`].
    pub fn game_view_aspect(&self) -> f32 {
        self.options
            .game_view_aspect
            .unwrap_or(FALLBACK_GAME_VIEW_ASPECT)
    }

    /// The id of the game object selected in the editor, if any, for gizmos
    /// that only draw while their object, or one related to it, is selected.
    pub fn selected_object(&self) -> Option<Uuid> {
        self.options.selected
    }

    /// Emits a wireframe sphere centered at `center`.
    pub fn wire_sphere(&mut self, center: &Vec3, radius: f32) {
        let translation = glm::translate(&Mat4::identity(), center);
        let scale = vec3(radius, radius, radius);
        self.circle_list
            .push(self.gizmo_instance(glm::scale(&translation, &scale), true));
        self.circle_list.push(self.gizmo_instance(
            glm::scale(&glm::rotate_x(&translation, 90.0f32.to_radians()), &scale),
            true,
        ));
        self.circle_list.push(self.gizmo_instance(
            glm::scale(&glm::rotate_y(&translation, 90.0f32.to_radians()), &scale),
            true,
        ));

        let to_camera = self.camera_transform.position - center;
        let to_camera_normal = glm::normalize(&to_camera);
        let distance = to_camera.magnitude();
        let alpha = std::f32::consts::FRAC_PI_2 - (radius / distance).asin();
        let r = radius * alpha.sin();
        let l = radius * alpha.cos();
        let t = glm::scale(
            &glm::inverse(&glm::look_at(
                &(center + l * to_camera_normal),
                &self.camera_transform.position,
                &vec3(0.0, 1.0, 0.0),
            )),
            &vec3(r, r, r),
        );
        self.circle_list.push(self.gizmo_instance(t, false));
    }

    /// Emits a wireframe cone with its apex at `apex`, opening along
    /// `direction` with the half-angle `angle` in radians. Its slant edges
    /// are `length` long, so the base circle sits where a sphere of radius
    /// `length` around the apex cuts the cone; four edges join the apex to
    /// the base circle.
    pub fn wire_cone(&mut self, apex: &Vec3, direction: &Vec3, angle: f32, length: f32) {
        if !length.is_finite() || length <= 0.0 || !angle.is_finite() {
            return;
        }
        let axis = safe_normalize(*direction, vec3(0.0, 0.0, 1.0));
        let (right, up) = orthonormal_basis(&axis);
        let angle = angle.clamp(0.0, std::f32::consts::FRAC_PI_2);
        let center = apex + axis * (length * angle.cos());
        let radius = length * angle.sin();
        if radius > f32::EPSILON {
            let basis = Mat4::new(
                right.x * radius,
                up.x * radius,
                axis.x * radius,
                center.x,
                right.y * radius,
                up.y * radius,
                axis.y * radius,
                center.y,
                right.z * radius,
                up.z * radius,
                axis.z * radius,
                center.z,
                0.0,
                0.0,
                0.0,
                1.0,
            );
            self.circle_list.push(self.gizmo_instance(basis, false));
        }
        for edge in [right, up, -right, -up] {
            self.line(apex, &(center + edge * radius));
        }
    }

    /// Emits a wireframe cube centered at `position`.
    pub fn wire_cube(&mut self, position: &Vec3, size: &Vec3) {
        self.wire_cube_transform(compose_transform(
            position,
            &UnitQuaternion::identity(),
            size,
        ));
    }

    /// Emits a wireframe cube with an explicit transform.
    pub fn wire_cube_transform(&mut self, transform: Mat4) {
        self.cube_list.push(self.gizmo_instance(transform, false));
    }

    /// Emits the wireframe frustum `camera` sees from `transform`.
    pub fn wire_frustum(&mut self, transform: &Transform, camera: &Camera) {
        let matrix = (camera.projection * transform.inverse_matrix())
            .try_inverse()
            .unwrap_or_else(Mat4::identity);
        let _n1 = matrix * Vec4::new(-1.0, -1.0, -1.0, 1.0);
        let n1 = (_n1 / _n1.w).xyz();
        let _n2 = matrix * Vec4::new(-1.0, 1.0, -1.0, 1.0);
        let n2 = (_n2 / _n2.w).xyz();
        let _n3 = matrix * Vec4::new(1.0, 1.0, -1.0, 1.0);
        let n3 = (_n3 / _n3.w).xyz();
        let _n4 = matrix * Vec4::new(1.0, -1.0, -1.0, 1.0);
        let n4 = (_n4 / _n4.w).xyz();
        let _f1 = matrix * Vec4::new(-1.0, -1.0, 1.0, 1.0);
        let f1 = (_f1 / _f1.w).xyz();
        let _f2 = matrix * Vec4::new(-1.0, 1.0, 1.0, 1.0);
        let f2 = (_f2 / _f2.w).xyz();
        let _f3 = matrix * Vec4::new(1.0, 1.0, 1.0, 1.0);
        let f3 = (_f3 / _f3.w).xyz();
        let _f4 = matrix * Vec4::new(1.0, -1.0, 1.0, 1.0);
        let f4 = (_f4 / _f4.w).xyz();
        self.line(&n1, &n2);
        self.line(&n2, &n3);
        self.line(&n3, &n4);
        self.line(&n4, &n1);
        self.line(&f1, &f2);
        self.line(&f2, &f3);
        self.line(&f3, &f4);
        self.line(&f4, &f1);
        self.line(&f1, &n1);
        self.line(&f2, &n2);
        self.line(&f3, &n3);
        self.line(&f4, &n4);
    }

    /// Emits a colored line segment.
    pub fn line(&mut self, start: &Vec3, end: &Vec3) {
        self.lines_mesh.vertices.push(*start);
        self.lines_mesh.vertices.push(*end);
        // A line needs no normal, so that says whether it shows through everything.
        let on_top = !self.depth_test_enabled as i32 as f32;
        let normals = std::iter::repeat_n(vec3(on_top, 0.0, 0.0), 2);
        self.lines_mesh.normals.extend(normals);
        self.lines_mesh.uvs[0].extend(std::iter::repeat_n(self.color.xy(), 2));
        self.lines_mesh.uvs[1].extend(std::iter::repeat_n(vec2(self.color.z, self.alpha()), 2));
    }

    /// Emits the cubic Bezier curve from `start` to `end` with control points
    /// `c1` and `c2` as `segments` line pieces in the current color.
    pub fn cubic_bezier(
        &mut self,
        start: &Vec3,
        c1: &Vec3,
        c2: &Vec3,
        end: &Vec3,
        segments: usize,
    ) {
        let segments = segments.max(1);
        let mut previous = *start;
        for k in 1..=segments {
            let t = k as f32 / segments as f32;
            let next = math::cubic_bezier(*start, *c1, *c2, *end, t);
            self.line(&previous, &next);
            previous = next;
        }
    }

    /// Emits the uniform Catmull-Rom segment from `p1` to `p2`, whose
    /// neighbours are `p0` and `p3`, as `segments` line pieces in the current
    /// color.
    pub fn catmull_rom(&mut self, p0: &Vec3, p1: &Vec3, p2: &Vec3, p3: &Vec3, segments: usize) {
        let [start, c1, c2, end] = math::catmull_rom_to_bezier(*p0, *p1, *p2, *p3);
        self.cubic_bezier(&start, &c1, &c2, &end, segments);
    }

    /// Emits a colored point.
    pub fn point(&mut self, point: &Vec3) {
        self.points_mesh.vertices.push(*point);
        self.points_mesh.uvs[0].push(self.color.xy());
        self.points_mesh.uvs[1].push(vec2(self.color.z, self.alpha()));
    }

    /// Emits a camera-facing editor icon centered at `position`.
    pub fn icon(&mut self, icon: GizmoIcon, position: &Vec3, size: f32) {
        let size = self.clamped_icon_world_size(position, size.max(0.0));
        let half = size * 0.5;
        if half <= 0.0 {
            return;
        }

        let right = safe_normalize(self.camera_transform.right(), vec3(1.0, 0.0, 0.0));
        let up = safe_normalize(self.camera_transform.up(), vec3(0.0, 1.0, 0.0));
        let min = *position - right * half - up * half;
        let max_x = *position + right * half - up * half;
        let max = *position + right * half + up * half;
        let min_x = *position - right * half + up * half;
        let [uv_min, uv_max] = icon_uv_rect(icon);
        let color = self.gizmo_color();
        let base = self.icons_mesh.vertices.len() as u32;

        self.icons_mesh.vertices.extend([min, max_x, max, min_x]);
        self.icons_mesh.uvs[0].extend([
            vec2(uv_min.x, uv_max.y),
            uv_max,
            vec2(uv_max.x, uv_min.y),
            uv_min,
        ]);
        self.icons_mesh.uvs[1].extend(std::iter::repeat_n(color.xy(), 4));
        self.icons_mesh.uvs[2].extend(std::iter::repeat_n(vec2(color.z, color.w), 4));
        self.icons_mesh.uvs[3].extend(std::iter::repeat_n(vec2(self.object_id as f32, 0.0), 4));
        self.icons_mesh
            .indices
            .extend([base, base + 1, base + 2, base + 2, base + 3, base]);
    }

    /// Sets the active gizmo color.
    pub fn set_color(&mut self, color: &Vec4) {
        self.color = *color;
    }

    /// Sets the alpha multiplier applied to subsequently emitted gizmos.
    pub fn set_opacity(&mut self, opacity: f32) {
        self.opacity = opacity.clamp(0.0, 1.0);
    }

    /// Enables or disables depth testing for subsequently emitted gizmos. Without it they show
    /// through what is in front of them. Icons and points are always tested.
    pub fn set_depth_test_enabled(&mut self, enabled: bool) {
        self.depth_test_enabled = enabled;
    }

    #[doc(hidden)]
    pub fn set_object_id(&mut self, object_id: u32) {
        self.object_id = object_id;
    }

    fn gizmo_instance(&self, transform: Mat4, enable_normals: bool) -> GizmoInstance {
        GizmoInstance {
            transform: transform.into(),
            color: *self.gizmo_color().as_ref(),
            enable_normals: enable_normals as i32,
            use_uv_colors: 0,
            on_top: !self.depth_test_enabled as i32,
            _padding: Default::default(),
        }
    }

    fn gizmo_color(&self) -> Vec4 {
        vec4(self.color.x, self.color.y, self.color.z, self.alpha())
    }

    fn alpha(&self) -> f32 {
        self.color.w * self.opacity
    }

    fn clamped_icon_world_size(&self, position: &Vec3, size: f32) -> f32 {
        let depth = glm::dot(
            &(*position - self.camera_transform.position),
            &safe_normalize(self.camera_transform.forward(), vec3(0.0, 0.0, 1.0)),
        );
        let viewport_height = self.viewport_size[1].max(1.0);
        let projection_y = self.camera.projection[(1, 1)].abs();
        if depth <= self.camera.near_plane || projection_y <= f32::EPSILON {
            return size;
        }

        let projected_pixels = size * projection_y * viewport_height / (2.0 * depth);
        if projected_pixels <= f32::EPSILON {
            return size;
        }

        size * projected_pixels.clamp(MIN_ICON_SIZE_PIXELS, MAX_ICON_SIZE_PIXELS) / projected_pixels
    }
}

fn safe_normalize(value: Vec3, fallback: Vec3) -> Vec3 {
    if value.norm_squared() <= f32::EPSILON {
        fallback
    } else {
        glm::normalize(&value)
    }
}

/// Two unit vectors that, with `axis`, form a right-handed orthonormal basis
/// `(right, up, axis)`.
fn orthonormal_basis(axis: &Vec3) -> (Vec3, Vec3) {
    let reference = if axis.y.abs() < 0.99 {
        vec3(0.0, 1.0, 0.0)
    } else {
        vec3(1.0, 0.0, 0.0)
    };
    let right = glm::normalize(&glm::cross(&reference, axis));
    let up = glm::cross(axis, &right);
    (right, up)
}

fn icon_uv_rect(icon: GizmoIcon) -> [glm::Vec2; 2] {
    match icon {
        GizmoIcon::Camera => [vec2(0.0, 0.0), vec2(0.5, 1.0)],
        GizmoIcon::Light => [vec2(0.5, 0.0), vec2(1.0, 1.0)],
    }
}

#[cfg(test)]
mod tests;
