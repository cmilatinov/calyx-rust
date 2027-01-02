//! PROTOTYPE (#610): the player's second set of abilities. The swap trades
//! places with the enemy nearest the cursor, a bounce pad throws whoever touches it, a
//! ground slam crashes down on everyone near, a wall rises for a while, a
//! tether ties two enemies together, and a sticky bomb is passed on by touch.
//! The bots do not use them yet.

use super::abilities::{
    aim_point, cube, spawn, ComponentTankAbilities, BLACK_MATERIAL, METAL_MATERIAL, RESET_ACTION,
    YELLOW_MATERIAL,
};
use super::loadout::{Ability, SLOT_ACTIONS};
use super::logic::{Evade, Stance};
use super::tally::{Attack, Cause};
use super::{
    are_enemies, body_velocity, drive, enemies_of, evade, flash, ground_height, has_ground,
    hull_center, is_player, knock_down, place, push_body, recovery_pose, seen_enemies_of,
    set_body_type, strike, ComponentKnockout, FlashKind, Hit,
};
use crate::hull::level_rotation;
use crate::projectile::first_obstacle_time;
use crate::vision::flatten_xz;
use calyx_engine::component::{
    component, ColliderShape, ComponentCollider, ComponentEventContext, ComponentRigidBody,
    ComponentUpdate, HookTarget, RigidBodyType,
};
use calyx_engine::input::Input;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, GameObjectRef, Scene};
use calyx_engine::utils::Uuid;
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec3, Vec3};

/// The abilities, in the order of the HUD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gadget {
    Swap,
    Pad,
    Slam,
    Wall,
    Tether,
    Sticky,
}

impl Gadget {
    pub const ALL: [Self; 6] = [
        Self::Swap,
        Self::Pad,
        Self::Slam,
        Self::Wall,
        Self::Tether,
        Self::Sticky,
    ];
}

/// How high above the ground a bomb flies, in metres.
const FLIGHT_HEIGHT: f32 = 1.0;
/// How fast it gets to that height, in metres per second.
const FLIGHT_CLIMB: f32 = 14.0;
/// How far above or below a bomb the tank it hits may be, in metres: from
/// the air it still finds the tanks on the ground.
const FLIGHT_REACH_UP: f32 = 7.0;
/// How near a tank must come to a bomb's middle to be hit, in metres.
const SHOT_RADIUS: f32 = 1.5;
/// How thick a raised wall is, and how high it stands, in metres.
const WALL_DEPTH: f32 = 0.8;
const WALL_HEIGHT: f32 = 1.8;
/// How near a wall's sides no tank may stand when it rises, in metres.
const WALL_CLEARANCE: f32 = 1.4;
/// How long a wall takes to rise, and to sink again, in seconds.
const WALL_RISE: f32 = 0.2;
/// The longest a slam's time in the air counts, in seconds.
const SLAM_MOST_AIR: f32 = 1.5;
/// A slamming tank this near the ground lands, in metres.
const SLAM_LANDS: f32 = 0.9;

/// A ground slam under way.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Slam {
    /// Seconds in the air.
    air: f32,
    /// Seconds it has been crashing down for, once it does.
    diving: Option<f32>,
}

/// PROTOTYPE (#610). The player's second set of abilities and their tuning.
#[component(uuid = "c1d6a5de-3f58-4d0b-8a4e-7b0f52c7e911", hooks(Update))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Tank Gadgets (prototype)")]
#[serde(default)]
pub struct ComponentTankGadgets {
    /// Seconds between swaps.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub swap_cooldown: f32,
    /// Seconds from letting go of the key to the swap.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub swap_delay: f32,
    /// How far the swap orb flies, in metres.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub swap_range: f32,
    /// Seconds between bounce pads.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub pad_cooldown: f32,
    /// How far away a pad can be put, in metres.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub pad_range: f32,
    /// How fast a pad throws a tank along the ground and up, in metres per
    /// second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub pad_speed: f32,
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub pad_lift: f32,
    /// Seconds a pad lies there for.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub pad_life: f32,
    /// Seconds between ground slams.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub slam_cooldown: f32,
    /// How fast a slam hops up first, in metres per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub slam_hop: f32,
    /// How fast it crashes down, in metres per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub slam_speed: f32,
    /// How far its blast reaches, in metres.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub slam_radius: f32,
    /// Percent it adds, and its knockback at 0% in metres per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub slam_damage: f32,
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub slam_knockback: f32,
    /// How much of both each second in the air adds, as a share.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub slam_air_bonus: f32,
    /// Seconds between walls.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub wall_cooldown: f32,
    /// How far away a wall can rise, in metres.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub wall_range: f32,
    /// How long a wall is, in metres.
    #[reflect_attr(min = 0.5, speed = 0.1)]
    pub wall_length: f32,
    /// Seconds a wall stands for.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub wall_life: f32,
    /// Seconds between tethers.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub tether_cooldown: f32,
    /// How far away the first enemy may be, and the second from the first, in
    /// metres.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub tether_range: f32,
    /// How far apart the two can get, in metres.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub tether_length: f32,
    /// Seconds a tether holds for.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub tether_life: f32,
    /// Seconds between sticky bombs.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub sticky_cooldown: f32,
    /// The sticky bomb's speed, in metres per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub sticky_speed: f32,
    /// How far it flies, in metres.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub sticky_range: f32,
    /// Seconds before it blows once it sticks.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub sticky_fuse: f32,

    /// Seconds until each can be used again, in the order of [`Gadget::ALL`].
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) waits: [f32; 6],
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) slam: Option<Slam>,
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) swap: SwapAim,
}

