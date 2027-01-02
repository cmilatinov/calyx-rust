//! PROTOTYPE (#610): the tanks' guns. The rifle and the machine gun are
//! always at hand; the rail gun and the rocket launcher are picked up
//! mid-map ([`super::pickups`]) and are gone once their shots are. Every hit
//! goes to the target's knockout meter ([`super::strike`]).

use super::breakable::{self, Blow};
use super::logic::Evade;
use super::powerups;
use super::tally::{Attack, Cause};
use super::{
    are_enemies, enemies_of, evade, flash, perfect_dodge, strike, ComponentKnockout, FlashKind, Hit,
};
use crate::combat_sounds::{self, CombatSound};
use crate::combat_vfx::{shell_visual, spawn_impact, spawn_shot};
use crate::projectile::first_obstacle;
use crate::tank::ComponentTankController;
use crate::vision::flatten_xz;
use calyx_engine::component::{
    component, ComponentEventContext, ComponentID, ComponentUpdate, HookTarget,
};
use calyx_engine::input::Input;
use calyx_engine::math::Transform;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, GameObjectRef, Scene};
use calyx_engine::utils::TypeUuid;
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec3, Vec3};
use serde::{Deserialize, Serialize};

/// The input actions that choose each gun, in [`Gun::ALL`]'s order.
pub const GUN_ACTIONS: [&str; 4] = ["gun_rifle", "gun_machine", "gun_rail", "gun_rocket"];
/// The radius a tank is hit within, around its hull's centre, in metres.
const TANK_HIT_RADIUS: f32 = 1.3;
/// How far above or below a round a tumbling tank is still hit, in metres:
/// seen from above, height cannot be aimed.
const HIT_HEIGHT: f32 = 3.2;

/// One of the prototype's guns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, TypeUuid, Serialize, Deserialize, Reflect)]
#[uuid = "8f2c7a14-52f3-4a5e-9d0b-6b1c1f0a7e21"]
pub enum Gun {
    #[default]
    Rifle,
    MachineGun,
    RailGun,
    RocketLauncher,
}

impl Gun {
    pub const ALL: [Self; 4] = [
        Self::Rifle,
        Self::MachineGun,
        Self::RailGun,
        Self::RocketLauncher,
    ];

    fn index(self) -> usize {
        self as usize
    }

    /// Whether a tank only has it after driving over a pickup.
    pub fn is_pickup(self) -> bool {
        matches!(self, Self::RailGun | Self::RocketLauncher)
    }
}

/// How one gun shoots.
#[derive(Clone, Copy, Debug, PartialEq, TypeUuid, Serialize, Deserialize, Reflect)]
#[uuid = "c5e0a9de-0a0c-4d0a-8f43-2a8c0e5b9f77"]
#[reflect(Default)]
#[serde(default)]
pub struct GunTuning {
    /// Shots before a reload.
    pub magazine: u32,
    /// Seconds between shots.
    pub interval: f32,
    /// Seconds a reload takes.
    pub reload: f32,
    /// Seconds from the trigger to the shot, with the barrel's line showing.
    pub charge: f32,
    /// Percent a hit adds to the meter.
    pub damage: f32,
    /// A hit's knockback at 0%, in metres per second.
    pub knockback: f32,
    /// How fast the round flies, in metres per second; 0 hits at once, and
    /// pierces every tank in line.
    pub speed: f32,
    /// How far it reaches, in metres.
    pub range: f32,
    /// The round's radius, in metres.
    pub radius: f32,
    /// How far a shot strays to either side, in degrees.
    pub spread: f32,
    /// The radius of its blast, in metres; 0 for none. A round with a blast
    /// goes off at the aimed point.
    pub blast: f32,
    /// Knockback of the blast on whoever fired it, at 0%.
    pub self_knockback: f32,
    /// Percent the blast adds to the meter of whoever fired it.
    pub self_damage: f32,
    /// How hard firing shoves the tank back, in metres per second.
    pub recoil: f32,
}

