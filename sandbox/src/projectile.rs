//! Rounds in flight, the targets they hit and the damage they deal.

use crate::collision::static_obstacles;
use crate::combat::{record_damage, ComponentCombatStats};
use crate::combat_events::CombatEvent;
use crate::health::ComponentHealth;
use crate::sandbox_message::report_kill;
use crate::spawn::ComponentRespawnState;
use calyx_engine::component::{
    component, ColliderShape, ComponentCollider, ComponentEventContext, ComponentID,
    ComponentRigidBody, ComponentStart, ComponentUpdate, HookTarget,
};
use calyx_engine::input::Input;
use calyx_engine::math::Transform;
use calyx_engine::net::Network;
use calyx_engine::physics::PhysicsQuery;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, GameObjectRef, Scene};
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec3, Vec3};

/// The steepest a shot climbs or dives towards the aimed ground, in radians.
const MAX_SHOT_PITCH: f32 = 0.5;
/// Closer than this, horizontally, a shot flies level.
const MIN_PITCHED_SHOT_DISTANCE: f32 = 1.0;

#[component(uuid = "951b5a6f-c3bb-46ed-b938-3909a2f439d1", hooks(Update))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Projectile")]
#[serde(default)]
pub struct ComponentProjectile {
    pub direction: Vec3,
    pub speed: f32,
    pub damage: f32,
    pub lifetime_remaining: f32,
    pub radius: f32,
    /// The object that fired the round, credited with the kill when the
    /// round destroys its target.
    pub shooter: GameObjectRef,
    /// The host's number for the round, or 0 outside a session and until the
    /// host confirms it.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) round: u32,
    /// The number of the player's input that fired the round.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) input: u32,
}

impl Default for ComponentProjectile {
    fn default() -> Self {
        Self {
            direction: vec3(0.0, 0.0, 1.0),
            speed: 28.0,
            damage: 35.0,
            lifetime_remaining: 2.0,
            radius: 0.18,
            shooter: Default::default(),
            round: 0,
            input: 0,
        }
    }
}

impl ComponentUpdate for ComponentProjectile {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext { scene, .. }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let dt = resources.time.delta_time();
        update_projectile(scene, &mut resources.network, this.game_object(), dt);
    }
}

#[component(uuid = "f2c31eb5-c999-4125-9cb0-a72a238eca2e", hooks(Start))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Projectile Target")]
#[serde(default)]
pub struct ComponentProjectileTarget {
    pub hit_radius: f32,
    /// How far above the object the centre of its hit sphere is, in metres. A
    /// tank stands on its origin, and rounds fly at the height of its gun.
    pub hit_height: f32,
    pub hit_count: u32,
}

impl Default for ComponentProjectileTarget {
    fn default() -> Self {
        Self {
            hit_radius: 1.0,
            hit_height: 0.0,
            hit_count: 0,
        }
    }
}

impl ComponentStart for ComponentProjectileTarget {
    fn start(
        _this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
    ) {
        // Every damageable combatant participates, including authored training
        // targets. Preserve explicit team/scoring settings on existing stats.
        if !scene.has::<ComponentCombatStats>(game_object) {
            scene.add_component(game_object, ComponentCombatStats::default());
        }
    }
}

/// The direction a round leaving `muzzle` along `heading` flies in. It flies
/// at the gun's height above the ground under the aim point: level over
/// level ground, climbing towards a raised deck aimed at from below and
/// diving towards the ground aimed at from above. The same `gun_height` the
/// round left the shooter's ground at arrives above the aimed ground, so
/// shots hit a target there as they would on the flat.
pub(crate) fn shot_direction(
    muzzle: Vec3,
    heading: Vec3,
    gun_height: f32,
    aim_point: Option<Vec3>,
) -> Vec3 {
    let Some(aim_point) = aim_point else {
        return heading;
    };
    let reach = (aim_point - muzzle).dot(&heading);
    let rise = aim_point.y + gun_height - muzzle.y;
    if reach < MIN_PITCHED_SHOT_DISTANCE || rise.abs() < 1e-3 {
        return heading;
    }
    let pitch = (rise / reach).atan().clamp(-MAX_SHOT_PITCH, MAX_SHOT_PITCH);
    (heading * pitch.cos() + Vec3::y() * pitch.sin()).normalize()
}