/// How far a swap has come.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum SwapAim {
    #[default]
    Idle,
    /// The key is down: letting go swaps with this enemy, if there is one.
    Aiming(Option<Uuid>),
    /// Let go: it trades places with this enemy in `left` seconds.
    Locked { target: Uuid, left: f32 },
}

impl Default for ComponentTankGadgets {
    fn default() -> Self {
        Self {
            swap_cooldown: 25.0,
            swap_delay: 0.6,
            swap_range: 24.0,
            pad_cooldown: 7.0,
            pad_range: 7.0,
            pad_speed: 13.0,
            pad_lift: 9.0,
            pad_life: 20.0,
            slam_cooldown: 7.0,
            slam_hop: 9.0,
            slam_speed: 28.0,
            slam_radius: 5.0,
            slam_damage: 9.0,
            slam_knockback: 8.0,
            slam_air_bonus: 0.8,
            wall_cooldown: 14.0,
            wall_range: 9.0,
            wall_length: 5.0,
            wall_life: 10.0,
            tether_cooldown: 12.0,
            tether_range: 16.0,
            tether_length: 5.0,
            tether_life: 7.0,
            sticky_cooldown: 9.0,
            sticky_speed: 24.0,
            sticky_range: 20.0,
            sticky_fuse: 3.0,
            waits: [0.0; 6],
            slam: None,
            swap: SwapAim::Idle,
        }
    }
}

impl ComponentTankGadgets {
    /// These with their tuning, all ready.
    pub(crate) fn reset(&self) -> Self {
        Self {
            waits: [0.0; 6],
            slam: None,
            swap: SwapAim::Idle,
            ..*self
        }
    }

    pub(crate) fn cooldown(&self, gadget: Gadget) -> f32 {
        match gadget {
            Gadget::Swap => self.swap_cooldown,
            Gadget::Pad => self.pad_cooldown,
            Gadget::Slam => self.slam_cooldown,
            Gadget::Wall => self.wall_cooldown,
            Gadget::Tether => self.tether_cooldown,
            Gadget::Sticky => self.sticky_cooldown,
        }
    }

    pub(crate) fn wait(&self, gadget: Gadget) -> f32 {
        self.waits[gadget as usize]
    }
}

impl ComponentUpdate for ComponentTankGadgets {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        input: &Input,
    ) {
        if !is_player(scene, game_object)
            || crate::game_state::combat_paused(scene)
            || super::domination::winner(scene).is_some()
            || input.action(RESET_ACTION).just_pressed()
        {
            return;
        }
        let dt = resources.time.delta_time().max(0.0);
        let Some(mut gadgets) = this.write(scene, |gadgets| {
            for wait in &mut gadgets.waits {
                *wait = (*wait - dt).max(0.0);
            }
            *gadgets
        }) else {
            return;
        };
        let slots = scene
            .read_component::<ComponentTankAbilities, _, _>(game_object, |a| a.slots())
            .unwrap_or_default();
        let mut swap_held = false;
        for (ability, action) in slots.into_iter().zip(SLOT_ACTIONS) {
            let Some(gadget) = ability.gadget() else {
                continue;
            };
            if gadget == Gadget::Swap {
                swap_held = input.action(action).pressed();
                continue;
            }
            if gadgets.wait(gadget) <= 0.0
                && input.action(action).just_pressed()
                && use_gadget(scene, game_object, &mut gadgets, gadget)
            {
                gadgets.waits[gadget as usize] = gadgets.cooldown(gadget);
            }
        }
        advance_swap(scene, game_object, &mut gadgets, swap_held, dt);
        update_slam(scene, game_object, &mut gadgets, dt);
        let _ = this.write(scene, |component| *component = gadgets);
    }
}

/// Uses `gadget` with `tank`. False when it cannot now, which costs nothing.
pub(crate) fn use_gadget(
    scene: &mut Scene,
    tank: GameObject,
    gadgets: &mut ComponentTankGadgets,
    gadget: Gadget,
) -> bool {
    let Some(stance) =
        scene.read_component::<ComponentKnockout, _, _>(tank, |knockout| knockout.state.stance)
    else {
        return false;
    };
    let upright = stance == Stance::Upright;
    let tumbling = matches!(stance, Stance::KnockedDown { .. });
    let aim = aim_point(scene, tank, 8.0);
    match gadget {
        // This one also works out of a tumble.
        Gadget::Slam if (upright || tumbling) && gadgets.slam.is_none() => {
            start_slam(scene, tank, gadgets, upright);
            true
        }
        Gadget::Pad if upright => put_pad(scene, tank, gadgets, aim),
        Gadget::Wall if upright => raise_wall(scene, tank, gadgets, aim).is_some(),
        Gadget::Tether if upright => tie(scene, tank, gadgets, aim).is_some(),
        Gadget::Sticky if upright => {
            let (speed, range) = (gadgets.sticky_speed, gadgets.sticky_range);
            shoot(scene, tank, aim, speed, range, gadgets.sticky_fuse);
            true
        }
        _ => false,
    }
}

/// The way from `tank` to `aim` over the ground, or ahead when it is at it.
fn way_to(scene: &Scene, tank: GameObject, aim: Vec3) -> Vec3 {
    let pose = scene.world_transform(tank);
    match flatten_xz(aim - pose.position) {
        none if none == Vec3::zeros() => flatten_xz(pose.rotation * Vec3::z()),
        way => way,
    }
}

fn is_out(scene: &Scene, tank: GameObject) -> bool {
    scene
        .read_component::<ComponentKnockout, _, _>(tank, |k| k.state.is_knocked_out())
        .unwrap_or(true)
}

