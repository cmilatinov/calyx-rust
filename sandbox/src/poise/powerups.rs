//! PROTOTYPE (#610): powerups, taken by driving over a [`pickup`](super::pickups).
//! Repair works at once. The others last a while on the tank that took them,
//! side by side. Taking the same one again restarts its time, and a knockout
//! or the reset ends them all.

use super::ComponentKnockout;
use crate::combat_vfx;
use calyx_engine::component::{
    component, ComponentEventContext, ComponentID, ComponentUpdate, HookTarget,
};
use calyx_engine::input::Input;
use calyx_engine::math::{Color, Transform};
use calyx_engine::reflect::Reflect;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, GameObjectRef, Scene};
use calyx_engine::utils::TypeUuid;
use serde::{Deserialize, Serialize};

/// One of the prototype's powerups.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, TypeUuid, Serialize, Deserialize, Reflect)]
#[uuid = "2b7c5e0e-6f0d-4a3e-9c1b-7d54b0a8f316"]
pub enum Powerup {
    /// Drives faster.
    #[default]
    Turbo,
    /// Knocks enemies back harder.
    HeavyHits,
    /// Shoots and reloads faster.
    RapidFire,
    /// Lowers the meter, at once.
    Repair,
}

impl Powerup {
    pub const ALL: [Self; 4] = [Self::Turbo, Self::HeavyHits, Self::RapidFire, Self::Repair];

    /// The colour it glows in, its model's own. None is like a team's.
    pub(crate) fn glow(self) -> Color {
        match self {
            Self::Turbo => Color::from_rgb(53, 208, 122),
            Self::HeavyHits => Color::from_rgb(240, 71, 159),
            Self::RapidFire => Color::from_rgb(255, 194, 31),
            Self::Repair => Color::from_rgb(47, 201, 214),
        }
    }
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
    /// How many times as hard a tank with Heavy hits knocks enemies back.
    #[reflect_attr(min = 1.0, speed = 0.01)]
    pub heavy_knockback: f32,
    /// Seconds Heavy hits lasts.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub heavy_time: f32,
    /// How many times as fast a tank with Rapid fire reloads and is ready for
    /// its next shot.
    #[reflect_attr(min = 1.0, speed = 0.01)]
    pub rapid_rate: f32,
    /// Seconds Rapid fire lasts.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub rapid_time: f32,
    /// Percent Repair takes off the meter.
    #[reflect_attr(min = 0.0, speed = 0.5)]
    pub repair: f32,

    /// Seconds left of each powerup, in [`Powerup::ALL`]'s order.
    #[serde(skip)]
    #[reflect_skip]
    left: [f32; Powerup::ALL.len()],
    /// What glows on the tank for each, in the same order.
    #[serde(skip)]
    #[reflect_skip]
    auras: [Option<GameObjectRef>; Powerup::ALL.len()],
}

impl Default for ComponentTankPowerups {
    fn default() -> Self {
        Self {
            // The player's 11 m/s become 15.
            turbo_speed: 15.0 / 11.0,
            turbo_time: 8.0,
            heavy_knockback: 1.5,
            heavy_time: 8.0,
            rapid_rate: 2.0,
            rapid_time: 6.0,
            repair: 50.0,
            left: Default::default(),
            auras: Default::default(),
        }
    }
}

impl ComponentTankPowerups {
    /// Seconds `powerup` lasts; none for one that works at once.
    fn time(&self, powerup: Powerup) -> f32 {
        match powerup {
            Powerup::Turbo => self.turbo_time,
            Powerup::HeavyHits => self.heavy_time,
            Powerup::RapidFire => self.rapid_time,
            Powerup::Repair => 0.0,
        }
    }

    /// Seconds left of `powerup`.
    pub(crate) fn left(&self, powerup: Powerup) -> f32 {
        self.left[powerup as usize]
    }

    /// Starts `powerup`, or its time over again.
    fn start(&mut self, powerup: Powerup) {
        self.left[powerup as usize] = self.time(powerup);
    }

    fn tick(&mut self, dt: f32) {
        for left in &mut self.left {
            *left = (*left - dt.max(0.0)).max(0.0);
        }
    }

    /// The powerups it has now, each with the share of its time left.
    pub(crate) fn active(&self) -> impl Iterator<Item = (Powerup, f32)> + '_ {
        Powerup::ALL
            .into_iter()
            .filter(|&powerup| self.left(powerup) > 0.0)
            .map(|powerup| (powerup, self.left(powerup) / self.time(powerup).max(1e-3)))
    }
}

impl ComponentUpdate for ComponentTankPowerups {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let dt = resources.time.delta_time();
        let _ = this.write(scene, |powerups| powerups.tick(dt));
        show_auras(scene, game_object);
    }
}

