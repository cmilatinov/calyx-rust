//! The tank's hull: its speed, how it drives and turns without entering
//! static obstacles, and how it settles on the drive surfaces under it.

use crate::collision::static_obstacles;
use crate::drive_surface::{drive_surfaces, surface_height_below};
use crate::tank::ComponentTankController;
use crate::vision::flatten_xz;
use calyx_engine::component::{ColliderShape, ComponentTransform};
use calyx_engine::core::TimeType;
use calyx_engine::math::Transform;
use calyx_engine::scene::{GameObject, Scene};
use nalgebra::UnitQuaternion;
use nalgebra_glm::Vec3;
use rapier3d::prelude::{Collider, ColliderHandle};
use std::collections::HashSet;

/// Half the size of the box the hull collides with, across, up and along it.
pub const TANK_COLLIDER_HALF_EXTENTS: Vec3 = Vec3::new(0.75, 0.5, 1.0);
pub(crate) const TANK_COLLIDER_OFFSET: Vec3 = Vec3::new(0.0, 0.75, 0.0);
const COLLISION_SKIN: f32 = 0.01;
/// How far ahead of and behind its centre the hull feels for the ground,
/// which sets its pitch on a slope.
const GROUND_PROBE_REACH: f32 = 0.9;
/// How far above the hull the ground may rise in one frame, plus a share of
/// the distance driven: steeper than any ramp, far below any obstacle.
const GROUND_STEP: f32 = 0.5;
const GROUND_STEP_PER_METRE: f32 = 0.35;
/// The steepest the hull tilts to follow the ground, in radians.
const MAX_HULL_PITCH: f32 = 0.35;

pub(crate) fn update_hull(
    scene: &mut calyx_engine::scene::Scene,
    game_object: calyx_engine::scene::GameObject,
    throttle: f32,
    steer: f32,
    dt: TimeType,
    controller: &mut ComponentTankController,
) -> Transform {
    let initial = scene.world_transform(game_object);
    let mut transform = initial;
    // Turn and drive the level hull; it tilts to the ground afterwards.
    transform.rotation = level_rotation(&transform.rotation);

    let start_rotation = transform.rotation;
    let yaw = steer * controller.hull_turn_speed * dt;
    let turned = steer.abs() > f32::EPSILON && turn_hull(scene, &mut transform, yaw);
    let mut changed = turned;

    let start_speed = controller.speed;
    let (speed, distance) = advance_speed(start_speed, throttle, controller, dt);
    controller.speed = speed;
    let mut driven = 0.0;
    if distance.abs() > f32::EPSILON {
        // Drive along the heading halfway through this frame's turn: the
        // chord of the arc the hull follows, whatever the frame time.
        let heading = if turned {
            start_rotation * UnitQuaternion::from_euler_angles(0.0, yaw * 0.5, 0.0)
        } else {
            start_rotation
        };
        let forward = flatten_xz(heading * Vec3::z());
        let (mut movement, contact) = sweep_hull(scene, &transform, forward * distance);
        // Against a wall the hull's top speed drops to the share of it that
        // runs along the wall: none head-on, nearly all of it when grazing.
        // The share depends only on the contact angle, and the frame is
        // driven again under that cap, so sliding does not depend on the
        // frame rate.
        if let Some(normal) = contact {
            let along = forward - normal * forward.dot(&normal);
            let share = along.magnitude().min(1.0);
            let capped = ComponentTankController {
                move_speed: controller.move_speed.max(0.0) * share,
                reverse_speed: controller.reverse_speed.max(0.0) * share,
                ..*controller
            };
            let (mut capped_speed, capped_distance) =
                advance_speed(start_speed, throttle, &capped, dt);
            if throttle.abs() <= f32::EPSILON {
                // Coasting never speeds up, so only the cap can apply.
                let limit = if capped_speed >= 0.0 {
                    capped.move_speed
                } else {
                    capped.reverse_speed
                };
                capped_speed = capped_speed.clamp(-limit, limit);
            }
            movement *= (capped_distance / distance).clamp(0.0, 1.0);
            controller.speed = capped_speed;
        }
        transform.translate(&movement);
        driven = movement.magnitude();
        changed = true;
    }

    settle_hull(scene, game_object, &initial, transform, driven, changed)
}