/// Every tank that is not knocked out.
fn tanks_in_play(scene: &Scene) -> Vec<GameObject> {
    scene
        .objects_with::<ComponentKnockout>()
        .filter(|&tank| !is_out(scene, tank))
        .collect()
}

/// Whether a tank shrugs off what would throw it.
fn is_held(scene: &Scene, tank: GameObject) -> bool {
    scene
        .read_component::<ComponentKnockout, _, _>(tank, |k| {
            k.state.is_blocking() || k.state.is_invulnerable()
        })
        .unwrap_or(true)
}

fn is_upright(scene: &Scene, tank: GameObject) -> bool {
    scene
        .read_component::<ComponentKnockout, _, _>(tank, |k| k.state.is_upright())
        .unwrap_or(false)
}

fn is_tumbling(scene: &Scene, tank: GameObject) -> bool {
    scene
        .read_component::<ComponentKnockout, _, _>(tank, |k| {
            matches!(k.state.stance, Stance::KnockedDown { .. })
        })
        .unwrap_or(false)
}

// The sticky bomb in flight.

/// PROTOTYPE (#610). A sticky bomb in flight.
#[component(uuid = "5b7b2f0e-0c4a-4b57-9d0c-1f2d9a4c6e37", hooks(Update))]
#[derive(Clone, Copy, Default)]
#[reflect_attr(name = "Gadget Shot (prototype)")]
#[serde(default)]
pub struct ComponentGadgetShot {
    pub owner: GameObjectRef,
    pub direction: Vec3,
    pub speed: f32,
    /// How much further it flies, in metres.
    pub reach: f32,
    /// Its fuse once it sticks, in seconds.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) fuse: f32,
}

impl ComponentUpdate for ComponentGadgetShot {
    fn update(
        _this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        if !crate::game_state::combat_paused(scene) {
            advance_shot(scene, game_object, resources.time.delta_time().max(0.0));
        }
    }
}

/// Shoots a sticky bomb from `tank` at `aim`.
fn shoot(
    scene: &mut Scene,
    tank: GameObject,
    aim: Vec3,
    speed: f32,
    reach: f32,
    fuse: f32,
) -> GameObject {
    let direction = way_to(scene, tank, aim);
    let from = hull_center(scene, tank);
    let shot = spawn(scene, "Sticky Bomb", from, UnitQuaternion::identity());
    let parts = [(0.6, BLACK_MATERIAL), (0.4, YELLOW_MATERIAL)];
    for (i, (size, material)) in parts.into_iter().enumerate() {
        let up = Vec3::y() * (i as f32 * 0.3);
        cube(scene, shot, "Part", up, Vec3::repeat(size), material);
    }
    scene.add_component(
        shot,
        ComponentGadgetShot {
            owner: GameObjectRef::new(scene.uuid(tank)),
            direction,
            speed,
            reach,
            fuse,
        },
    );
    crate::brush::reveal_shooter(scene, tank);
    crate::vision::refresh(scene, &[shot]);
    shot
}

