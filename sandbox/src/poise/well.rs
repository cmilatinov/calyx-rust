//! PROTOTYPE (#610): the gravity well, thrown at the cursor. It pulls enemy
//! tanks and rounds in for a moment, then bursts outward.

use super::loadout::Ability;
use super::tally::{Attack, Cause};
use super::{are_enemies, enemies_of, flash, push_body, strike, ComponentKnockout, FlashKind, Hit};
use crate::vision::flatten_xz;
use calyx_engine::component::{component, ComponentEventContext, ComponentUpdate, HookTarget};
use calyx_engine::input::Input;
use calyx_engine::math::Transform;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, GameObjectRef, Scene};
use nalgebra_glm::{vec3, Vec3};

/// The fastest a well drags a tank, in metres per second: faster than it
/// drives.
const MOST_PULL: f32 = 18.0;

/// PROTOTYPE (#610). A gravity well, in the air or open.
#[component(uuid = "3b0f0f42-9f0c-4b7c-9f0e-0f1d5a7f2c18", hooks(Update))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Gravity Well (prototype)")]
#[serde(default)]
pub struct ComponentGravityWell {
    pub owner: GameObjectRef,
    pub from: Vec3,
    pub to: Vec3,
    /// Seconds it flies before it opens.
    pub flight: f32,
    /// Seconds it pulls for.
    pub pull_time: f32,
    /// How far it reaches, in metres.
    pub radius: f32,
    /// How hard it pulls, in metres per second squared.
    pub pull: f32,
    /// Percent its burst adds to the meter.
    pub damage: f32,
    /// Its burst's knockback at 0%, in metres per second.
    pub knockback: f32,
    /// Seconds since it was thrown.
    pub age: f32,
}

impl Default for ComponentGravityWell {
    fn default() -> Self {
        Self {
            owner: Default::default(),
            from: Vec3::zeros(),
            to: Vec3::zeros(),
            flight: 0.35,
            pull_time: 1.5,
            radius: 7.0,
            pull: 80.0,
            damage: 14.0,
            knockback: 7.0,
            age: 0.0,
        }
    }
}

impl ComponentGravityWell {
    pub(crate) fn is_open(&self) -> bool {
        self.age >= self.flight
    }

    /// How far through its pull it is, 0 to 1.
    pub(crate) fn progress(&self) -> f32 {
        ((self.age - self.flight) / self.pull_time.max(1e-3)).clamp(0.0, 1.0)
    }
}

impl ComponentUpdate for ComponentGravityWell {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let dt = resources.time.delta_time().max(0.0);
        let Some(well) = this.write(scene, |well| {
            well.age += dt;
            *well
        }) else {
            return;
        };
        let Some(owner) = well.owner.game_object(scene) else {
            scene.delete(game_object);
            return;
        };
        if !well.is_open() {
            let t = (well.age / well.flight.max(1e-3)).clamp(0.0, 1.0);
            let mut position = well.from.lerp(&well.to, t);
            position.y += (t * std::f32::consts::PI).sin() * 3.0;
            scene.set_world_transform(
                game_object,
                Transform::from_xyz(position.x, position.y, position.z).matrix(),
            );
            return;
        }
        let burst = well.age >= well.flight + well.pull_time;
        let attack = Attack::new(scene, owner, Cause::Ability(Ability::Well));
        for tank in enemies_of(scene, owner) {
            let offset = scene.world_transform(tank).position - well.to;
            let distance = offset.xz().magnitude();
            if distance > well.radius || offset.y.abs() > well.radius {
                continue;
            }
            let out = flatten_xz(offset);
            if burst {
                strike(
                    scene,
                    tank,
                    Hit {
                        damage: well.damage,
                        knockback: well.knockback,
                        direction: if out == Vec3::zeros() { Vec3::x() } else { out },
                        lift: Some(0.6),
                        shake: 0.4,
                        attack: Some(attack),
                        ..Default::default()
                    },
                );
            } else if distance > 0.6 {
                let pull = -out * well.pull * dt;
                let upright = scene
                    .write_component::<ComponentKnockout, _>(tank, |knockout| {
                        let held =
                            knockout.state().is_blocking() || knockout.state().is_invulnerable();
                        let upright = knockout.state().is_upright();
                        if upright && !held {
                            let speed = MOST_PULL.max(knockout.knockback.magnitude());
                            let pulled = knockout.knockback + pull;
                            knockout.knockback = pulled.cap_magnitude(speed);
                        }
                        upright
                    })
                    .unwrap_or(false);
                if !upright {
                    push_body(scene, tank, pull * 0.8);
                }
            }
        }
        if burst {
            flash(scene, FlashKind::Blast, well.to, well.to, well.radius, 0.4);
            for i in 0..5 {
                let angle = i as f32 / 5.0 * std::f32::consts::TAU;
                let offset = vec3(angle.cos(), 0.4, angle.sin());
                crate::combat_vfx::spawn_impact(scene, well.to + offset, true);
            }
            scene.delete(game_object);
        }
    }
}

/// Where a round of `owner` at `position` flying along `direction` flies
/// after `dt` seconds near the open wells of its enemies.
pub(crate) fn bend(
    scene: &Scene,
    owner: GameObject,
    position: Vec3,
    direction: Vec3,
    dt: f32,
) -> Vec3 {
    let mut bent = direction;
    for object in scene.objects_with::<ComponentGravityWell>() {
        let Some(well) = scene.read_component::<ComponentGravityWell, _, _>(object, |well| *well)
        else {
            continue;
        };
        let to = well.to - position;
        if !well.is_open()
            || to.xz().magnitude() > well.radius
            || !well
                .owner
                .game_object(scene)
                .is_some_and(|thrower| are_enemies(scene, thrower, owner))
        {
            continue;
        }
        bent += flatten_xz(to) * (dt * 14.0);
    }
    flatten_xz(bent)
}
