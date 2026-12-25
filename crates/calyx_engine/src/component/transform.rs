use crate as calyx_engine;
use crate::component::component;
use crate::math::Transform;

/// Scene component that stores a local-space [`Transform`].
#[component(uuid = "c5b3b71f-1f14-4b5b-9881-436118684d29")]
#[derive(Default, Clone)]
#[reflect_attr(name = "Transform")]
#[serde(default)]
pub struct ComponentTransform {
    /// Local transform relative to the parent game object.
    pub transform: Transform,
}