pub(crate) fn advance_shot(scene: &mut Scene, object: GameObject, dt: f32) {
    let Some(mut shot) = scene.read_component::<ComponentGadgetShot, _, _>(object, |shot| *shot)
    else {
        return;
    };
    let Some(owner) = shot.owner.game_object(scene) else {
        scene.delete(object);
        return;
    };
    let pose = scene.world_transform(object);
    let start = pose.position;
    let step = (shot.speed * dt).min(shot.reach);
    let mut end = start + shot.direction * step;
    // Down, or up, to just above the ground.
    let level = floor(scene, start, 0.0).unwrap_or(0.0) + FLIGHT_HEIGHT;
    let climb = FLIGHT_CLIMB * dt;
    end.y += (level - start.y).clamp(-climb, climb);
    // Below the ground's edge there is nothing to stop it.
    let wall = if start.y > level - 0.5 {
        first_obstacle_time(scene, start, end, 0.25)
    } else {
        None
    };
    let stop = start + (end - start) * wall.unwrap_or(1.0);
    let hit = enemies_of(scene, owner)
        .into_iter()
        .filter_map(|tank| {
            let center = hull_center(scene, tank);
            let flat = |v: Vec3| vec3(v.x, 0.0, v.z);
            if (center.y - start.y).abs() > FLIGHT_REACH_UP || evade(scene, tank) != Evade::Hit {
                return None;
            }
            crate::projectile::segment_sphere_entry(
                flat(start),
                flat(stop),
                flat(center),
                SHOT_RADIUS,
            )
            .map(|time| (tank, time))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(tank, _)| tank);
    shot.reach -= step;
    if hit.is_some() {
        stick(scene, object, &shot, hit, shot.fuse);
    } else if wall.is_some() || shot.reach <= 1e-3 {
        place(scene, object, stop, pose.rotation);
        stick(scene, object, &shot, None, shot.fuse);
    } else {
        place(scene, object, end, pose.rotation);
        let _ = scene.write_component::<ComponentGadgetShot, _>(object, |s| *s = shot);
    }
}

/// The height of the ground at `position`; `rest` in a scene without any
/// ground, and None where there is none to stand on.
fn floor(scene: &Scene, position: Vec3, rest: f32) -> Option<f32> {
    if has_ground(scene) {
        ground_height(scene, position)
    } else {
        Some(rest)
    }
}

// The swap.

/// Whether `tank` can trade places now.
fn can_swap(scene: &Scene, tank: GameObject) -> bool {
    is_upright(scene, tank) || is_tumbling(scene, tank)
}

/// The enemy a swap by `tank` takes: the one it sees nearest the cursor within its
/// range that can trade places.
fn swap_target(scene: &Scene, tank: GameObject, range: f32) -> Option<GameObject> {
    let from = scene.world_transform(tank).position;
    let aim = aim_point(scene, tank, 8.0);
    let away = |other: GameObject, point: Vec3| {
        let at = scene.world_transform(other).position;
        vec3(at.x - point.x, 0.0, at.z - point.z).magnitude()
    };
    seen_enemies_of(scene, tank)
        .into_iter()
        .filter(|&other| {
            let safe = scene
                .read_component::<ComponentKnockout, _, _>(other, |k| k.state.is_invulnerable())
                .unwrap_or(true);
            can_swap(scene, other) && !safe && away(other, from) <= range
        })
        .min_by(|&a, &b| away(a, aim).total_cmp(&away(b, aim)))
}

/// Runs `tank`'s swap on by `dt`: while its key is `held` it marks the enemy
/// it would take, letting go locks that one, and a moment later the two trade
/// places. One that finds nobody, or fails, costs nothing.
pub(crate) fn advance_swap(
    scene: &mut Scene,
    tank: GameObject,
    gadgets: &mut ComponentTankGadgets,
    held: bool,
    dt: f32,
) {
    let wait = Gadget::Swap as usize;
    gadgets.swap = match gadgets.swap {
        SwapAim::Locked { target, left } if left > dt => SwapAim::Locked {
            target,
            left: left - dt,
        },
        SwapAim::Locked { target, .. } => {
            let swapped = GameObjectRef::new(target)
                .game_object(scene)
                .is_some_and(|target| swap(scene, tank, target));
            if !swapped {
                gadgets.waits[wait] = 0.0;
            }
            SwapAim::Idle
        }
        _ if held && gadgets.waits[wait] <= 0.0 && can_swap(scene, tank) => {
            let target = swap_target(scene, tank, gadgets.swap_range);
            SwapAim::Aiming(target.map(|target| scene.uuid(target)))
        }
        SwapAim::Aiming(Some(target)) if !held => {
            gadgets.waits[wait] = gadgets.swap_cooldown;
            SwapAim::Locked {
                target,
                left: gadgets.swap_delay,
            }
        }
        _ => SwapAim::Idle,
    };
}

/// Stands `tank` upright at `position`, whatever it was doing.
fn stand(scene: &mut Scene, tank: GameObject, position: Vec3, rotation: UnitQuaternion<f32>) {
    let Some(knockout) = scene.write_component::<ComponentKnockout, _>(tank, |knockout| {
        let tuning = knockout.tuning();
        if !knockout.state.is_upright() {
            knockout.state.recover(&tuning);
        }
        knockout.righting = None;
        knockout.pending_launch = None;
        knockout.hitstop = 0.0;
        knockout.knockback = Vec3::zeros();
        knockout.rest_height = position.y;
        knockout.clone()
    }) else {
        return;
    };
    set_body_type(
        scene,
        tank,
        RigidBodyType::KinematicPositionBased,
        &knockout,
    );
    place(scene, tank, position, rotation);
    drive::stop(scene, tank);
}

/// `a` and `b` trade places, and what they were doing there: whoever takes
/// a tumbling tank's place falls on in it. False when either is out, hooked,
/// getting up or invulnerable.
pub(crate) fn swap(scene: &mut Scene, a: GameObject, b: GameObject) -> bool {
    let invulnerable = scene
        .read_component::<ComponentKnockout, _, _>(b, |k| k.state.is_invulnerable())
        .unwrap_or(true);
    if !can_swap(scene, a) || !can_swap(scene, b) || invulnerable {
        return false;
    }
    let was = |tank| {
        (
            scene.world_transform(tank),
            is_tumbling(scene, tank).then(|| body_velocity(scene, tank)),
        )
    };
    let (at_a, at_b) = (was(a), was(b));
    for (tank, own, (pose, falling)) in [(a, at_a.0, at_b), (b, at_b.0, at_a)] {
        match falling {
            Some(velocity) => {
                place(scene, tank, pose.position, pose.rotation);
                knock_down(scene, tank, velocity, 3.0);
            }
            None => stand(scene, tank, pose.position, level_rotation(&own.rotation)),
        }
    }
    // Each is where the other was now.
    for (tank, pose) in [(b, at_a.0), (a, at_b.0)] {
        let at = pose.position + Vec3::y() * 0.5;
        let star = flash(scene, FlashKind::Perfect, at, at, 2.4, 0.35);
        super::give_away(scene, tank, &[star]);
    }
    true
}

// The sticky bomb.

/// PROTOTYPE (#610). A sticky bomb on a tank or on the ground. Whoever its
/// carrier touches takes it over.
#[component(uuid = "a0c1f7d9-6c7e-4d5e-8f56-21b6b1c4d8e2", hooks(Update))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Sticky Bomb (prototype)")]
#[serde(default)]
pub struct ComponentStickyBomb {
    pub owner: GameObjectRef,
    /// Seconds until it blows.
    pub fuse: f32,
    /// How near another tank takes it over, in metres.
    pub touch: f32,
    /// How far its blast reaches, in metres.
    pub blast: f32,
    /// Percent it adds to its carrier, and its knockback at 0% in metres per
    /// second.
    pub damage: f32,
    pub knockback: f32,
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) carrier: Option<GameObjectRef>,
    /// Seconds before it can be passed on again.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) settled: f32,
}

impl Default for ComponentStickyBomb {
    fn default() -> Self {
        Self {
            owner: Default::default(),
            fuse: 3.0,
            touch: 3.2,
            blast: 4.5,
            damage: 22.0,
            knockback: 12.0,
            carrier: None,
            settled: 0.0,
        }
    }
}