impl Default for GunTuning {
    fn default() -> Self {
        Self {
            magazine: 8,
            interval: 0.26,
            reload: 1.2,
            charge: 0.0,
            damage: 6.0,
            knockback: 3.0,
            speed: 34.0,
            range: 34.0,
            radius: 0.18,
            spread: 0.0,
            blast: 0.0,
            self_knockback: 0.0,
            self_damage: 0.0,
            recoil: 0.0,
        }
    }
}

/// What a tank holds of one gun.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GunLoad {
    /// Shots in the magazine.
    pub ammo: u32,
    /// Seconds left of the reload.
    pub reload: f32,
    /// Shots left in all, the magazine's included, for a picked-up gun.
    pub total: Option<u32>,
}

impl GunLoad {
    /// A full magazine out of `total` shots, or out of endless ones.
    pub fn full(magazine: u32, total: Option<u32>) -> Self {
        Self {
            ammo: total.map_or(magazine, |total| total.min(magazine)),
            reload: 0.0,
            total,
        }
    }

    /// Whether the tank has the gun at all.
    pub fn is_held(&self) -> bool {
        self.total != Some(0)
    }

    pub fn tick(&mut self, dt: f32, magazine: u32) {
        if self.reload > 0.0 {
            self.reload = (self.reload - dt.max(0.0)).max(0.0);
            if self.reload <= 0.0 {
                *self = Self::full(magazine, self.total);
            }
        }
    }

    pub fn can_fire(&self) -> bool {
        self.ammo > 0 && self.reload <= 0.0
    }

    /// Takes one shot out, starting a `reload` when the magazine is empty
    /// and there are shots to fill it with.
    pub fn spend(&mut self, reload: f32) {
        self.ammo = self.ammo.saturating_sub(1);
        self.total = self.total.map(|total| total.saturating_sub(1));
        if self.ammo == 0 && self.is_held() {
            self.reload = reload.max(f32::EPSILON);
        }
    }
}

/// PROTOTYPE (#610). A tank's guns and their tuning.
#[component(uuid = "d8a35c0e-7f51-4b52-8f2e-3f3b6a4c1d90", hooks(Update))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Guns (prototype)")]
#[serde(default)]
pub struct ComponentTankGuns {
    pub rifle: GunTuning,
    pub machine_gun: GunTuning,
    pub rail_gun: GunTuning,
    pub rocket_launcher: GunTuning,

    #[serde(skip)]
    #[reflect_skip]
    pub(crate) state: GunState,
}

/// The runtime state of a tank's guns.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct GunState {
    pub current: Gun,
    /// None until the first update loads the guns.
    pub loads: Option<[GunLoad; 4]>,
    pub cooldown: f32,
    /// Seconds into the shot being charged.
    pub charging: Option<f32>,
    /// Shots fired, which scatters the next.
    pub shots: u32,
}

impl Default for ComponentTankGuns {
    fn default() -> Self {
        Self {
            rifle: GunTuning::default(),
            machine_gun: GunTuning {
                magazine: 45,
                interval: 0.08,
                reload: 1.8,
                damage: 1.6,
                knockback: 1.1,
                speed: 38.0,
                range: 24.0,
                radius: 0.1,
                spread: 4.0,
                ..Default::default()
            },
            rail_gun: GunTuning {
                magazine: 1,
                interval: 0.3,
                reload: 1.8,
                charge: 0.4,
                damage: 38.0,
                knockback: 16.0,
                speed: 0.0,
                range: 60.0,
                radius: 0.35,
                recoil: 6.0,
                ..Default::default()
            },
            rocket_launcher: GunTuning {
                magazine: 1,
                interval: 0.3,
                reload: 3.0,
                damage: 22.0,
                knockback: 14.0,
                speed: 22.0,
                range: 40.0,
                radius: 0.35,
                blast: 6.5,
                self_knockback: 13.0,
                self_damage: 5.0,
                recoil: 2.0,
                ..Default::default()
            },
            state: GunState::default(),
        }
    }
}