/// Puts the level hull at `transform`, `driven` metres on from `initial` this
/// frame, on the ground there and tilts it to it. `changed` is whether it
/// moved or turned. Returns where it is now.
pub(crate) fn settle_hull(
    scene: &mut Scene,
    game_object: GameObject,
    initial: &Transform,
    mut transform: Transform,
    driven: f32,
    mut changed: bool,
) -> Transform {
    if let Some((height, pitch)) = ground_under_hull(scene, &transform, driven) {
        // Settle on the ground; on level ground this changes nothing.
        if (height - transform.position.y).abs() > 1e-4 {
            transform.position.y = height;
            changed = true;
        }
        if pitch.abs() > 1e-4 {
            transform.rotation *= UnitQuaternion::from_euler_angles(-pitch, 0.0, 0.0);
        }
        changed |= transform.rotation.angle_to(&initial.rotation) > 1e-5;
    } else if let Some(tilt) = hull_tilt(&initial.rotation) {
        // No ground to follow: keep whatever tilt the hull had.
        transform.rotation *= tilt;
    }

    if changed {
        let local_scale = scene.transform(game_object).scale;
        scene.set_world_transform(game_object, transform.matrix());
        let _ = scene.write_component::<ComponentTransform, _>(game_object, |component| {
            component.transform.scale = local_scale;
        });
    }
    scene.world_transform(game_object)
}

/// `rotation` without its tilt: the same heading, upright. A rotation that
/// is already level comes back unchanged.
pub(crate) fn level_rotation(rotation: &UnitQuaternion<f32>) -> UnitQuaternion<f32> {
    if hull_tilt(rotation).is_none() {
        *rotation
    } else {
        UnitQuaternion::from_euler_angles(0.0, rotation_yaw(rotation), 0.0)
    }
}

/// The tilt `rotation` adds to its level heading, if it has one.
pub(crate) fn hull_tilt(rotation: &UnitQuaternion<f32>) -> Option<UnitQuaternion<f32>> {
    let up = rotation * Vec3::y();
    (up.y < 1.0 - 1e-7).then(|| {
        UnitQuaternion::from_euler_angles(0.0, rotation_yaw(rotation), 0.0).inverse() * rotation
    })
}

/// Where the hull at `transform` (level, after driving `driven` metres this
/// frame) rests: the height of its origin and its nose-up pitch in radians.
/// It rests on the drive surfaces under its nose and tail, or on the one
/// under its centre where that is higher, as on the crest of a ramp. None
/// when no drive surface lies within reach below it, as in a scene without
/// any: the hull then keeps its height.
fn ground_under_hull(scene: &Scene, transform: &Transform, driven: f32) -> Option<(f32, f32)> {
    let surfaces = drive_surfaces(scene);
    if surfaces.is_empty() {
        return None;
    }
    let step = GROUND_STEP + GROUND_STEP_PER_METRE * driven.abs();
    let forward = flatten_xz(transform.rotation * Vec3::z());
    let height_at = |offset: f32| {
        let mut point = transform.position + forward * offset;
        point.y += step;
        surface_height_below(scene, &surfaces, point, step * 2.0)
    };
    let centre = height_at(0.0)?;
    let front = height_at(GROUND_PROBE_REACH).unwrap_or(centre);
    let rear = height_at(-GROUND_PROBE_REACH).unwrap_or(centre);
    let height = centre.max((front + rear) * 0.5);
    let pitch = ((front - rear) / (2.0 * GROUND_PROBE_REACH))
        .atan()
        .clamp(-MAX_HULL_PITCH, MAX_HULL_PITCH);
    Some((height, pitch))
}

/// Advances the hull's signed forward speed by `dt` seconds towards the speed
/// `throttle` asks for and returns the new speed and the distance covered.
///
/// Speed changes linearly: at `acceleration` while gaining speed, at
/// `braking` while throttle opposes the motion, and at `friction` with no
/// throttle. Each stretch is integrated exactly, so the result does not
/// depend on how a span of time is split into frames.
fn advance_speed(
    speed: f32,
    throttle: f32,
    controller: &ComponentTankController,
    dt: f32,
) -> (f32, f32) {
    let throttle = throttle.clamp(-1.0, 1.0);
    let coasting = throttle.abs() <= f32::EPSILON;
    let target = if coasting {
        0.0
    } else if throttle > 0.0 {
        throttle * controller.move_speed.max(0.0)
    } else {
        throttle * controller.reverse_speed.max(0.0)
    };

    let mut speed = speed;
    let mut remaining = dt.max(0.0);
    let mut distance = 0.0;
    // At most two stretches: braking to a stop, then accelerating away.
    for _ in 0..2 {
        if remaining <= 0.0 || speed == target {
            break;
        }
        let slowing = speed != 0.0 && (target - speed).signum() != speed.signum();
        let (rate, end) = if coasting {
            (controller.friction, target)
        } else if slowing {
            // Braking through zero hands over to acceleration there.
            let end = if target == 0.0 || target.signum() == speed.signum() {
                target
            } else {
                0.0
            };
            (controller.braking, end)
        } else {
            (controller.acceleration, target)
        };
        if rate <= 0.0 {
            break;
        }
        let time_to_end = (end - speed).abs() / rate;
        let (duration, next) = if time_to_end <= remaining {
            (time_to_end, end)
        } else {
            (remaining, speed + (end - speed).signum() * rate * remaining)
        };
        distance += (speed + next) * 0.5 * duration;
        speed = next;
        remaining -= duration;
    }
    distance += speed * remaining;
    (speed, distance)
}

