//! PROTOTYPE (#610): the rail gun, the rocket launcher and the powerups lying
//! mid-map. A tank takes one by driving over it, and another appears a while
//! later.

use super::guns::{scatter, ComponentTankGuns, Gun};
use super::powerups::{self, Powerup};
use super::ComponentKnockout;
use crate::combat_sounds::{self, CombatSound};
use calyx_engine::component::{
    component, ComponentEventContext, ComponentID, ComponentUpdate, HookTarget,
};
use calyx_engine::input::Input;
use calyx_engine::reflect::Reflect;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, Scene};
use calyx_engine::utils::TypeUuid;
use serde::{Deserialize, Serialize};

/// What a pickup gives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, TypeUuid, Serialize, Deserialize, Reflect)]
#[uuid = "7a0e3c52-9d4b-4f18-b6a7-c15e80d2f94b"]
pub enum Gives {
    /// Its `gun`, with its `shots`.
    #[default]
    Gun,
    /// Its `powerup`.
    Powerup,
}

/// PROTOTYPE (#610). Gives a gun or a powerup to the tank that drives over it.
#[component(uuid = "a41f7a3a-0a0a-4d61-9b0c-6b3f0d2c7e55", hooks(Update))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Pickup (prototype)")]
#[serde(default)]
pub struct ComponentPickup {
    pub gives: Gives,
    pub powerup: Powerup,
    /// Whether the powerup is another one at random when the match starts or
    /// resets, and each time it is taken.
    pub random_powerup: bool,
    pub gun: Gun,
    /// Shots the gun comes with.
    pub shots: u32,
    /// Seconds from being taken until the next one appears.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub respawn_time: f32,
    /// How close a tank must come to take it, in metres.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub radius: f32,
    /// Seconds until it is there again.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) wait: f32,
    /// Whether the match's first random powerup is drawn.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) drawn: bool,
}

/// PROTOTYPE (#610). Goes under a pickup, which shows it only for its
/// powerup.
#[component(uuid = "0c9d8b52-4f0e-4f6b-a7d3-62be1f5a9e07")]
#[derive(Clone, Copy, Default)]
#[reflect_attr(name = "Powerup Model (prototype)")]
#[serde(default)]
pub struct ComponentPowerupModel {
    pub powerup: Powerup,
}

impl Default for ComponentPickup {
    fn default() -> Self {
        Self {
            gives: Gives::Gun,
            powerup: Powerup::Turbo,
            random_powerup: false,
            gun: Gun::RailGun,
            shots: 4,
            respawn_time: 14.0,
            radius: 1.9,
            wait: 0.0,
            drawn: false,
        }
    }
}

impl ComponentPickup {
    /// Counts the wait down by `dt`, and says whether it is there.
    pub(crate) fn tick(&mut self, dt: f32) -> bool {
        self.wait = (self.wait - dt.max(0.0)).max(0.0);
        self.wait <= 0.0
    }

    /// Whether `tank` has a use for it: a gun unless it has all of its shots,
    /// Repair unless its meter is at 0%, and any other powerup always.
    fn suits(&self, scene: &Scene, tank: GameObject) -> bool {
        match self.gives {
            Gives::Gun => scene
                .read_component::<ComponentTankGuns, _, _>(tank, |guns| {
                    guns.load(self.gun).total.unwrap_or(0) < self.shots
                })
                .unwrap_or(false),
            Gives::Powerup => powerups::suits(scene, tank, self.powerup),
        }
    }

    /// Gives it to `tank`.
    fn give(&self, scene: &mut Scene, tank: GameObject) {
        match self.gives {
            Gives::Gun => {
                let _ = scene.write_component::<ComponentTankGuns, _>(tank, |guns| {
                    guns.grant(self.gun, self.shots);
                });
            }
            Gives::Powerup => powerups::grant(scene, tank, self.powerup),
        }
    }
}

/// One of the powerups, by chance. The time at which a match gets to it
/// differs from one to the next, in a game that runs in real time.
fn random_powerup(scene: &Scene, pickup: GameObject, time: f64) -> Powerup {
    let time = time.to_bits();
    let (_, place) = scene.uuid(pickup).as_u64_pair();
    let seed = (time ^ place) ^ ((time ^ place) >> 32);
    let chance = (scatter(seed as u32) + 1.0) * 0.5;
    let count = Powerup::ALL.len();
    Powerup::ALL[((chance * count as f32) as usize).min(count - 1)]
}

/// Shows everything under `pickup`, but of the powerups' models only its own,
/// or hides it all.
fn show(scene: &mut Scene, pickup: GameObject, there: bool) {
    let powerup = scene.read_component::<ComponentPickup, _, _>(pickup, |pickup| pickup.powerup);
    let children: Vec<_> = scene.children(pickup).collect();
    for child in children {
        let model =
            scene.read_component::<ComponentPowerupModel, _, _>(child, |model| model.powerup);
        let visible = there && (model.is_none() || model == powerup);
        if scene.is_visible(child) != visible {
            let _ = scene.write_component::<ComponentID, _>(child, |id| id.visible = visible);
        }
    }
}

/// Puts every pickup back.
pub(crate) fn reset(scene: &mut Scene) {
    let pickups: Vec<_> = scene.objects_with::<ComponentPickup>().collect();
    for pickup in pickups {
        let _ = scene.write_component::<ComponentPickup, _>(pickup, |pickup| {
            pickup.wait = 0.0;
            pickup.drawn = false;
        });
        show(scene, pickup, true);
    }
}

impl ComponentUpdate for ComponentPickup {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let dt = resources.time.delta_time();
        let next = random_powerup(scene, game_object, resources.time.time());
        let Some((ready, pickup)) = this.write(scene, |pickup| {
            if pickup.random_powerup && !pickup.drawn {
                pickup.powerup = next;
                pickup.drawn = true;
            }
            (pickup.tick(dt), *pickup)
        }) else {
            return;
        };
        show(scene, game_object, ready);
        if !ready {
            return;
        }
        let position = scene.world_transform(game_object).position;
        let taker = scene.objects_with::<ComponentKnockout>().find(|&tank| {
            let offset = scene.world_transform(tank).position - position;
            offset.xz().magnitude() <= pickup.radius
                && scene
                    .read_component::<ComponentKnockout, _, _>(tank, |knockout| {
                        knockout.state().is_upright()
                    })
                    .unwrap_or(false)
                && pickup.suits(scene, tank)
        });
        let Some(taker) = taker else {
            return;
        };
        pickup.give(scene, taker);
        let _ = this.write(scene, |pickup| {
            pickup.wait = pickup.respawn_time;
            if pickup.random_powerup {
                pickup.powerup = next;
            }
        });
        show(scene, game_object, false);
        let above = position + nalgebra_glm::Vec3::y();
        match pickup.gives {
            Gives::Gun => {
                crate::combat_vfx::spawn_impact(scene, above, true);
            }
            Gives::Powerup => combat_sounds::note(scene, CombatSound::PowerupTaken, above),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ComponentPickup;

    #[test]
    fn a_taken_pickup_comes_back_after_its_time() {
        let mut pickup = ComponentPickup::default();
        assert!(pickup.tick(0.1), "there from the start");
        pickup.wait = pickup.respawn_time;
        assert!(!pickup.tick(pickup.respawn_time - 1.0));
        assert_eq!(pickup.wait, 1.0);
        assert!(pickup.tick(1.0));
    }
}