impl ComponentTankGuns {
    pub(crate) fn tuning(&self, gun: Gun) -> &GunTuning {
        match gun {
            Gun::Rifle => &self.rifle,
            Gun::MachineGun => &self.machine_gun,
            Gun::RailGun => &self.rail_gun,
            Gun::RocketLauncher => &self.rocket_launcher,
        }
    }

    fn fresh_loads(&self) -> [GunLoad; 4] {
        Gun::ALL.map(|gun| {
            let total = gun.is_pickup().then_some(0);
            GunLoad::full(self.tuning(gun).magazine, total)
        })
    }

    pub(crate) fn load(&self, gun: Gun) -> GunLoad {
        self.state.loads.unwrap_or_else(|| self.fresh_loads())[gun.index()]
    }

    fn set_load(&mut self, gun: Gun, load: GunLoad) {
        let mut loads = self.state.loads.unwrap_or_else(|| self.fresh_loads());
        loads[gun.index()] = load;
        self.state.loads = Some(loads);
    }

    /// Takes `gun` out, if the tank has it; a shot being charged is dropped.
    pub(crate) fn choose(&mut self, gun: Gun) {
        if self.state.current != gun && self.load(gun).is_held() {
            self.state.current = gun;
            self.state.charging = None;
        }
    }

    /// Picks `gun` up with `shots` shots and takes it out.
    pub(crate) fn grant(&mut self, gun: Gun, shots: u32) {
        let magazine = self.tuning(gun).magazine;
        self.set_load(gun, GunLoad::full(magazine, Some(shots)));
        self.choose(gun);
    }

    /// Back to the starting guns, both full.
    pub(crate) fn reset(&mut self) {
        self.state = GunState::default();
    }

    /// Fills the gun in hand and ends its reload; a picked-up gun gets no
    /// more shots than it has left.
    pub(crate) fn refill(&mut self) {
        let gun = self.state.current;
        let total = self.load(gun).total;
        self.set_load(gun, GunLoad::full(self.tuning(gun).magazine, total));
        self.state.cooldown = 0.0;
    }

    /// Counts the clocks on by `dt`, which runs faster than time does with
    /// Rapid fire, and puts an empty picked-up gun away.
    pub(crate) fn tick(&mut self, dt: f32) {
        // What a frame overshoots comes off the next wait. Otherwise waits of
        // a few frames would round up, and Rapid fire would not halve them.
        self.state.cooldown = (self.state.cooldown - dt).max(-dt);
        for gun in Gun::ALL {
            let mut load = self.load(gun);
            load.tick(dt, self.tuning(gun).magazine);
            self.set_load(gun, load);
        }
        if !self.load(self.state.current).is_held() {
            self.state.current = Gun::Rifle;
            self.state.charging = None;
        }
    }

    /// Whether the trigger, `held` or not, lets a shot off this frame: at
    /// once, or once the gun has charged, which it does to the end.
    pub(crate) fn pull(&mut self, held: bool, dt: f32) -> bool {
        let gun = self.state.current;
        let tuning = *self.tuning(gun);
        let mut load = self.load(gun);
        if let Some(charged) = self.state.charging {
            let charged = charged + dt;
            if charged < tuning.charge {
                self.state.charging = Some(charged);
                return false;
            }
        } else if !held || self.state.cooldown > 0.0 || !load.can_fire() {
            return false;
        } else if tuning.charge > 0.0 {
            self.state.charging = Some(0.0);
            return false;
        }
        self.state.charging = None;
        self.state.cooldown = self.state.cooldown.min(0.0) + tuning.interval;
        self.state.shots = self.state.shots.wrapping_add(1);
        load.spend(tuning.reload);
        self.set_load(gun, load);
        true
    }
}

