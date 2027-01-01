//! PROTOTYPE (#610): the bots. One goes for the zones its team does not
//! own, fights whoever is near, keeps off the edges, dodges some of what is
//! shot at it and boosts back from some falls. It follows the shortest way
//! over the ground ([`super::nav`]) and turns away from what is right in
//! front of it. It uses one ability at a time, with long pauses, and shoots
//! in bursts.

use super::abilities::ComponentTankAbilities;
use super::domination::{nav_grid, zones, ComponentCaptureZone};
use super::drive;
use super::guns::{muzzle, ComponentGunRound, ComponentTankGuns, Gun};
use super::pickups::{ComponentPickup, Gives};
use super::powerups;
use super::{
    are_enemies, body_velocity, ground_height, has_ground, hull_center, in_knockout_zone,
    line_clear, seen_enemies_of, team_of, wall_distance, ComponentDummyDriver, ComponentKnockout,
    TankControl,
};
use crate::hull::rotation_yaw;
use crate::vision::flatten_xz;
use calyx_engine::scene::{GameObject, Scene};
use nalgebra_glm::{vec3, Vec3};
use std::f32::consts::{PI, TAU};

/// How far ahead a bot looks for walls and edges, in metres.
const LOOKAHEAD: f32 = 5.0;
/// How many ways a bot looks before it picks one.
const HEADINGS: usize = 16;
/// How long before a round lands a bot dodges it, in seconds.
const DODGE_LEAD: f32 = 0.22;
/// How far ahead a bot looks along its own slide, in seconds.
const SLIDE_TIME: f32 = 0.2;
/// How far from the middle of a zone a bot guards it, in metres.
const GUARD_RADIUS: f32 = 5.0;
/// How far off the target the gun may point for a bot to fire, in metres.
const FIRE_TOLERANCE: f32 = 2.2;

/// The enemy the bot driving `tank` fights, and how far away it is.
pub(crate) fn target(scene: &Scene, tank: GameObject) -> Option<(GameObject, f32)> {
    let target = scene
        .read_component::<ComponentDummyDriver, _, _>(tank, |driver| driver.target)??
        .game_object(scene)?;
    let offset = scene.world_transform(target).position - scene.world_transform(tank).position;
    Some((target, offset.xz().magnitude()))
}