/// Spawns a "Projectile" object at `position` that flies as `projectile`
/// says, with the round head and luminous tail from the approved showcase.
pub(crate) fn spawn_round(
    scene: &mut Scene,
    position: Vec3,
    rotation: UnitQuaternion<f32>,
    mut projectile: ComponentProjectile,
) {
    if let Some(round) =
        crate::session::tell_clients_of_round(scene, &projectile, position, rotation)
    {
        projectile.round = round;
    }
    let projectile_object = scene.create(
        Some(ComponentID {
            name: "Projectile".to_string(),
            ..Default::default()
        }),
        None,
    );
    let diameter = projectile.radius * 2.0;
    let projectile_transform =
        Transform::from_components(position, rotation, vec3(diameter, diameter, diameter));
    scene.set_world_transform(projectile_object, projectile_transform.matrix());
    scene.add_component(projectile_object, projectile);
    scene.add_component(
        projectile_object,
        ComponentRigidBody {
            gravity_scale: 0.0,
            can_sleep: false,
            ..Default::default()
        },
    );
    scene.add_component(
        projectile_object,
        ComponentCollider {
            shape: ColliderShape::Sphere {
                radius: projectile.radius,
            },
            ..Default::default()
        },
    );
    // Firing from brush gives the shooter away.
    if let Some(shooter) = projectile.shooter.game_object(scene) {
        crate::brush::reveal_shooter(scene, shooter);
    }
    crate::combat_vfx::spawn_round_visual(scene, projectile_object);
    let [muzzle, smoke] = crate::combat_vfx::spawn_shot(
        scene,
        projectile_object,
        position,
        rotation,
        projectile.lifetime_remaining,
    );
    // An unseen shooter's round and muzzle effects never flash into view.
    crate::vision::refresh(scene, &[projectile_object, muzzle, smoke]);
}

pub(crate) fn update_projectile(
    scene: &mut calyx_engine::scene::Scene,
    network: &mut Network,
    game_object: calyx_engine::scene::GameObject,
    dt: f32,
) {
    let Some(mut projectile) =
        scene.read_component::<ComponentProjectile, _, _>(game_object, |component| *component)
    else {
        return;
    };
    // Rounds in flight hold still outside play and once the match is over;
    // a match reset removes them.
    if crate::game_state::combat_paused(scene) {
        return;
    }

    if projectile.lifetime_remaining <= f32::EPSILON {
        scene.delete(game_object);
        return;
    }

    // Rounds fly straight, level or pitched as they were fired.
    let Some(direction) = projectile.direction.try_normalize(f32::EPSILON) else {
        scene.delete(game_object);
        return;
    };

    let travel_time = projectile.lifetime_remaining.min(dt.max(0.0));
    let mut transform = scene.world_transform(game_object);
    let start = transform.position;
    let end = start + direction * projectile.speed * travel_time;

    // Static obstacles such as arena walls and cover absorb the round, so a
    // target only takes damage when it is reached before the first obstacle.
    let obstacle_time = first_obstacle_time(scene, start, end, projectile.radius);
    let reach = obstacle_time.map_or(end, |time| start + (end - start) * time);
    let shooter = projectile.shooter.game_object(scene);
    // On a client a round only flies. The host tells what it hit.
    let following = crate::session::follows_host(scene);
    if let Some((target, hit_position)) =
        first_projectile_hit(scene, game_object, shooter, start, reach, projectile.radius)
    {
        if following {
            scene.delete(game_object);
            return;
        }
        crate::session::tell_clients(scene, |_| CombatEvent::Impact {
            round: projectile.round,
            position: hit_position,
            target: true,
        });
        crate::combat_vfx::spawn_impact(scene, hit_position, true);
        apply_projectile_damage(scene, network, target, projectile.damage, shooter);
        scene.delete(game_object);
        return;
    }
    if obstacle_time.is_some() {
        if following {
            scene.delete(game_object);
            return;
        }
        crate::session::tell_clients(scene, |_| CombatEvent::Impact {
            round: projectile.round,
            position: reach,
            target: false,
        });
        crate::combat_vfx::spawn_impact(scene, reach, false);
        scene.delete(game_object);
        return;
    }

    projectile.direction = direction;
    projectile.lifetime_remaining -= travel_time;
    if projectile.lifetime_remaining <= f32::EPSILON {
        scene.delete(game_object);
        return;
    }

    transform.position = end;
    scene.set_world_transform(game_object, transform.matrix());
    let _ = scene.write_component::<ComponentProjectile, _>(game_object, |component| {
        component.direction = projectile.direction;
        component.lifetime_remaining = projectile.lifetime_remaining;
    });
    crate::vision::refresh(scene, &[game_object]);
}

/// Fraction of the `start`..`end` segment a round of `radius` travels before
/// it touches a static obstacle in [`crate::collision::ROUNDS_GROUP`], if it
/// touches one.
pub(crate) fn first_obstacle_time(
    scene: &Scene,
    start: Vec3,
    end: Vec3,
    radius: f32,
) -> Option<f32> {
    first_obstacle(scene, start, end, radius).map(|(time, _)| time)
}