impl ComponentUpdate for ComponentTankGuns {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        input: &Input,
    ) {
        let dt = resources.time.delta_time().max(0.0);
        let chosen = super::is_player(scene, game_object)
            .then(|| {
                Gun::ALL
                    .into_iter()
                    .zip(GUN_ACTIONS)
                    .find(|(_, action)| input.action(action).just_pressed())
                    .map(|(gun, _)| gun)
            })
            .flatten();
        let upright = scene
            .read_component::<ComponentKnockout, _, _>(game_object, |knockout| {
                knockout.state().is_upright()
            })
            .unwrap_or(true);
        let rate = powerups::fire_rate(scene, game_object);
        let _ = this.write(scene, |guns| {
            guns.tick(dt * rate);
            if let Some(gun) = chosen {
                guns.choose(gun);
            }
            if !upright {
                guns.state.charging = None;
            }
        });
    }
}

/// Pseudo-random in -1..1 from `seed`, the same for the same seed.
pub(crate) fn scatter(seed: u32) -> f32 {
    let x = seed.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
    let x = (x ^ (x >> 15)).wrapping_mul(0x85eb_ca6b);
    ((x ^ (x >> 13)) & 0xffff) as f32 / 32767.5 - 1.0
}

/// Where `tank`'s gun fires from and the level direction it points in.
pub(crate) fn muzzle(scene: &Scene, tank: GameObject) -> Option<(Vec3, Vec3)> {
    let (barrel, offset) = scene
        .read_component::<ComponentTankController, _, _>(tank, |controller| {
            (controller.barrel, controller.muzzle_offset)
        })?;
    let barrel = scene.world_transform(barrel.game_object(scene)?);
    let heading = flatten_xz(barrel.forward());
    (heading != Vec3::zeros()).then(|| (barrel.position + heading * offset, heading))
}

/// Fires `tank`'s gun while the trigger is `held`, at `aim`. Returns false,
/// doing nothing, for a tank without the prototype's guns: it fires its
/// cannon as before.
pub fn fire(scene: &mut Scene, tank: GameObject, held: bool, aim: Option<Vec3>, dt: f32) -> bool {
    let Some((shot, gun, tuning, seed)) =
        scene.write_component::<ComponentTankGuns, _>(tank, |guns| {
            let gun = guns.state.current;
            let shot = guns.pull(held, dt);
            (shot, gun, *guns.tuning(gun), guns.state.shots)
        })
    else {
        return false;
    };
    if !shot {
        return true;
    }
    let Some((from, heading)) = muzzle(scene, tank) else {
        return true;
    };
    crate::brush::reveal_shooter(scene, tank);
    let stray = (tuning.spread * scatter(seed)).to_radians();
    let direction = UnitQuaternion::from_euler_angles(0.0, stray, 0.0) * heading;
    if tuning.recoil > 0.0 {
        let _ = scene.write_component::<ComponentKnockout, _>(tank, |knockout| {
            knockout.knockback -= heading * tuning.recoil;
            knockout.shake = knockout.shake.max(tuning.recoil * 0.04);
        });
    }
    if tuning.speed <= 0.0 {
        combat_sounds::note(scene, CombatSound::RailShot, from);
        rail(scene, tank, from, direction, &tuning, false);
        return true;
    }
    // A round with a blast goes off where the tank aims.
    let reach = aim
        .filter(|_| tuning.blast > 0.0)
        .map_or(tuning.range, |aim| {
            (aim - from).dot(&direction).clamp(0.3, tuning.range)
        });
    spawn_gun_round(scene, tank, gun, tuning, from, direction, reach);
    true
}

/// PROTOTYPE (#610). A round of a prototype gun in flight.
#[component(uuid = "1f5f9a0b-24c2-4d5f-8a4c-5ad4e2e7c0b3", hooks(Update))]
#[derive(Clone)]
#[reflect_attr(name = "Gun Round (prototype)")]
#[serde(default)]
pub struct ComponentGunRound {
    pub gun: Gun,
    /// Whoever fired it, or dodged it back.
    pub owner: GameObjectRef,
    pub direction: Vec3,
    /// How far it still flies, in metres.
    pub reach: f32,
    pub tuning: GunTuning,
    /// Whether a perfect dodge sent it back.
    #[serde(skip)]
    #[reflect_skip]
    returned: bool,
    /// Tanks that dodged it: it never hits them any more.
    #[serde(skip)]
    #[reflect_skip]
    dodged: Vec<GameObject>,
}