/// The shot `object` sticks to `carrier`, or to the ground, and its fuse
/// starts.
fn stick(
    scene: &mut Scene,
    object: GameObject,
    shot: &ComponentGadgetShot,
    carrier: Option<GameObject>,
    fuse: f32,
) {
    let pose = scene.world_transform(object);
    scene.delete(object);
    let bomb = spawn(scene, "Sticky Bomb", pose.position, pose.rotation);
    for (up, size, material) in [
        (0.0, vec3(0.7, 0.7, 0.7), BLACK_MATERIAL),
        (0.42, vec3(0.3, 0.2, 0.3), YELLOW_MATERIAL),
    ] {
        cube(scene, bomb, "Part", Vec3::y() * up, size, material);
    }
    scene.add_component(
        bomb,
        ComponentStickyBomb {
            owner: shot.owner,
            fuse,
            carrier: carrier.map(|tank| GameObjectRef::new(scene.uuid(tank))),
            settled: 0.6,
            ..Default::default()
        },
    );
    crate::vision::refresh(scene, &[bomb]);
}

impl ComponentUpdate for ComponentStickyBomb {
    fn update(
        _this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        if !crate::game_state::combat_paused(scene) {
            advance_bomb(scene, game_object, resources.time.delta_time().max(0.0));
        }
    }
}

pub(crate) fn advance_bomb(scene: &mut Scene, object: GameObject, dt: f32) {
    let Some(mut bomb) = scene.read_component::<ComponentStickyBomb, _, _>(object, |bomb| *bomb)
    else {
        return;
    };
    let Some(owner) = bomb.owner.game_object(scene) else {
        scene.delete(object);
        return;
    };
    let mut carrier = match bomb.carrier {
        Some(carrier) => match carrier.game_object(scene) {
            Some(tank) if !is_out(scene, tank) => Some(tank),
            // It goes out with its carrier.
            _ => {
                scene.delete(object);
                return;
            }
        },
        None => None,
    };
    bomb.fuse -= dt;
    bomb.settled = (bomb.settled - dt).max(0.0);
    let mut at = match carrier {
        Some(tank) => hull_center(scene, tank) + Vec3::y() * 1.3,
        None => scene.world_transform(object).position,
    };
    if bomb.settled <= 0.0 {
        // Between the two hulls: the bomb itself rides high.
        let from = carrier.map_or(at, |tank| hull_center(scene, tank));
        let next = tanks_in_play(scene)
            .into_iter()
            .filter(|&tank| Some(tank) != carrier)
            // Off the ground only its enemies pick it up; from a tank,
            // anyone does.
            .filter(|&tank| carrier.is_some() || are_enemies(scene, owner, tank))
            .map(|tank| (tank, (hull_center(scene, tank) - from).magnitude()))
            .filter(|(_, distance)| *distance <= bomb.touch)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((tank, _)) = next {
            carrier = Some(tank);
            bomb.carrier = Some(GameObjectRef::new(scene.uuid(tank)));
            bomb.settled = 0.6;
            at = hull_center(scene, tank) + Vec3::y() * 1.3;
        }
    }
    if bomb.fuse > 0.0 {
        let rotation = scene.world_transform(object).rotation;
        place(scene, object, at, rotation);
        let _ = scene.write_component::<ComponentStickyBomb, _>(object, |b| *b = bomb);
        return;
    }
    scene.delete(object);
    let attack = Attack::new(scene, owner, Cause::Ability(Ability::Sticky));
    for tank in tanks_in_play(scene) {
        let carries = Some(tank) == carrier;
        let offset = hull_center(scene, tank) - at;
        if !carries && (offset.magnitude() > bomb.blast || !are_enemies(scene, owner, tank)) {
            continue;
        }
        let share = if carries { 1.0 } else { 0.7 };
        // The carrier goes on the way it was driving.
        let away = if carries {
            flatten_xz(drive::velocity(scene, tank) + body_velocity(scene, tank))
        } else {
            flatten_xz(offset)
        };
        let direction = if away == Vec3::zeros() {
            flatten_xz(scene.world_transform(tank).rotation * Vec3::z())
        } else {
            away
        };
        strike(
            scene,
            tank,
            Hit {
                damage: bomb.damage * share,
                knockback: bomb.knockback * share,
                direction,
                lift: Some(0.9),
                launches: carries,
                hitstop: 0.05,
                shake: 0.6,
                attack: Some(attack),
                ..Default::default()
            },
        );
    }
    burst(scene, at, bomb.blast);
}

/// A blast's ring and sparks at `at`.
fn burst(scene: &mut Scene, at: Vec3, radius: f32) {
    flash(scene, FlashKind::Blast, at, at, radius, 0.4);
    for i in 0..5 {
        let angle = i as f32 / 5.0 * std::f32::consts::TAU;
        let offset = vec3(angle.cos(), 0.3, angle.sin());
        crate::combat_vfx::spawn_impact(scene, at + offset, true);
    }
}

// The bounce pad.

/// PROTOTYPE (#610). A pad that throws every tank that touches it, its
/// owner's and its owner too.
#[component(uuid = "e3a4f5b0-9d2c-4c6b-a7f1-6f0b8c2d1e55", hooks(Update))]
#[derive(Clone, Copy, Default)]
#[reflect_attr(name = "Bounce Pad (prototype)")]
#[serde(default)]
pub struct ComponentBouncePad {
    pub owner: GameObjectRef,
    /// How it throws a tank, in metres per second.
    pub throw: Vec3,
    /// Seconds left.
    pub life: f32,
    /// How near a tank touches it, in metres.
    pub radius: f32,
}

