//! What a player asks of their tank over a span of time. The hull, turret
//! and gun act on this value alone, so a tank can be simulated without its
//! player's keyboard, mouse or camera.

use calyx_engine::input::Input;
use calyx_engine::net::{NetMessage, Relay};
use calyx_engine::utils::TypeUuid;
use nalgebra_glm::Vec3;
use serde::{Deserialize, Serialize};

/// One step of a tank's input.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TypeUuid)]
#[uuid = "c5f0a2f6-6b1f-4b0a-8b57-0f6f6d8b3e19"]
pub struct TankInput {
    /// Counts the inputs a player sent, so that the host can tell which of
    /// them its state includes.
    pub number: u32,
    /// How long the step lasts, in seconds.
    pub duration: f32,
    /// Forward drive, from -1 (full reverse) to 1.
    pub throttle: f32,
    /// Hull turn, from -1 (left) to 1 (right).
    pub steer: f32,
    /// The world point the turret turns towards and the gun fires at. The
    /// turret holds still without one.
    pub aim_point: Option<Vec3>,
    /// Whether the trigger is held.
    pub fire: bool,
}

impl TankInput {
    /// The local player's controls over the next `duration` seconds. The aim
    /// point is left out: the camera follows the hull before the cursor aims
    /// through it, so it is only known once the hull has moved.
    pub(crate) fn from_controls(input: &Input, duration: f32) -> Self {
        Self {
            number: 0,
            duration,
            throttle: input.axis("move_forward"),
            steer: input.axis("move_right"),
            aim_point: None,
            fire: input.action("shoot").pressed(),
        }
    }

    /// This input as the host may simulate it, with the throttle and the
    /// steering in range. `None` when a value is not finite.
    pub(crate) fn checked(mut self) -> Option<Self> {
        let aim = self.aim_point.unwrap_or_default();
        let values = [
            self.duration,
            self.throttle,
            self.steer,
            aim.x,
            aim.y,
            aim.z,
        ];
        if !values.into_iter().all(f32::is_finite) {
            return None;
        }
        self.duration = self.duration.max(0.0);
        self.throttle = self.throttle.clamp(-1.0, 1.0);
        self.steer = self.steer.clamp(-1.0, 1.0);
        Some(self)
    }
}

impl NetMessage for TankInput {
    fn relay(&self) -> Relay {
        Relay::ToHost
    }
}

#[cfg(test)]
mod tests;