impl Default for ComponentGunRound {
    fn default() -> Self {
        Self {
            gun: Gun::Rifle,
            owner: Default::default(),
            direction: Vec3::z(),
            reach: 0.0,
            tuning: GunTuning::default(),
            returned: false,
            dodged: Vec::new(),
        }
    }
}

impl ComponentUpdate for ComponentGunRound {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext { scene, .. }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        advance_round(scene, this.game_object(), resources.time.delta_time());
    }
}

fn facing(direction: Vec3) -> UnitQuaternion<f32> {
    UnitQuaternion::from_euler_angles(0.0, direction.x.atan2(direction.z), 0.0)
}

pub(crate) fn spawn_gun_round(
    scene: &mut Scene,
    owner: GameObject,
    gun: Gun,
    tuning: GunTuning,
    from: Vec3,
    direction: Vec3,
    reach: f32,
) -> GameObject {
    let object = scene.create(
        Some(ComponentID {
            name: "Gun Round".into(),
            ..Default::default()
        }),
        None,
    );
    let rotation = facing(direction);
    scene.set_world_transform(
        object,
        Transform::from_components(from, rotation, vec3(1.0, 1.0, 1.0)).matrix(),
    );
    scene.add_component(
        object,
        ComponentGunRound {
            gun,
            owner: GameObjectRef::new(scene.uuid(owner)),
            direction,
            reach,
            tuning,
            returned: false,
            dodged: Vec::new(),
        },
    );
    // Each gun's round has its own shape: a slug and tail, a short streak,
    // a fat rocket.
    let parts: &[(f32, f32, f32)] = match gun {
        Gun::MachineGun => &[(0.0, 0.07, 0.5)],
        Gun::RocketLauncher => &[(0.2, 0.42, 0.75), (-0.7, 0.26, 0.6)],
        Gun::Rifle | Gun::RailGun => &[(0.0, 0.22, 0.22), (-0.9, 0.1, 0.9)],
    };
    for &(along, width, length) in parts {
        let part = scene.create(
            Some(ComponentID {
                name: "Round".into(),
                ..Default::default()
            }),
            Some(object),
        );
        scene.set_transform(
            part,
            &Transform::from_components(
                vec3(0.0, 0.0, along),
                UnitQuaternion::identity(),
                vec3(width, width, length),
            )
            .matrix(),
        );
        scene.add_component(part, shell_visual());
    }
    // The machine gun's stream would drown the view in smoke.
    let mut spawned = vec![object];
    if gun != Gun::MachineGun {
        let flight = reach / tuning.speed.max(1.0);
        spawned.extend(spawn_shot(scene, object, from, rotation, flight));
    }
    // An unseen shooter's round and muzzle effects never flash into view.
    crate::vision::refresh(scene, &spawned);
    object
}

/// When the flat path from `start` to `end` first comes within `radius` of
/// the hull centre `center`, as a share of the path.
pub(crate) fn path_hit(start: Vec3, end: Vec3, center: Vec3, radius: f32) -> Option<f32> {
    if (center.y - start.y).abs() > HIT_HEIGHT {
        return None;
    }
    let flat = |v: Vec3| vec3(v.x, 0.0, v.z);
    crate::projectile::segment_sphere_entry(flat(start), flat(end), flat(center), radius)
}

/// The enemies of `owner` on the path from `start` to `end`, nearest first.
fn tanks_in_path(
    scene: &Scene,
    owner: GameObject,
    start: Vec3,
    end: Vec3,
    radius: f32,
) -> Vec<(GameObject, f32)> {
    let mut hits: Vec<_> = enemies_of(scene, owner)
        .into_iter()
        .filter_map(|tank| {
            path_hit(
                start,
                end,
                super::hit_center(scene, tank),
                radius + TANK_HIT_RADIUS,
            )
            .map(|time| (tank, time))
        })
        .collect();
    hits.sort_by(|a, b| a.1.total_cmp(&b.1));
    hits
}