/// Puts a pad down towards `aim`, where there is ground, throwing the way
/// from `tank` to `aim`. It takes the tank's last pad away.
fn put_pad(scene: &mut Scene, tank: GameObject, gadgets: &ComponentTankGadgets, aim: Vec3) -> bool {
    let from = scene.world_transform(tank).position;
    let way = way_to(scene, tank, aim);
    let wanted = (aim - from).xz().magnitude().clamp(3.0, gadgets.pad_range);
    let spot = [wanted, wanted * 0.75, wanted * 0.5]
        .into_iter()
        .find_map(|distance| {
            let mut spot = from + way * distance;
            spot.y = floor(scene, spot, from.y)?;
            Some(spot)
        });
    let Some(spot) = spot else {
        return false;
    };
    let owner = GameObjectRef::new(scene.uuid(tank));
    let old: Vec<_> = scene
        .objects_with::<ComponentBouncePad>()
        .filter(|&pad| {
            scene.read_component::<ComponentBouncePad, _, _>(pad, |pad| pad.owner.id())
                == Some(owner.id())
        })
        .collect();
    for pad in old {
        scene.delete(pad);
    }
    let yaw = UnitQuaternion::from_euler_angles(0.0, way.x.atan2(way.z), 0.0);
    let pad = spawn(scene, "Bounce Pad", spot, yaw);
    for (name, offset, size, material) in [
        (
            "Base",
            vec3(0.0, 0.08, 0.0),
            vec3(2.2, 0.16, 2.2),
            METAL_MATERIAL,
        ),
        (
            "Shaft",
            vec3(0.0, 0.2, -0.25),
            vec3(0.4, 0.1, 1.1),
            YELLOW_MATERIAL,
        ),
        (
            "Tip",
            vec3(0.0, 0.2, 0.5),
            vec3(1.1, 0.1, 0.4),
            YELLOW_MATERIAL,
        ),
        (
            "Point",
            vec3(0.0, 0.2, 0.8),
            vec3(0.5, 0.1, 0.3),
            YELLOW_MATERIAL,
        ),
    ] {
        cube(scene, pad, name, offset, size, material);
    }
    scene.add_component(
        pad,
        ComponentBouncePad {
            owner,
            throw: way * gadgets.pad_speed + Vec3::y() * gadgets.pad_lift,
            life: gadgets.pad_life,
            radius: 1.7,
        },
    );
    crate::vision::refresh(scene, &[pad]);
    true
}

impl ComponentUpdate for ComponentBouncePad {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        if crate::game_state::combat_paused(scene) {
            return;
        }
        let dt = resources.time.delta_time().max(0.0);
        let Some(pad) = this.write(scene, |pad| {
            pad.life -= dt;
            *pad
        }) else {
            return;
        };
        if pad.life <= 0.0 {
            scene.delete(game_object);
            return;
        }
        let at = scene.world_transform(game_object).position;
        for tank in tanks_in_play(scene) {
            let offset = scene.world_transform(tank).position - at;
            // One just thrown is on its way already.
            let fresh = scene
                .read_component::<ComponentKnockout, _, _>(tank, |k| k.since_launch < 0.5)
                .unwrap_or(true);
            if offset.xz().magnitude() > pad.radius
                || offset.y.abs() > 1.4
                || is_held(scene, tank)
                || !(is_upright(scene, tank) || is_tumbling(scene, tank) && !fresh)
            {
                continue;
            }
            knock_down(scene, tank, pad.throw, 2.5);
            flash(scene, FlashKind::Blast, at, at, 2.4, 0.25);
            crate::combat_vfx::spawn_impact(scene, at + Vec3::y() * 0.4, false);
        }
    }
}

// The ground slam.

/// Hops `tank` up for a slam, or from a tumble crashes it down at once.
fn start_slam(
    scene: &mut Scene,
    tank: GameObject,
    gadgets: &mut ComponentTankGadgets,
    upright: bool,
) {
    if upright {
        let hop = drive::velocity(scene, tank) * 0.7 + Vec3::y() * gadgets.slam_hop;
        knock_down(scene, tank, hop, 0.0);
        gadgets.slam = Some(Slam::default());
        return;
    }
    let air = scene
        .read_component::<ComponentKnockout, _, _>(tank, |k| k.since_launch)
        .unwrap_or(0.0);
    gadgets.slam = Some(Slam {
        air: air.min(SLAM_MOST_AIR),
        diving: Some(0.0),
    });
}

