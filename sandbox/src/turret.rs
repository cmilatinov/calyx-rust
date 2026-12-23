//! The tank's turret: it turns towards the aim point at a fixed rate.

use crate::hull::{level_rotation, rotation_yaw};
use crate::tank::ComponentTankController;
use crate::vision::flatten_xz;
use calyx_engine::component::ComponentTransform;
use calyx_engine::core::TimeType;
use calyx_engine::math::Transform;
use nalgebra::UnitQuaternion;
use nalgebra_glm::Vec3;

pub(crate) fn update_turret(
    scene: &mut calyx_engine::scene::Scene,
    dt: TimeType,
    controller: &ComponentTankController,
    previous_tank_transform: &Transform,
    tank_transform: &Transform,
    aim_point: Option<Vec3>,
) {
    let Some(turret_object) = controller.turret.game_object(scene) else {
        return;
    };

    let Some(aim_point) = aim_point else {
        return;
    };

    let aim_direction = flatten_xz(aim_point - tank_transform.position);
    if aim_direction.magnitude_squared() <= f32::EPSILON {
        return;
    }

    let max_turn = controller.turret_turn_speed.max(0.0) * dt.max(0.0);
    let _ = scene.write_component::<ComponentTransform, _>(turret_object, |transform| {
        // Turn in world space, at a fixed rate, from where the turret pointed
        // before this frame's hull turn, so its aim depends only on elapsed
        // time and not on the frame rate.
        let current_yaw =
            rotation_yaw(&(previous_tank_transform.rotation * transform.transform.rotation));
        let desired_yaw = aim_direction.x.atan2(aim_direction.z);
        let yaw = turn_towards(current_yaw, desired_yaw, max_turn);
        // Relative to the level hull, so the turret tilts with it on a slope.
        transform.transform.rotation = level_rotation(&tank_transform.rotation).inverse()
            * UnitQuaternion::from_euler_angles(0.0, yaw, 0.0);
    });
}

/// Turns the angle `current` towards `target` the short way round, by at
/// most `max_step` radians.
fn turn_towards(current: f32, target: f32, max_step: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let difference = (target - current + PI).rem_euclid(TAU) - PI;
    current + difference.clamp(-max_step, max_step)
}

#[cfg(test)]
mod tests;