fn gun_hit(tuning: &GunTuning, direction: Vec3, attack: Attack) -> Hit {
    Hit {
        attack: Some(attack),
        damage: tuning.damage,
        knockback: tuning.knockback,
        direction,
        shake: (tuning.knockback * 0.03).min(0.5),
        hitstop: if tuning.knockback >= 10.0 { 0.05 } else { 0.0 },
        ..Default::default()
    }
}

pub(crate) fn advance_round(scene: &mut Scene, object: GameObject, dt: f32) {
    let Some(mut round) =
        scene.read_component::<ComponentGunRound, _, _>(object, ComponentGunRound::clone)
    else {
        return;
    };
    let Some(owner) = round.owner.game_object(scene) else {
        scene.delete(object);
        return;
    };
    let mut transform = scene.world_transform(object);
    let start = transform.position;
    // A gravity well bends an enemy's rounds towards it.
    round.direction = super::well::bend(scene, owner, start, round.direction, dt);
    let step = (round.tuning.speed * dt.max(0.0)).min(round.reach);
    let end = start + round.direction * step;
    let wall = first_obstacle(scene, start, end, round.tuning.radius);
    let stop = wall.map_or(1.0, |(time, _)| time);
    for (tank, time) in tanks_in_path(scene, owner, start, end, round.tuning.radius) {
        if time > stop || round.dodged.contains(&tank) {
            continue;
        }
        let point = start + (end - start) * time;
        let attack = Attack {
            perfect: round.returned,
            ..Attack::new(scene, owner, Cause::Gun(round.gun))
        };
        match evade(scene, tank) {
            Evade::Hit => {
                if round.tuning.blast > 0.0 {
                    explode(scene, attack, owner, point, &round.tuning);
                } else {
                    strike(scene, tank, gun_hit(&round.tuning, round.direction, attack));
                    if round.gun == Gun::Rifle || scatter(object_seed(point)) > 0.2 {
                        spawn_impact(scene, point, true);
                    }
                }
                scene.delete(object);
                return;
            }
            Evade::Pass => round.dodged.push(tank),
            Evade::Perfect => {
                // Straight back at whoever fired it, the dodger's own now.
                let back = scene.world_transform(owner).position - point;
                round.direction = match flatten_xz(back) {
                    zero if zero == Vec3::zeros() => -round.direction,
                    back => back,
                };
                round.reach = if round.tuning.blast > 0.0 {
                    back.xz().magnitude()
                } else {
                    round.tuning.range
                };
                round.owner = GameObjectRef::new(scene.uuid(tank));
                round.dodged.clear();
                round.returned = true;
                perfect_dodge(scene, tank, point);
                transform.position = point;
                transform.rotation = facing(round.direction);
                scene.set_world_transform(object, transform.matrix());
                let _ = scene.write_component::<ComponentGunRound, _>(object, |r| *r = round);
                return;
            }
        }
    }
    round.reach -= step;
    if wall.is_some() || round.reach <= 1e-3 {
        let point = start + (end - start) * stop;
        if round.tuning.blast > 0.0 {
            let attack = Attack {
                perfect: round.returned,
                ..Attack::new(scene, owner, Cause::Gun(round.gun))
            };
            explode(scene, attack, owner, point, &round.tuning);
        } else if let Some((_, solid)) = wall {
            if round.gun == Gun::Rifle || scatter(object_seed(point)) > 0.4 {
                spawn_impact(scene, point, false);
            }
            let blow = Blow {
                damage: round.tuning.damage,
                point,
                direction: round.direction,
            };
            breakable::hit(scene, solid, blow);
        }
        scene.delete(object);
        return;
    }
    transform.position = end;
    transform.rotation = facing(round.direction);
    scene.set_world_transform(object, transform.matrix());
    let _ = scene.write_component::<ComponentGunRound, _>(object, |r| *r = round);
}

fn object_seed(point: Vec3) -> u32 {
    point.x.to_bits() ^ point.z.to_bits().rotate_left(7)
}

