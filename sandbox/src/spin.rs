//! Things that turn on their own, such as a windmill's sails.

use calyx_engine::component::{component, ComponentEventContext, ComponentUpdate, HookTarget};
use calyx_engine::input::Input;
use calyx_engine::resource::Resources;
use nalgebra::UnitQuaternion;

/// Turns its object round the object's own Z axis at a steady speed.
#[component(
    uuid = "7d1c52a6-48be-4f0e-9b37-c5e0a2f8d614",
    hooks(Update),
    can_disable
)]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Spin")]
#[serde(default)]
pub struct ComponentSpin {
    /// Degrees a second.
    #[reflect_attr(speed = 1.0)]
    pub speed: f32,
}

impl Default for ComponentSpin {
    fn default() -> Self {
        Self { speed: 20.0 }
    }
}

impl ComponentUpdate for ComponentSpin {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let Some(speed) = this.read(scene, |spin| spin.speed) else {
            return;
        };
        let turn = (speed * resources.time.delta_time()).to_radians();
        let mut transform = scene.transform(game_object);
        transform.rotation *= UnitQuaternion::from_euler_angles(0.0, 0.0, turn);
        scene.set_transform(game_object, &transform.matrix());
    }
}

#[cfg(test)]
mod tests;