/// Takes the slam under way on by a frame: up, down, and the blast where it
/// lands. Past the edge of the ground it only falls.
pub(crate) fn update_slam(
    scene: &mut Scene,
    tank: GameObject,
    gadgets: &mut ComponentTankGadgets,
    dt: f32,
) {
    let Some(mut slam) = gadgets.slam else {
        return;
    };
    if !is_tumbling(scene, tank) {
        gadgets.slam = None;
        return;
    }
    slam.air += dt;
    let velocity = body_velocity(scene, tank);
    // The body turns dynamic on the next step: give the hop a moment.
    if slam.diving.is_none() && slam.air > 0.15 && velocity.y < 1.5 {
        slam.diving = Some(0.0);
    }
    let Some(diving) = slam.diving else {
        gadgets.slam = Some(slam);
        return;
    };
    let pose = scene.world_transform(tank);
    let rest = scene
        .read_component::<ComponentKnockout, _, _>(tank, |k| k.rest_height)
        .unwrap_or(0.0);
    let ground = floor(scene, pose.position, rest);
    let center = hull_center(scene, tank);
    let landed = ground.is_some_and(|ground| center.y - ground < 0.9 + SLAM_LANDS)
        // Or it came down on top of cover.
        || diving > 0.12 && velocity.y > -2.0;
    if !landed {
        slam.diving = Some(diving + dt);
        gadgets.slam = Some(slam);
        let down = vec3(velocity.x * 0.9, -gadgets.slam_speed, velocity.z * 0.9);
        ComponentRigidBody::set_linear_velocity(scene, tank, down);
        ComponentRigidBody::set_angular_velocity(scene, tank, Vec3::zeros());
        return;
    }
    gadgets.slam = None;
    let share = 1.0 + gadgets.slam_air_bonus * slam.air.min(SLAM_MOST_AIR);
    crate::brush::reveal_shooter(scene, tank);
    let attack = Attack::new(scene, tank, Cause::Ability(Ability::Slam));
    for enemy in enemies_of(scene, tank) {
        let offset = hull_center(scene, enemy) - center;
        if offset.xz().magnitude() > gadgets.slam_radius || offset.y.abs() > 3.0 {
            continue;
        }
        let away = flatten_xz(offset);
        strike(
            scene,
            enemy,
            Hit {
                damage: gadgets.slam_damage * share,
                knockback: gadgets.slam_knockback * share,
                direction: if away == Vec3::zeros() {
                    Vec3::x()
                } else {
                    away
                },
                lift: Some(0.9),
                launches: true,
                hitstop: 0.06,
                shake: 0.6,
                attack: Some(attack),
                ..Default::default()
            },
        );
    }
    if ground.is_some() {
        let (position, rotation) = recovery_pose(scene, &pose, rest, Vec3::zeros());
        stand(scene, tank, position, rotation);
    }
    let _ = scene.write_component::<ComponentKnockout, _>(tank, |k| {
        k.shake = k.shake.max(0.5);
    });
    let at = vec3(center.x, ground.unwrap_or(center.y) + 0.2, center.z);
    super::breakable::blast(scene, at, gadgets.slam_radius, gadgets.slam_damage * share);
    burst(scene, at, gadgets.slam_radius);
}

// The wall.

/// PROTOTYPE (#610). A wall that stands for a while and stops tanks and
/// shots.
#[component(uuid = "0b9e6d2a-7a41-4f0f-b1c8-93d5e0a7f426", hooks(Update))]
#[derive(Clone, Copy, Default)]
#[reflect_attr(name = "Raised Wall (prototype)")]
#[serde(default)]
pub struct ComponentRaisedWall {
    /// Seconds it stands for.
    pub life: f32,
    /// Seconds since it rose.
    pub age: f32,
}

/// Raises a wall across the way from `tank` to `aim`, at the nearest spot to
/// it with ground and without a tank in the way.
pub(crate) fn raise_wall(
    scene: &mut Scene,
    tank: GameObject,
    gadgets: &ComponentTankGadgets,
    aim: Vec3,
) -> Option<GameObject> {
    let from = scene.world_transform(tank).position;
    let way = way_to(scene, tank, aim);
    let wanted = (aim - from).xz().magnitude().clamp(3.0, gadgets.wall_range);
    let side = vec3(way.z, 0.0, -way.x);
    let tanks: Vec<_> = tanks_in_play(scene)
        .into_iter()
        .map(|tank| scene.world_transform(tank).position)
        .collect();
    let spot = [0.0, 1.0, -1.0, 2.0, -2.0, 3.0, -3.0]
        .into_iter()
        .map(|further| wanted + further)
        .filter(|distance| *distance >= 2.5)
        .find_map(|distance| {
            let mut spot = from + way * distance;
            spot.y = floor(scene, spot, from.y)?;
            let clear = tanks.iter().all(|tank| {
                let offset = tank - spot;
                offset.dot(&way).abs() > WALL_DEPTH * 0.5 + WALL_CLEARANCE
                    || offset.dot(&side).abs() > gadgets.wall_length * 0.5 + WALL_CLEARANCE
            });
            clear.then_some(spot)
        })?;
    let yaw = UnitQuaternion::from_euler_angles(0.0, way.x.atan2(way.z), 0.0);
    let half = vec3(gadgets.wall_length, WALL_HEIGHT, WALL_DEPTH) * 0.5;
    let wall = spawn(scene, "Raised Wall", spot + Vec3::y() * half.y, yaw);
    for (name, offset, size, material) in [
        ("Body", Vec3::zeros(), half * 2.0, METAL_MATERIAL),
        (
            "Band",
            vec3(0.0, half.y * 0.55, 0.0),
            vec3(half.x * 2.05, 0.3, WALL_DEPTH * 1.1),
            YELLOW_MATERIAL,
        ),
    ] {
        cube(scene, wall, name, offset, size, material);
    }
    scene.add_component(
        wall,
        ComponentRigidBody {
            ty: RigidBodyType::Fixed,
            gravity_scale: 0.0,
            can_sleep: false,
            ..Default::default()
        },
    );
    scene.add_component(
        wall,
        ComponentCollider {
            shape: ColliderShape::Cuboid { half_extents: half },
            ..Default::default()
        },
    );
    scene.add_component(
        wall,
        ComponentRaisedWall {
            life: gadgets.wall_life,
            age: 0.0,
        },
    );
    crate::combat_vfx::spawn_impact(scene, spot + Vec3::y() * 0.3, false);
    Some(wall)
}

