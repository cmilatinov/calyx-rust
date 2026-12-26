//! PROTOTYPE (#610): the rail gun and the rocket launcher lying mid-map. A
//! tank takes one by driving over it, and another appears a while later.

use super::guns::{ComponentTankGuns, Gun};
use super::ComponentKnockout;
use calyx_engine::component::{
    component, ComponentEventContext, ComponentID, ComponentUpdate, HookTarget,
};
use calyx_engine::input::Input;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, Scene};

/// PROTOTYPE (#610). Gives a gun to the tank that drives over it.
#[component(uuid = "a41f7a3a-0a0a-4d61-9b0c-6b3f0d2c7e55", hooks(Update))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Gun Pickup (prototype)")]
#[serde(default)]
pub struct ComponentGunPickup {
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
}

impl Default for ComponentGunPickup {
    fn default() -> Self {
        Self {
            gun: Gun::RailGun,
            shots: 4,
            respawn_time: 14.0,
            radius: 1.9,
            wait: 0.0,
        }
    }
}

impl ComponentGunPickup {
    /// Counts the wait down by `dt`, and says whether the gun is there.
    pub(crate) fn tick(&mut self, dt: f32) -> bool {
        self.wait = (self.wait - dt.max(0.0)).max(0.0);
        self.wait <= 0.0
    }
}

/// Shows or hides everything under `pickup`.
fn show(scene: &mut Scene, pickup: GameObject, visible: bool) {
    let children: Vec<_> = scene.children(pickup).collect();
    for child in children {
        if scene.is_visible(child) != visible {
            let _ = scene.write_component::<ComponentID, _>(child, |id| id.visible = visible);
        }
    }
}

/// Puts every pickup back.
pub(crate) fn reset(scene: &mut Scene) {
    let pickups: Vec<_> = scene.objects_with::<ComponentGunPickup>().collect();
    for pickup in pickups {
        let _ = scene.write_component::<ComponentGunPickup, _>(pickup, |pickup| pickup.wait = 0.0);
        show(scene, pickup, true);
    }
}

impl ComponentUpdate for ComponentGunPickup {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let dt = resources.time.delta_time();
        let Some((ready, pickup)) = this.write(scene, |pickup| (pickup.tick(dt), *pickup)) else {
            return;
        };
        show(scene, game_object, ready);
        if !ready {
            return;
        }
        let position = scene.world_transform(game_object).position;
        let taker = scene.objects_with::<ComponentTankGuns>().find(|&tank| {
            let offset = scene.world_transform(tank).position - position;
            offset.xz().magnitude() <= pickup.radius
                && scene
                    .read_component::<ComponentKnockout, _, _>(tank, |knockout| {
                        knockout.state().is_upright()
                    })
                    .unwrap_or(false)
                && scene
                    .read_component::<ComponentTankGuns, _, _>(tank, |guns| {
                        guns.load(pickup.gun).total.unwrap_or(0) < pickup.shots
                    })
                    .unwrap_or(false)
        });
        let Some(taker) = taker else {
            return;
        };
        let _ = scene.write_component::<ComponentTankGuns, _>(taker, |guns| {
            guns.grant(pickup.gun, pickup.shots);
        });
        let _ = this.write(scene, |pickup| pickup.wait = pickup.respawn_time);
        show(scene, game_object, false);
        crate::combat_vfx::spawn_impact(scene, position + nalgebra_glm::Vec3::y(), true);
    }
}

#[cfg(test)]
mod tests {
    use super::ComponentGunPickup;

    #[test]
    fn a_taken_pickup_comes_back_after_its_time() {
        let mut pickup = ComponentGunPickup::default();
        assert!(pickup.tick(0.1), "there from the start");
        pickup.wait = pickup.respawn_time;
        assert!(!pickup.tick(pickup.respawn_time - 1.0));
        assert_eq!(pickup.wait, 1.0);
        assert!(pickup.tick(1.0));
    }
}