/// Gives `tank` the glow of each powerup it has, and takes away the others'.
/// They are children of the tank, so what hides the tank hides them.
fn show_auras(scene: &mut Scene, tank: GameObject) {
    for powerup in Powerup::ALL {
        let Some((on, aura)) =
            scene.read_component::<ComponentTankPowerups, _, _>(tank, |powerups| {
                (
                    powerups.left(powerup) > 0.0,
                    powerups.auras[powerup as usize],
                )
            })
        else {
            return;
        };
        if on == aura.is_some() {
            continue;
        }
        if let Some(aura) = aura.and_then(|aura| aura.game_object(scene)) {
            scene.delete(aura);
        }
        let aura = on.then(|| {
            let aura = scene.create(
                Some(ComponentID {
                    name: format!("{powerup:?} Aura"),
                    ..Default::default()
                }),
                Some(tank),
            );
            scene.set_transform(aura, &Transform::from_xyz(0.0, 1.2, 0.0).matrix());
            let (glow, light) = combat_vfx::aura(powerup.glow());
            scene.add_component(aura, glow);
            scene.add_component(aura, light);
            crate::vision::refresh(scene, &[tank]);
            GameObjectRef::new(scene.uuid(aura))
        });
        let _ = scene.write_component::<ComponentTankPowerups, _>(tank, |powerups| {
            powerups.auras[powerup as usize] = aura;
        });
    }
}

/// What `value` is for `tank` while it has `powerup`, and 1 without it.
fn boost(
    scene: &Scene,
    tank: GameObject,
    powerup: Powerup,
    value: impl Fn(&ComponentTankPowerups) -> f32,
) -> f32 {
    scene
        .read_component::<ComponentTankPowerups, _, _>(tank, |powerups| {
            (powerups.left(powerup) > 0.0).then(|| value(powerups))
        })
        .flatten()
        .unwrap_or(1.0)
}

/// How many times its own top speed `tank` drives at now.
pub(crate) fn speed_share(scene: &Scene, tank: GameObject) -> f32 {
    boost(scene, tank, Powerup::Turbo, |p| p.turbo_speed)
}

/// How many times as hard `tank` knocks its enemies back now.
pub(crate) fn knockback_share(scene: &Scene, tank: GameObject) -> f32 {
    boost(scene, tank, Powerup::HeavyHits, |p| p.heavy_knockback)
}

/// How many times as fast `tank`'s guns reload and get ready now.
pub(crate) fn fire_rate(scene: &Scene, tank: GameObject) -> f32 {
    boost(scene, tank, Powerup::RapidFire, |p| p.rapid_rate)
}

/// Whether `tank` has a use for `powerup`: always, but for Repair with its
/// meter at 0%.
pub(crate) fn suits(scene: &Scene, tank: GameObject, powerup: Powerup) -> bool {
    scene.has::<ComponentTankPowerups>(tank)
        && (powerup != Powerup::Repair
            || scene
                .read_component::<ComponentKnockout, _, _>(tank, |knockout| {
                    knockout.state().percent > 0.0
                })
                .unwrap_or(false))
}

/// Gives `powerup` to `tank`.
pub(crate) fn grant(scene: &mut Scene, tank: GameObject, powerup: Powerup) {
    let Some(repair) = scene.write_component::<ComponentTankPowerups, _>(tank, |powerups| {
        powerups.start(powerup);
        powerups.repair
    }) else {
        return;
    };
    if powerup == Powerup::Repair {
        let _ = scene.write_component::<ComponentKnockout, _>(tank, |knockout| {
            knockout.state.percent = (knockout.state.percent - repair.max(0.0)).max(0.0);
        });
    }
}

/// Ends every powerup `tank` has.
pub(crate) fn clear(scene: &mut Scene, tank: GameObject) {
    let _ = scene.write_component::<ComponentTankPowerups, _>(tank, |powerups| {
        powerups.left = Default::default();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powerups_run_side_by_side_and_start_over_when_taken_again() {
        let mut powerups = ComponentTankPowerups::default();
        let active = |powerups: &ComponentTankPowerups| powerups.active().collect::<Vec<_>>();
        assert_eq!(active(&powerups), []);
        powerups.start(Powerup::Turbo);
        powerups.tick(2.0);
        powerups.start(Powerup::RapidFire);
        powerups.tick(3.0);
        assert_eq!(
            active(&powerups),
            [(Powerup::Turbo, 0.375), (Powerup::RapidFire, 0.5)]
        );
        // Its time starts over and does not add up, and the other's goes on.
        powerups.start(Powerup::Turbo);
        assert_eq!(
            active(&powerups),
            [(Powerup::Turbo, 1.0), (Powerup::RapidFire, 0.5)]
        );
        powerups.tick(3.0);
        assert_eq!(active(&powerups), [(Powerup::Turbo, 0.625)]);
        // Repair is over as soon as it is taken.
        powerups.start(Powerup::Repair);
        assert_eq!(active(&powerups), [(Powerup::Turbo, 0.625)]);
    }
}