/// A rocket's blast at `point`: every enemy of `owner` in it is knocked out
/// from its centre, half as hard at its edge, and so is `owner`, which is
/// how a rocket jump works. It damages the props in it too.
pub(crate) fn explode(
    scene: &mut Scene,
    attack: Attack,
    owner: GameObject,
    point: Vec3,
    tuning: &GunTuning,
) {
    let tanks: Vec<_> = scene.objects_with::<ComponentKnockout>().collect();
    for tank in tanks {
        let own = tank == owner;
        if !own && !are_enemies(scene, owner, tank) {
            continue;
        }
        let offset = super::hull_center(scene, tank) - point;
        let distance = offset.xz().magnitude();
        if distance > tuning.blast || offset.y.abs() > tuning.blast {
            continue;
        }
        if !own && evade(scene, tank) != Evade::Hit {
            continue;
        }
        let share = 1.0 - 0.5 * distance / tuning.blast;
        let mut direction = flatten_xz(offset);
        if direction == Vec3::zeros() {
            direction = flatten_xz(scene.world_transform(tank).forward());
        }
        let hit = Hit {
            direction,
            lift: Some(0.7),
            shake: 0.6 * share,
            ..gun_hit(tuning, direction, attack)
        };
        let hit = if own {
            Hit {
                damage: tuning.self_damage,
                knockback: tuning.self_knockback * share,
                launches: true,
                hitstop: 0.0,
                ..hit
            }
        } else {
            Hit {
                damage: hit.damage * share,
                knockback: hit.knockback * share,
                ..hit
            }
        };
        strike(scene, tank, hit);
    }
    breakable::blast(scene, point, tuning.blast, tuning.damage);
    flash(scene, FlashKind::Blast, point, point, tuning.blast, 0.45);
    let ring = tuning.blast * 0.45;
    for i in 0..6 {
        let angle = i as f32 / 6.0 * std::f32::consts::TAU;
        let offset = vec3(angle.cos() * ring, 0.3, angle.sin() * ring);
        spawn_impact(scene, point + offset, i % 2 == 0);
    }
    spawn_impact(scene, point, true);
}