/// Turns the hull by `yaw` radians unless the turned hull would overlap a
/// static obstacle it was not already overlapping. Returns whether it turned.
pub(crate) fn turn_hull(scene: &Scene, transform: &mut Transform, yaw: f32) -> bool {
    let rotation = transform.rotation * UnitQuaternion::from_euler_angles(0.0, yaw, 0.0);
    let obstacles = hull_obstacles(scene);
    let is_obstacle = |collider: ColliderHandle, _: &Collider| {
        scene
            .collider_object(collider)
            .is_some_and(|object| obstacles.contains(&object))
    };
    let overlaps = |rotation: UnitQuaternion<f32>| {
        scene
            .physics()
            .intersect_shape(
                ColliderShape::Cuboid {
                    half_extents: TANK_COLLIDER_HALF_EXTENTS,
                },
                transform.position + TANK_COLLIDER_OFFSET,
                rotation,
                crate::collision::HULL
                    .query_filter()
                    .predicate(&is_obstacle),
            )
            .is_some()
    };
    if overlaps(rotation) && !overlaps(transform.rotation) {
        return false;
    }
    transform.rotation = rotation;
    true
}

/// Static obstacles the hull collides with: all but the drive surfaces it
/// rides on, so a ramp's slope never catches the front of the hull. Its
/// queries also skip colliders outside [`crate::collision::HULL_GROUP`].
pub(crate) fn hull_obstacles(scene: &Scene) -> HashSet<GameObject> {
    let mut obstacles = static_obstacles(scene);
    for surface in drive_surfaces(scene) {
        obstacles.remove(&surface);
    }
    obstacles
}

/// The movement [`sweep_hull`] manages, for tests of the sweep alone.
#[cfg(test)]
fn resolve_hull_movement(scene: &Scene, transform: &Transform, movement: Vec3) -> Vec3 {
    sweep_hull(scene, transform, movement).0
}

/// Moves the hull by `movement`, stopping at static obstacles and sliding
/// along them. Returns the movement it managed and the flattened normal of
/// the obstacle that opposed `movement` most, when it hit one.
pub(crate) fn sweep_hull(
    scene: &Scene,
    transform: &Transform,
    movement: Vec3,
) -> (Vec3, Option<Vec3>) {
    let physics = scene.physics();
    let obstacles = hull_obstacles(scene);
    let is_obstacle = |collider: ColliderHandle, _: &Collider| {
        scene
            .collider_object(collider)
            .is_some_and(|object| obstacles.contains(&object))
    };
    let mut resolved = Vec3::zeros();
    let mut remaining = movement;
    let mut contact: Option<Vec3> = None;
    let opposition = |normal: &Vec3| normal.dot(&movement).abs();

    for _ in 0..2 {
        let distance = remaining.magnitude();
        if distance <= f32::EPSILON {
            break;
        }
        let Some(hit) = physics.cast_shape(
            ColliderShape::Cuboid {
                half_extents: TANK_COLLIDER_HALF_EXTENTS,
            },
            transform.position + resolved + TANK_COLLIDER_OFFSET,
            transform.rotation,
            remaining,
            1.0,
            crate::collision::HULL
                .query_filter()
                .predicate(&is_obstacle),
        ) else {
            resolved += remaining;
            break;
        };

        let time_of_impact = hit.hit.time_of_impact.clamp(0.0, 1.0);
        let safe_time = (time_of_impact - COLLISION_SKIN / distance).max(0.0);
        resolved += remaining * safe_time;

        // Everything not travelled, including the skin held back, slides on.
        let untraveled = remaining * (1.0 - safe_time);
        // Rapier reports `normal1` on the hit collider in world space.
        let normal = hit.hit.normal1.into_inner();
        remaining = untraveled - normal * untraveled.dot(&normal);
        remaining.y = 0.0;
        let flat_normal = flatten_xz(normal);
        if contact.is_none_or(|contact| opposition(&flat_normal) > opposition(&contact)) {
            contact = Some(flat_normal);
        }
    }

    (resolved, contact)
}

/// Yaw in radians of `rotation`'s forward axis, from +Z towards +X.
pub(crate) fn rotation_yaw(rotation: &UnitQuaternion<f32>) -> f32 {
    let forward = rotation * Vec3::z();
    forward.x.atan2(forward.z)
}

#[cfg(test)]
mod tests;