/// The enemy `tank` should fight: the nearest it has a clear shot at, or just
/// the nearest, of those it sees.
pub(crate) fn pick_target(scene: &Scene, tank: GameObject) -> Option<GameObject> {
    let from = hull_center(scene, tank);
    seen_enemies_of(scene, tank)
        .into_iter()
        .map(|enemy| {
            let to = hull_center(scene, enemy);
            // One behind cover counts as much further.
            let hidden = if line_clear(scene, from, to) {
                0.0
            } else {
                100.0
            };
            (enemy, (to - from).magnitude() + hidden)
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(enemy, _)| enemy)
}

/// A share from 0 to 1 that is `tank`'s own for its `nth` choice, the same
/// however often asked.
pub(crate) fn roll(scene: &Scene, tank: GameObject, nth: u32) -> f32 {
    let id = scene.uuid(tank).as_u128();
    let mut hash = (id ^ (id >> 64)) as u64 ^ u64::from(nth).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    hash = (hash ^ (hash >> 31)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    hash = (hash ^ (hash >> 29)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((hash >> 40) as f32) / (1u64 << 24) as f32
}

/// Whether a tank can stand at `position`.
fn safe(scene: &Scene, position: Vec3) -> bool {
    (!has_ground(scene) || ground_height(scene, position).is_some())
        && !in_knockout_zone(scene, position + Vec3::y() * 0.6)
}

/// The throttle and steering that take a tank facing `yaw` along `heading`:
/// it slows down for a sharp turn.
pub(crate) fn steer_along(yaw: f32, heading: Vec3) -> (f32, f32) {
    let off = (heading.x.atan2(heading.z) - yaw + PI).rem_euclid(TAU) - PI;
    (off.cos().max(0.15), (off * 2.5).clamp(-1.0, 1.0))
}

/// The unit heading nearest `wanted` that `clear` lets a tank take, or the
/// opposite of `wanted` when none is.
pub(crate) fn clear_heading(wanted: Vec3, clear: impl Fn(Vec3) -> bool) -> Vec3 {
    // 0, 1, -1, 2, -2 ... steps off the wanted way.
    (0..HEADINGS)
        .map(|i| {
            let step = (i as f32 / 2.0).ceil() * if i % 2 == 0 { 1.0 } else { -1.0 };
            let angle = step * TAU / HEADINGS as f32;
            let (sin, cos) = angle.sin_cos();
            vec3(
                wanted.x * cos + wanted.z * sin,
                0.0,
                wanted.z * cos - wanted.x * sin,
            )
        })
        .find(|&heading| clear(heading))
        .unwrap_or(-wanted)
}

/// The nearest powerup the bot has a use for, or gun to pick up if it has
/// none, when it is close enough to be worth the way.
pub(super) fn pickup_near(
    scene: &Scene,
    tank: GameObject,
    position: Vec3,
    reach: f32,
) -> Option<Vec3> {
    let armed = scene
        .read_component::<ComponentTankGuns, _, _>(tank, |guns| {
            Gun::ALL
                .iter()
                .any(|gun| gun.is_pickup() && guns.load(*gun).is_held())
        })
        .unwrap_or(true);
    scene
        .objects_with::<ComponentPickup>()
        .filter_map(|pickup| {
            let wait = scene
                .read_component::<ComponentPickup, _, _>(pickup, |p| {
                    let useful = match p.gives {
                        Gives::Gun => !armed,
                        Gives::Powerup => powerups::suits(scene, tank, p.powerup),
                    };
                    useful.then_some(p.wait)
                })
                .flatten()?;
            let at = scene.world_transform(pickup).position;
            let distance = (at - position).xz().magnitude();
            (wait <= 0.0 && distance <= reach).then_some((at, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(at, _)| at)
}

/// Where the bot driving `tank` wants to be: a gun or powerup near it, the zone
/// nearest it that its team has to take or defend, the enemy it fights, or else
/// the nearest zone, to guard it.
fn goal(scene: &Scene, tank: GameObject, driver: &ComponentDummyDriver) -> Vec3 {
    let position = scene.world_transform(tank).position;
    if let Some(pickup) = pickup_near(scene, tank, position, driver.pickup_reach) {
        return pickup;
    }
    let team = team_of(scene, tank);
    let mates: Vec<_> = scene
        .objects_with::<ComponentKnockout>()
        .filter(|&other| other != tank && !are_enemies(scene, tank, other))
        .map(|other| scene.world_transform(other).position)
        .collect();
    let zone = zones(scene)
        .into_iter()
        .filter_map(|(zone, center)| {
            let state = scene.read_component::<ComponentCaptureZone, _, _>(zone, |zone| {
                (zone.state, zone.radius)
            })?;
            let (state, radius) = state;
            let threatened = state.contested || state.taker.is_some_and(|by| Some(by) != team);
            if state.owner == team && !threatened {
                return None;
            }
            let distance = (center - position).xz().magnitude();
            // Two of a team rarely take the same zone.
            let taken = mates
                .iter()
                .filter(|mate| (center - **mate).xz().magnitude() < distance.min(radius * 1.5))
                .count();
            Some((center, radius, distance + 25.0 * taken as f32))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2));
    let circling = vec3(driver.clock.cos(), 0.0, driver.clock.sin());
    match (zone, target(scene, tank)) {
        // Inside a zone it keeps moving.
        (Some((center, radius, _)), _) => center + circling * radius * 0.5,
        (None, Some((enemy, _))) => scene.world_transform(enemy).position + circling * 8.0,
        (None, None) => zones(scene)
            .into_iter()
            .map(|(_, center)| center)
            .min_by(|a, b| {
                let distance = |center: &Vec3| (center - position).xz().magnitude();
                distance(a).total_cmp(&distance(b))
            })
            .map_or(position, |center| center + circling * GUARD_RADIUS),
    }
}

/// How far ahead on its way a bot heads for, in metres.
const WAYPOINT_REACH: f32 = 9.0;

/// Where the bot driving `tank` drives next to get where it wants to be.
pub(crate) fn waypoint(
    scene: &Scene,
    tank: GameObject,
    driver: &ComponentDummyDriver,
) -> Option<Vec3> {
    let position = scene.world_transform(tank).position;
    nav_grid(scene)?.waypoint(position, goal(scene, tank, driver), WAYPOINT_REACH)
}

/// Where the bot driving `tank` aims to hit `enemy`: ahead of it, and off by
/// its error.
fn aim_at(
    scene: &Scene,
    tank: GameObject,
    enemy: GameObject,
    driver: &ComponentDummyDriver,
) -> Vec3 {
    let pose = scene.world_transform(enemy);
    let round_speed = scene
        .read_component::<ComponentTankGuns, _, _>(tank, |guns| {
            guns.tuning(guns.state.current).speed
        })
        .unwrap_or(0.0);
    let distance = (pose.position - scene.world_transform(tank).position)
        .xz()
        .magnitude();
    let flight = if round_speed > 0.0 {
        distance / round_speed
    } else {
        0.0
    };
    let wander =
        vec3((driver.clock * 1.7).sin(), 0.0, (driver.clock * 2.3).cos()) * driver.aim_error;
    pose.position + drive::velocity(scene, enemy) * flight + wander
}

/// What the bot driving `tank` does this frame.
pub(crate) fn control(
    scene: &Scene,
    tank: GameObject,
    driver: &ComponentDummyDriver,
) -> TankControl {
    let pose = scene.world_transform(tank);
    let position = pose.position;
    let yaw = rotation_yaw(&pose.rotation);
    let to = driver.waypoint.unwrap_or_else(|| goal(scene, tank, driver));
    let wanted = flatten_xz(to - position);
    // No further than it is going: what lies beyond a bend is no matter.
    let ahead = (to - position).xz().magnitude().clamp(2.0, LOOKAHEAD);
    let velocity = drive::velocity(scene, tank);
    let back = -flatten_xz(pose.rotation * Vec3::z());
    let (throttle, steer, way) =
        if driver.backing > 0.0 && safe(scene, position - pose.rotation * Vec3::z() * 3.5) {
            (-1.0, 0.6, back)
        } else if wanted == Vec3::zeros() {
            (0.0, 0.0, Vec3::zeros())
        } else {
            let center = position + Vec3::y() * 0.75;
            let heading = clear_heading(wanted, |heading| {
                [0.4, 0.7, 1.0]
                    .into_iter()
                    .all(|share| safe(scene, position + heading * (ahead * share)))
                    && wall_distance(scene, center, heading, ahead).is_none()
            });
            let (throttle, steer) = steer_along(yaw, heading);
            // Never on over the edge while it is still turning.
            let ahead = position + flatten_xz(pose.rotation * Vec3::z()) * 3.0;
            let throttle = if safe(scene, ahead) { throttle } else { -0.5 };
            // Nor sliding over it: a quick tank brakes in time.
            let way = if safe(scene, position + velocity * SLIDE_TIME) {
                heading
            } else {
                -flatten_xz(velocity)
            };
            (throttle, steer, way)
        };
    let enemy = target(scene, tank)
        .filter(|(_, distance)| *distance <= driver.sight)
        .map(|(enemy, _)| enemy);
    let aim = enemy.map(|enemy| aim_at(scene, tank, enemy, driver));
    TankControl::Bot {
        throttle,
        steer,
        way,
        aim: aim.unwrap_or(position + wanted * 10.0),
        fire: in_burst(driver)
            && enemy
                .zip(aim)
                .is_some_and(|(enemy, aim)| fires(scene, tank, enemy, aim)),
    }
}

/// Whether the bot is in a burst, and not holding its fire.
fn in_burst(driver: &ComponentDummyDriver) -> bool {
    driver
        .clock
        .rem_euclid((driver.burst_time + driver.burst_pause).max(0.01))
        < driver.burst_time
}

/// Whether the bot driving `tank` pulls the trigger: `enemy` is in sight and
/// range, the gun points at `aim`, and a rocket would not go off in its face.
fn fires(scene: &Scene, tank: GameObject, enemy: GameObject, aim: Vec3) -> bool {
    let Some(tuning) = scene
        .read_component::<ComponentTankGuns, _, _>(tank, |guns| *guns.tuning(guns.state.current))
    else {
        return false;
    };
    let Some((from, heading)) = muzzle(scene, tank) else {
        return false;
    };
    let to = vec3(aim.x - from.x, 0.0, aim.z - from.z);
    let along = to.dot(&heading);
    let off = (to - heading * along).magnitude();
    along > tuning.blast * 0.8
        && along <= tuning.range
        && off <= FIRE_TOLERANCE
        && line_clear(scene, hull_center(scene, tank), hull_center(scene, enemy))
}

/// The gun a bot takes out against an enemy `distance` away: one it picked
/// up, except a rocket launcher at arm's length, or else one of its own.
pub(crate) fn choice(
    driver: &ComponentDummyDriver,
    guns: &ComponentTankGuns,
    distance: f32,
) -> Gun {
    let held = |gun: Gun| guns.load(gun).is_held();
    if held(Gun::RailGun) {
        Gun::RailGun
    } else if held(Gun::RocketLauncher) && distance > guns.rocket_launcher.blast {
        Gun::RocketLauncher
    } else if driver.gun == Gun::Rifle && distance < 9.0 {
        Gun::MachineGun
    } else {
        driver.gun
    }
}

/// Which way the bot driving `tank` dodges now, when an enemy round is about
/// to hit it and it is quick enough for this one.
pub(crate) fn dodge(
    scene: &Scene,
    tank: GameObject,
    driver: &ComponentDummyDriver,
) -> Option<Vec3> {
    let ready = scene
        .read_component::<ComponentTankAbilities, _, _>(tank, |abilities| {
            abilities.dodges_left(drive::dodges(scene, tank)) > 0
        })
        .unwrap_or(false);
    if !ready {
        return None;
    }
    let center = hull_center(scene, tank);
    let direction = scene
        .objects_with::<ComponentGunRound>()
        .find_map(|object| {
            let (owner, direction, speed) = scene
                .read_component::<ComponentGunRound, _, _>(object, |round| {
                    (round.owner, round.direction, round.tuning.speed)
                })?;
            let owner = owner.game_object(scene)?;
            let to = center - scene.world_transform(object).position;
            let along = to.dot(&direction);
            let off = (vec3(to.x, 0.0, to.z) - direction * along).magnitude();
            // One roll for each round and bot, the same however often asked.
            let roll = (scene.uuid(object).as_u128() ^ scene.uuid(tank).as_u128()) % 100;
            (are_enemies(scene, owner, tank)
                && along > 0.0
                && along < speed * DODGE_LEAD + 1.3
                && off < 1.4
                && (roll as f32) < driver.dodge_skill * 100.0)
                .then_some(direction)
        })?;
    let side = vec3(direction.z, 0.0, -direction.x);
    let position = scene.world_transform(tank).position;
    [side, -side]
        .into_iter()
        .find(|way| safe(scene, position + way * 7.5))
}

/// The way back to the ground from `tank`: to the nearest a tank can stand
/// on, or without a match towards the origin.
pub(crate) fn way_back(scene: &Scene, tank: GameObject) -> Vec3 {
    let position = scene.world_transform(tank).position;
    if let Some(ground) = nav_grid(scene).and_then(|grid| grid.nearest_ground(position)) {
        return flatten_xz(ground - position);
    }
    let middle = zones(scene)
        .into_iter()
        .map(|(_, center)| center)
        .min_by(|a, b| {
            let distance = |center: &Vec3| (center - position).xz().magnitude();
            distance(a).total_cmp(&distance(b))
        })
        .unwrap_or_else(Vec3::zeros);
    flatten_xz(middle - position)
}

/// Whether the bot driving `tank` boosts now to come back: it is off the
/// ground and falling, and this is a fall it thinks of its boost in.
pub(crate) fn must_recover(scene: &Scene, tank: GameObject) -> bool {
    let falls = scene
        .read_component::<ComponentKnockout, _, _>(tank, |knockout| knockout.launches)
        .unwrap_or(0);
    let skill = scene
        .read_component::<ComponentDummyDriver, _, _>(tank, |driver| driver.recover_skill)
        .unwrap_or(1.0);
    has_ground(scene)
        && roll(scene, tank, falls) < skill
        && ground_height(scene, scene.world_transform(tank).position).is_none()
        && body_velocity(scene, tank).y < 1.0
}

#[cfg(test)]
mod tests {
    use super::{clear_heading, steer_along};
    use nalgebra_glm::{vec3, Vec3};

    #[test]
    fn a_bot_turns_towards_its_heading_and_slows_for_sharp_turns() {
        let (throttle, steer) = steer_along(0.0, Vec3::z());
        assert!((throttle - 1.0).abs() < 1e-5 && steer.abs() < 1e-5);
        let (throttle, steer) = steer_along(0.0, Vec3::x());
        assert!(throttle < 0.2 && steer == 1.0);
        let (_, steer) = steer_along(0.0, -Vec3::x());
        assert_eq!(steer, -1.0);
    }

    #[test]
    fn a_bot_takes_the_clear_way_nearest_the_one_it_wants() {
        let wanted = Vec3::z();
        assert!((clear_heading(wanted, |_| true) - wanted).magnitude() < 1e-5);
        // An edge ahead: it turns, but no more than it must.
        let heading = clear_heading(wanted, |heading| heading.z < 0.8);
        assert!(heading.z < 0.8 && heading.z > 0.5, "{heading:?}");
        // Nowhere to go: back.
        assert_eq!(clear_heading(wanted, |_| false), vec3(0.0, 0.0, -1.0));
    }
}
