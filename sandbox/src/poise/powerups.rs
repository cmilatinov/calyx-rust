//! PROTOTYPE (#610): powerups, taken by driving over a [`pickup`](super::pickups).
//! Each lasts a while on the tank that took it. Taking the same one again
//! restarts its time, and a knockout or the reset ends it.

use calyx_engine::component::{component, ComponentEventContext, ComponentUpdate, HookTarget};
use calyx_engine::input::Input;
use calyx_engine::reflect::Reflect;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, Scene};
use calyx_engine::utils::TypeUuid;
use serde::{Deserialize, Serialize};

/// One of the prototype's powerups.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, TypeUuid, Serialize, Deserialize, Reflect)]
#[uuid = "2b7c5e0e-6f0d-4a3e-9c1b-7d54b0a8f316"]
pub enum Powerup {
    /// Drives faster.
    #[default]
    Turbo,
}

/// PROTOTYPE (#610). What powerups do to a tank, and those it has now.
#[component(uuid = "e94d1f6a-3c28-4b75-8a0d-51f2c67be903", hooks(Update))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Tank Powerups (prototype)")]
#[serde(default)]
pub struct ComponentTankPowerups {
    /// How many times its top speed a tank drives at with Turbo.
    #[reflect_attr(min = 1.0, speed = 0.01)]
    pub turbo_speed: f32,
    /// Seconds Turbo lasts.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub turbo_time: f32,

    /// Seconds left of Turbo.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) turbo_left: f32,
}

impl Default for ComponentTankPowerups {
    fn default() -> Self {
        Self {
            // The player's 11 m/s become 15.
            turbo_speed: 15.0 / 11.0,
            turbo_time: 8.0,
            turbo_left: 0.0,
        }
    }
}

impl ComponentTankPowerups {
    /// Starts `powerup`, or its time over again.
    pub(crate) fn grant(&mut self, powerup: Powerup) {
        match powerup {
            Powerup::Turbo => self.turbo_left = self.turbo_time,
        }
    }

    /// Ends every powerup.
    pub(crate) fn reset(&mut self) {
        self.turbo_left = 0.0;
    }

    fn tick(&mut self, dt: f32) {
        self.turbo_left = (self.turbo_left - dt.max(0.0)).max(0.0);
    }

    /// The powerups it has now, each with the share of its time left.
    pub(crate) fn active(&self) -> impl Iterator<Item = (Powerup, f32)> {
        let left = self.turbo_left / self.turbo_time.max(1e-3);
        (self.turbo_left > 0.0)
            .then_some((Powerup::Turbo, left))
            .into_iter()
    }
}

impl ComponentUpdate for ComponentTankPowerups {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext { scene, .. }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let dt = resources.time.delta_time();
        let _ = this.write(scene, |powerups| powerups.tick(dt));
    }
}

/// How many times its own top speed `tank` drives at now.
pub(crate) fn speed_share(scene: &Scene, tank: GameObject) -> f32 {
    scene
        .read_component::<ComponentTankPowerups, _, _>(tank, |powerups| {
            (powerups.turbo_left > 0.0).then_some(powerups.turbo_speed)
        })
        .flatten()
        .unwrap_or(1.0)
}

/// Ends every powerup `tank` has.
pub(crate) fn clear(scene: &mut Scene, tank: GameObject) {
    let _ = scene.write_component::<ComponentTankPowerups, _>(tank, ComponentTankPowerups::reset);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turbo_runs_out_and_starts_over_when_taken_again() {
        let mut powerups = ComponentTankPowerups::default();
        assert_eq!(powerups.active().count(), 0);
        powerups.grant(Powerup::Turbo);
        powerups.tick(6.0);
        assert_eq!(powerups.active().next(), Some((Powerup::Turbo, 0.25)));
        // Its time starts over and does not add up.
        powerups.grant(Powerup::Turbo);
        assert_eq!(powerups.active().next(), Some((Powerup::Turbo, 1.0)));
        powerups.tick(8.0);
        assert_eq!(powerups.active().count(), 0);
    }
}