/// [`first_obstacle_time`], with the obstacle's collider.
pub(crate) fn first_obstacle(
    scene: &Scene,
    start: Vec3,
    end: Vec3,
    radius: f32,
) -> Option<(f32, GameObject)> {
    let obstacles = static_obstacles(scene);
    let is_obstacle = |object| obstacles.contains(&object);
    scene
        .physics()
        .cast_shape(
            ColliderShape::Sphere { radius },
            start,
            UnitQuaternion::identity(),
            end - start,
            1.0,
            PhysicsQuery::in_groups(crate::collision::ROUNDS).filtered(&is_obstacle),
        )
        .map(|hit| (hit.time_of_impact.clamp(0.0, 1.0), hit.object))
}

/// Damages `target` by `damage` and, when the hit kills it, reports the kill
/// for `shooter`.
pub(crate) fn apply_projectile_damage(
    scene: &mut calyx_engine::scene::Scene,
    network: &mut Network,
    target: calyx_engine::scene::GameObject,
    damage: f32,
    shooter: Option<calyx_engine::scene::GameObject>,
) {
    if scene
        .read_component::<ComponentRespawnState, _, _>(target, |state| state.is_gameplay_locked())
        .unwrap_or(false)
    {
        return;
    }

    let mut died = false;
    let mut killed = false;
    let mut should_destroy = false;
    let mut removed = 0.0;
    let mut max_health = 0.0;
    let damaged_health = scene
        .write_component::<ComponentHealth, _>(target, |health| {
            let was_dead = health.dead;
            let previous = health.current_health;
            died = health.apply_damage(damage);
            removed = (previous - health.current_health).max(0.0);
            max_health = health.max_health;
            killed = died && !was_dead;
            should_destroy = died && health.destroy_on_death;
        })
        .is_some();
    record_damage(scene, target, shooter, removed, max_health);
    if killed {
        report_kill(scene, network, shooter, target);
    }

    if !damaged_health {
        let _ = scene.write_component::<ComponentProjectileTarget, _>(target, |target| {
            target.hit_count = target.hit_count.saturating_add(1);
        });
    }

    let respawn_requested = died
        && scene
            .write_component::<ComponentRespawnState, _>(target, |state| {
                state.request_death();
            })
            .is_some();

    if should_destroy && !respawn_requested {
        scene.delete(target);
    }
}

/// The first projectile target the round's path enters, never the round
/// itself or whoever fired it: a round leaves its shooter from inside the
/// shooter's own hit sphere.
fn first_projectile_hit(
    scene: &calyx_engine::scene::Scene,
    projectile_object: calyx_engine::scene::GameObject,
    shooter: Option<calyx_engine::scene::GameObject>,
    start: Vec3,
    end: Vec3,
    projectile_radius: f32,
) -> Option<(calyx_engine::scene::GameObject, Vec3)> {
    scene
        .objects_with::<ComponentProjectileTarget>()
        .filter(|&candidate| candidate != projectile_object && Some(candidate) != shooter)
        .find_map(|candidate| {
            scene
                .read_component::<ComponentProjectileTarget, _, _>(candidate, |target| {
                    let center =
                        scene.world_transform(candidate).position + Vec3::y() * target.hit_height;
                    segment_sphere_entry(start, end, center, projectile_radius + target.hit_radius)
                        .map(|time| (candidate, start + (end - start) * time))
                })
                .flatten()
        })
}

#[cfg(test)]
fn segment_intersects_sphere(start: Vec3, end: Vec3, center: Vec3, radius: f32) -> bool {
    segment_sphere_entry(start, end, center, radius).is_some()
}

/// First contact along the swept round, for placing feedback on the hit
/// surface instead of hiding it at the target's centre.
pub(crate) fn segment_sphere_entry(
    start: Vec3,
    end: Vec3,
    center: Vec3,
    radius: f32,
) -> Option<f32> {
    let segment = end - start;
    let segment_length_squared = segment.magnitude_squared();
    let offset = start - center;
    let distance_squared = offset.magnitude_squared() - radius * radius;
    if distance_squared <= 0.0 {
        return Some(0.0);
    }
    if segment_length_squared <= f32::EPSILON {
        return None;
    }
    let projection = offset.dot(&segment);
    let discriminant = projection * projection - segment_length_squared * distance_squared;
    if discriminant < 0.0 {
        return None;
    }
    let time = (-projection - discriminant.sqrt()) / segment_length_squared;
    (0.0..=1.0).contains(&time).then_some(time)
}

#[cfg(test)]
mod tests;