impl ComponentUpdate for ComponentRaisedWall {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        if crate::game_state::combat_paused(scene) {
            return;
        }
        let dt = resources.time.delta_time().max(0.0);
        let Some(wall) = this.write(scene, |wall| {
            wall.age += dt;
            *wall
        }) else {
            return;
        };
        if wall.age >= wall.life {
            scene.delete(game_object);
            return;
        }
        // Its look rises out of the ground and sinks back; what it blocks
        // stays put.
        let up = (wall.age.min(wall.life - wall.age) / WALL_RISE).clamp(0.0, 1.0);
        let sunk = Vec3::y() * (-(1.0 - up) * WALL_HEIGHT);
        let pose = scene.world_transform(game_object);
        let parts: Vec<_> = scene.children(game_object).collect();
        for part in parts {
            let rest = if scene.name(part) == "Band" {
                Vec3::y() * (WALL_HEIGHT * 0.5 * 0.55)
            } else {
                Vec3::zeros()
            };
            place(scene, part, pose.position + rest + sunk, pose.rotation);
        }
    }
}

// The tether.

/// PROTOTYPE (#610). A line between two tanks that keeps them close: when
/// one is launched, the other goes with it.
#[component(uuid = "8d5c3e71-2b96-4a1d-9f0a-c46e7b1a5d03", hooks(Update))]
#[derive(Clone, Copy, Default)]
#[reflect_attr(name = "Tether (prototype)")]
#[serde(default)]
pub struct ComponentTether {
    pub a: GameObjectRef,
    pub b: GameObjectRef,
    /// How far apart they can get, in metres.
    pub length: f32,
    /// Seconds left.
    pub life: f32,
}

/// Ties the enemy of `tank` nearest `aim` to the enemy nearest that one.
/// None without two in reach.
pub(crate) fn tie(
    scene: &mut Scene,
    tank: GameObject,
    gadgets: &ComponentTankGadgets,
    aim: Vec3,
) -> Option<GameObject> {
    let enemies = seen_enemies_of(scene, tank);
    let nearest = |to: Vec3, within: (Vec3, f32), but: Option<GameObject>| {
        enemies
            .iter()
            .copied()
            .filter(|&enemy| Some(enemy) != but)
            .map(|enemy| (enemy, scene.world_transform(enemy).position))
            .filter(|(_, at)| (at - within.0).xz().magnitude() <= within.1)
            .min_by(|a, b| {
                let far = |at: Vec3| (at - to).xz().magnitude();
                far(a.1).total_cmp(&far(b.1))
            })
    };
    let from = scene.world_transform(tank).position;
    let (a, at) = nearest(aim, (from, gadgets.tether_range), None)?;
    let (b, _) = nearest(at, (at, gadgets.tether_range), Some(a))?;
    let tether = spawn(scene, "Tether", at, UnitQuaternion::identity());
    scene.add_component(
        tether,
        ComponentTether {
            a: GameObjectRef::new(scene.uuid(a)),
            b: GameObjectRef::new(scene.uuid(b)),
            length: gadgets.tether_length,
            life: gadgets.tether_life,
        },
    );
    Some(tether)
}

impl ComponentUpdate for ComponentTether {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        if crate::game_state::combat_paused(scene) {
            return;
        }
        let dt = resources.time.delta_time().max(0.0);
        let Some(tether) = this.write(scene, |tether| {
            tether.life -= dt;
            *tether
        }) else {
            return;
        };
        let ends = tether.a.game_object(scene).zip(tether.b.game_object(scene));
        let Some((a, b)) =
            ends.filter(|&(a, b)| tether.life > 0.0 && !is_out(scene, a) && !is_out(scene, b))
        else {
            scene.delete(game_object);
            return;
        };
        let (at_a, at_b) = (hull_center(scene, a), hull_center(scene, b));
        let stretch = (at_b - at_a).magnitude() - tether.length;
        if stretch <= 0.0 {
            return;
        }
        let along = (at_b - at_a).normalize();
        let falling = |tank| is_tumbling(scene, tank).then(|| body_velocity(scene, tank));
        let (falling_a, falling_b) = (falling(a), falling(b));
        for (tank, towards, other) in [(a, along, falling_b), (b, -along, falling_a)] {
            if is_held(scene, tank) {
                continue;
            }
            // Harder the further it is stretched.
            let pull = towards * (stretch * 40.0).min(70.0) * dt;
            if is_tumbling(scene, tank) {
                push_body(scene, tank, pull);
            } else if is_upright(scene, tank) {
                match other {
                    // Dragged off its tracks after the one that flies.
                    Some(velocity) if velocity.dot(&towards) > 4.0 => {
                        let flat = vec3(velocity.x, 0.0, velocity.z) * 0.9;
                        let up = Vec3::y() * (velocity.y * 0.6).max(5.0);
                        knock_down(scene, tank, flat + up, 5.0);
                    }
                    _ => {
                        let _ = scene.write_component::<ComponentKnockout, _>(tank, |k| {
                            let most = k.knockback.magnitude().max(12.0);
                            let flat = vec3(pull.x, 0.0, pull.z);
                            k.knockback = (k.knockback + flat).cap_magnitude(most);
                        });
                    }
                }
            }
        }
    }
}

/// Takes every orb, bomb, pad, wall and tether away.
pub(crate) fn clear(scene: &mut Scene) {
    let all: Vec<_> = scene
        .objects_with::<ComponentGadgetShot>()
        .chain(scene.objects_with::<ComponentStickyBomb>())
        .chain(scene.objects_with::<ComponentBouncePad>())
        .chain(scene.objects_with::<ComponentRaisedWall>())
        .chain(scene.objects_with::<ComponentTether>())
        .collect();
    for object in all {
        scene.delete(object);
    }
}

#[cfg(test)]
mod tests;
