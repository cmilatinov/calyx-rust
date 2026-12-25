use crate as calyx_engine;
use crate::math::Color;

use crate::component::component;

/// Directionless ambient light contribution.
///
/// The scene's enabled state switches it on and off; see
/// [`Scene::set_component_enabled`](crate::scene::Scene::set_component_enabled).
// Light gathering skips a disabled ambient light.
#[component(uuid = "545b3d95-8bad-4dbb-b1da-c649709f6235", can_disable)]
#[reflect_attr(name = "Ambient Light")]
#[serde(default)]
pub struct ComponentAmbientLight {
    /// Ambient light color.
    pub color: Color,
    /// Scalar intensity multiplier.
    #[reflect_attr(min = 0.0, max = 1.0, speed = 0.01)]
    pub intensity: f32,
}

impl Default for ComponentAmbientLight {
    fn default() -> Self {
        Self {
            color: Color::WHITE,
            intensity: 0.15,
        }
    }
}
