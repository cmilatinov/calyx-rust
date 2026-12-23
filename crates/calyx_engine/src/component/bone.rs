use crate as calyx_engine;
use crate::component::component;
use crate::math::Transform;

/// Scene component attached to a skeleton bone node. Each skinned mesh finds its bones by name
/// and keeps their indices and inverse bind matrices itself, since meshes sharing a skeleton can
/// order its bones differently.
#[component(uuid = "4a83ab8d-8a10-462a-90bd-8a0cf7f32b7f")]
#[derive(Default)]
#[reflect_attr(name = "Bone")]
#[serde(default)]
pub struct ComponentBone {
    /// Bone name as authored in the source mesh.
    pub name: String,
    /// Rest-pose local transform, captured before the animator first overwrites it.
    #[reflect_skip]
    pub bind_pose: Option<Transform>,
}