/// A rail shot: it hits at once and pierces every enemy up to the first
/// wall. A perfect dodge stops it at the dodger and sends the same beam back
/// at the shooter, once; the charge before the shot, with its line showing,
/// is what a dodger times.
fn rail(
    scene: &mut Scene,
    shooter: GameObject,
    from: Vec3,
    direction: Vec3,
    tuning: &GunTuning,
    returned: bool,
) {
    let full = from + direction * tuning.range;
    let wall = first_obstacle(scene, from, full, tuning.radius * 0.5);
    let mut end = from + direction * tuning.range * wall.map_or(1.0, |(time, _)| time);
    let mut back = None;
    for (tank, time) in tanks_in_path(scene, shooter, from, end, tuning.radius) {
        let point = from + (end - from) * time;
        match evade(scene, tank) {
            Evade::Perfect if !returned => {
                back = Some((tank, point));
                break;
            }
            Evade::Perfect | Evade::Pass => {}
            Evade::Hit => {
                let attack = Attack {
                    perfect: returned,
                    ..Attack::new(scene, shooter, Cause::Gun(Gun::RailGun))
                };
                strike(scene, tank, gun_hit(tuning, direction, attack));
                spawn_impact(scene, point, true);
                spawn_impact(scene, point + direction * 1.5, true);
            }
        }
    }
    if let Some((_, point)) = back {
        end = point;
    } else if let Some((_, solid)) = wall {
        spawn_impact(scene, end, false);
        let blow = Blow {
            damage: tuning.damage,
            point: end,
            direction,
        };
        breakable::hit(scene, solid, blow);
    }
    flash(scene, FlashKind::Beam, from, end, tuning.radius, 0.4);
    if let Some((dodger, point)) = back {
        perfect_dodge(scene, dodger, point);
        let mut direction = flatten_xz(super::hull_center(scene, shooter) - point);
        if direction == Vec3::zeros() {
            direction = -flatten_xz(end - from);
        }
        rail(scene, dodger, point, direction, tuning, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_magazine_empties_reloads_and_waits_between_shots() {
        let mut guns = ComponentTankGuns::default();
        let shots = guns.rifle.magazine;
        let mut fired = 0;
        for _ in 0..shots {
            fired += u32::from(guns.pull(true, 0.01));
            assert!(!guns.pull(true, 0.01), "the interval has to pass");
            guns.tick(guns.rifle.interval);
        }
        assert_eq!(fired, shots);
        assert!(!guns.pull(true, 0.01), "empty");
        guns.tick(guns.rifle.reload);
        assert_eq!(guns.load(Gun::Rifle).ammo, shots);
        assert!(guns.pull(true, 0.01));
    }

    #[test]
    fn the_rail_gun_charges_to_the_end_once_the_trigger_is_pulled() {
        let mut guns = ComponentTankGuns::default();
        guns.grant(Gun::RailGun, 4);
        assert!(!guns.pull(true, 0.1));
        assert!(!guns.pull(false, 0.3));
        assert!(guns.pull(false, 0.15), "let go, and still shot");
        assert!(guns.load(Gun::RailGun).reload > 0.0);
        // Changing guns drops a charge.
        guns.reset();
        guns.grant(Gun::RailGun, 4);
        guns.pull(true, 0.1);
        guns.choose(Gun::Rifle);
        assert!(guns.pull(true, 0.0), "the rifle does not charge");
    }

    #[test]
    fn a_refill_ends_a_reload_and_fills_only_the_gun_in_hand() {
        let mut guns = ComponentTankGuns::default();
        assert!(guns.pull(true, 0.01));
        guns.grant(Gun::RocketLauncher, 2);
        guns.tick(1.0);
        assert!(guns.pull(true, 0.01));
        assert!(guns.load(Gun::RocketLauncher).reload > 0.0);
        guns.refill();
        assert!(guns.pull(true, 0.01), "loaded again at once");
        assert_eq!(guns.load(Gun::Rifle).ammo, guns.rifle.magazine - 1);
        // Both shots it was picked up with are gone, refilled or not.
        guns.refill();
        guns.tick(9.0);
        assert!(!guns.load(Gun::RocketLauncher).is_held());
        assert_eq!(guns.state.current, Gun::Rifle);
    }

    #[test]
    fn picked_up_guns_are_held_only_while_they_have_shots() {
        let mut guns = ComponentTankGuns::default();
        guns.choose(Gun::RailGun);
        assert_eq!(guns.state.current, Gun::Rifle, "it has none yet");
        guns.grant(Gun::RailGun, 1);
        assert_eq!(guns.state.current, Gun::RailGun);
        assert!(!guns.pull(true, 0.1));
        assert!(guns.pull(true, 0.5));
        guns.tick(0.1);
        assert_eq!(guns.state.current, Gun::Rifle);
        // A knockout takes it away.
        guns.grant(Gun::RailGun, 4);
        guns.reset();
        assert!(!guns.load(Gun::RailGun).is_held());
    }

    #[test]
    fn a_round_hits_whatever_height_a_tumbling_tank_is_near() {
        let (start, end) = (vec3(0.0, 1.0, 0.0), vec3(0.0, 1.0, 10.0));
        let hit = path_hit(start, end, vec3(0.5, 3.0, 5.0), 1.5);
        assert!(hit.is_some_and(|time| time > 0.3 && time < 0.5));
        assert_eq!(path_hit(start, end, vec3(0.5, 9.0, 5.0), 1.5), None);
        assert_eq!(path_hit(start, end, vec3(3.0, 1.0, 5.0), 1.5), None);
    }

    #[test]
    fn spread_is_repeatable_and_both_ways() {
        let shots: Vec<_> = (0..200).map(scatter).collect();
        assert!(shots.iter().all(|s| (-1.0..=1.0).contains(s)));
        assert!(shots.iter().any(|s| *s > 0.7) && shots.iter().any(|s| *s < -0.7));
        assert_eq!(scatter(7), scatter(7));
    }
}
