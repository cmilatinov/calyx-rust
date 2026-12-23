//! PROTOTYPE (#610): quick driving. A tank with [`ComponentQuickDrive`] moves
//! the way its keys point on the screen instead of along its hull, and the
//! hull swings round after it. It also has more than one dodge to spend. One
//! key switches every tank between this and the old driving.

use super::is_player;
use crate::hull::{level_rotation, rotation_yaw, settle_hull, sweep_hull, turn_hull};
use crate::tank::ComponentTankController;
use crate::vision::flatten_xz;
use calyx_engine::component::{
    component, ComponentEventContext, ComponentID, ComponentUpdate, HookTarget,
};
use calyx_engine::input::Input;
use calyx_engine::math::Transform;
use calyx_engine::reflect::Reflect;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, Scene};
use nalgebra_glm::{vec3, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

/// The input action that switches between quick and old driving.
pub const DRIVE_ACTION: &str = "drive_mode";
/// Past this angle off its way, in radians, a tank drives backwards instead
/// of turning round.
const BACKWARDS_BEYOND: f32 = 1.9;

/// PROTOTYPE (#610). How a tank drives while quick driving is on.
#[component(uuid = "6d0f8a52-41c7-4b0e-9a63-2e5b7c1f9d34", hooks(Update))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Quick Drive (prototype)")]
#[serde(default)]
pub struct ComponentQuickDrive {
    /// Whether it drives this way, or the old way.
    pub on: bool,
    /// Top speed in every direction, in metres per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub speed: f32,
    /// How fast it gains speed and changes direction, in metres per second
    /// squared.
    #[reflect_attr(min = 0.0, speed = 0.5)]
    pub acceleration: f32,
    /// How fast it slides to a stop, in metres per second squared.
    #[reflect_attr(min = 0.0, speed = 0.5)]
    pub friction: f32,
    /// How fast the hull swings round to the way it drives, in radians per
    /// second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub turn_speed: f32,
    /// How many dodges it can save up. The air boost spends one too.
    #[reflect_attr(min = 1.0, speed = 1.0)]
    pub dodges: u32,

    /// How it moves over the ground, in metres per second.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) velocity: Vec3,
}

impl Default for ComponentQuickDrive {
    fn default() -> Self {
        Self {
            on: true,
            speed: 11.0,
            acceleration: 70.0,
            friction: 32.0,
            turn_speed: 11.0,
            dodges: 2,
            velocity: Vec3::zeros(),
        }
    }
}

impl ComponentUpdate for ComponentQuickDrive {
    fn update(
        _this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        _resources: &mut Resources,
        input: &Input,
    ) {
        if is_player(scene, game_object) && input.action(DRIVE_ACTION).just_pressed() {
            switch(scene, game_object);
        }
    }
}

/// Switches every tank to the driving `tank` does not use now.
pub(crate) fn switch(scene: &mut Scene, tank: GameObject) {
    let on = quick(scene, tank).is_none();
    let tanks: Vec<_> = scene.objects_with::<ComponentQuickDrive>().collect();
    for tank in tanks {
        let _ = scene.write_component::<ComponentQuickDrive, _>(tank, |drive| drive.on = on);
        stop(scene, tank);
    }
}

/// How `tank` drives, while it drives the quick way.
pub(crate) fn quick(scene: &Scene, tank: GameObject) -> Option<ComponentQuickDrive> {
    scene
        .read_component::<ComponentQuickDrive, _, _>(tank, |drive| *drive)
        .filter(|drive| drive.on)
}

/// How many dodges `tank` can save up.
pub(crate) fn dodges(scene: &Scene, tank: GameObject) -> u32 {
    quick(scene, tank).map_or(1, |drive| drive.dodges.max(1))
}

/// Brings `tank` to rest.
pub(crate) fn stop(scene: &mut Scene, tank: GameObject) {
    push(scene, tank, Vec3::zeros());
    let _ = scene.write_component::<ComponentTankController, _>(tank, |controller| {
        controller.speed = 0.0;
    });
}

/// Sets how `tank` moves over the ground, when it has quick driving.
pub(crate) fn push(scene: &mut Scene, tank: GameObject, velocity: Vec3) {
    if scene.has::<ComponentQuickDrive>(tank) {
        let _ = scene
            .write_component::<ComponentQuickDrive, _>(tank, |drive| drive.velocity = velocity);
    }
}

/// How `tank` moves over the ground by its own drive, in metres per second.
pub(crate) fn velocity(scene: &Scene, tank: GameObject) -> Vec3 {
    if let Some(drive) = quick(scene, tank) {
        return drive.velocity;
    }
    let speed = scene
        .read_component::<ComponentTankController, _, _>(tank, |controller| controller.speed)
        .unwrap_or(0.0);
    flatten_xz(scene.world_transform(tank).rotation * Vec3::z()) * speed
}

/// The way the movement keys point on the screen, no longer than 1.
pub(crate) fn keys(input: &Input) -> Vec3 {
    let keys = vec3(input.axis("move_right"), 0.0, input.axis("move_forward"));
    keys / keys.magnitude().max(1.0)
}

/// Where a tank with `drive` wants to go this frame: `wanted` is its way, up
/// to 1 long. Returns its new velocity after `dt` seconds.
fn advance(drive: &ComponentQuickDrive, wanted: Vec3, dt: f32) -> Vec3 {
    let target = wanted * drive.speed;
    let rate = if wanted == Vec3::zeros() {
        drive.friction
    } else {
        drive.acceleration
    };
    let change = target - drive.velocity;
    let most = rate.max(0.0) * dt;
    if change.magnitude() <= most {
        target
    } else {
        drive.velocity + change.normalize() * most
    }
}

/// How far a hull facing `yaw` turns to drive along `way`, in radians: nose
/// first, or tail first when that is much the shorter turn.
fn turn_to(yaw: f32, way: Vec3) -> f32 {
    let wrap = |angle: f32| (angle + PI).rem_euclid(TAU) - PI;
    let off = wrap(way.x.atan2(way.z) - yaw);
    if off.abs() > BACKWARDS_BEYOND {
        wrap(off + PI)
    } else {
        off
    }
}

/// Drives `tank` along `wanted`, a way over the ground up to 1 long, for a
/// frame. Returns where it is now, or None when it drives the old way.
pub(crate) fn drive(
    scene: &mut Scene,
    tank: GameObject,
    wanted: Vec3,
    dt: f32,
    controller: &mut ComponentTankController,
) -> Option<Transform> {
    let drive = quick(scene, tank)?;
    let initial = scene.world_transform(tank);
    let mut pose = initial;
    pose.rotation = level_rotation(&pose.rotation);
    let mut velocity = advance(&drive, wanted, dt);

    let mut changed = false;
    if wanted != Vec3::zeros() {
        let most = drive.turn_speed.max(0.0) * dt;
        let turn = turn_to(rotation_yaw(&pose.rotation), wanted).clamp(-most, most);
        changed = turn.abs() > 1e-5 && turn_hull(scene, &mut pose, turn);
    }
    let mut driven = 0.0;
    // The middle of the frame's speeds, so the way it covers hardly depends
    // on the frame rate.
    let step = (drive.velocity + velocity) * 0.5 * dt;
    if step.magnitude() > f32::EPSILON {
        let (movement, contact) = sweep_hull(scene, &pose, step);
        // A wall takes what goes into it, and leaves the rest to slide.
        if let Some(normal) = contact {
            velocity -= normal * velocity.dot(&normal).min(0.0);
        }
        pose.translate(&movement);
        driven = movement.magnitude();
        changed = true;
    }
    push(scene, tank, velocity);
    let ahead = velocity.dot(&flatten_xz(pose.rotation * Vec3::z()));
    controller.speed = velocity.magnitude() * if ahead < 0.0 { -1.0 } else { 1.0 };
    Some(settle_hull(scene, tank, &initial, pose, driven, changed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn a_quick_tank_starts_fast_and_slides_to_a_stop() {
        let mut drive = ComponentQuickDrive::default();
        for _ in 0..12 {
            drive.velocity = advance(&drive, Vec3::x(), 1.0 / 60.0);
        }
        // At top speed within a fifth of a second.
        assert_eq!(drive.velocity, Vec3::x() * drive.speed);
        let mut slid = 0.0;
        while drive.velocity != Vec3::zeros() {
            drive.velocity = advance(&drive, Vec3::zeros(), 1.0 / 60.0);
            slid += drive.velocity.magnitude() / 60.0;
        }
        assert!((1.0..2.5).contains(&slid), "{slid} m");
    }

    #[test]
    fn a_hull_turns_the_short_way_and_backs_up_rather_than_turn_round() {
        assert!((turn_to(0.0, Vec3::x()) - FRAC_PI_2).abs() < 1e-5);
        assert!((turn_to(0.0, -Vec3::x()) + FRAC_PI_2).abs() < 1e-5);
        assert!(turn_to(0.0, -Vec3::z()).abs() < 1e-5);
    }
}
