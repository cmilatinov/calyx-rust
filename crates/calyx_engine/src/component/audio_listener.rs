use crate as calyx_engine;
use crate::component::component;

/// The scene is heard from this object, with left and right taken from the
/// active camera. Without one, the active camera listens. When the object is
/// deleted, or the component is removed or disabled, its last position listens
/// until the scene has another. Of several, the first enabled one listens.
#[component(uuid = "b1e0f8c4-6c7f-4d5b-9a61-0f6f3b9f2c17", can_disable)]
#[reflect_attr(name = "Audio Listener")]
#[serde(default)]
#[derive(Default)]
pub struct ComponentAudioListener {}
