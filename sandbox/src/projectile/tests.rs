use super::{
    apply_projectile_damage, segment_intersects_sphere, update_projectile, ComponentProjectile,
    ComponentProjectileTarget,
};
use crate::collision::TANK_BLOCKER;
use crate::combat::{ComponentCombatStats, ComponentKillFeed};
use crate::health::ComponentHealth;
use crate::spawn::{update_respawn_state, ComponentRespawnState, ComponentSpawnPoint};
use crate::tank::ComponentTankController;
use calyx_engine::component::{
    ColliderShape, CollisionGroups, ComponentCollider, ComponentID, ComponentRigidBody,
    RigidBodyType,
};
use calyx_engine::math::Transform;
use calyx_engine::net::Network;
use calyx_engine::scene::GameObjectRef;
use nalgebra_glm::vec3;

#[test]
fn projectile_segment_hits_sphere_between_frames() {
    assert!(segment_intersects_sphere(
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 10.0),
        vec3(0.0, 0.0, 5.0),
        0.5,
    ));
    assert!(!segment_intersects_sphere(
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 10.0),
        vec3(2.0, 0.0, 5.0),
        0.5,
    ));
}

#[test]
fn projectile_hit_applies_damage_to_health() {
    let mut scene = calyx_engine::test_support::test_scene();
    let projectile = scene.create(
        Some(ComponentID {
            name: "Projectile".to_string(),
            ..Default::default()
        }),
        None,
    );
    scene.add_component(
        projectile,
        ComponentProjectile {
            direction: vec3(0.0, 0.0, 1.0),
            speed: 10.0,
            damage: 25.0,
            lifetime_remaining: 1.0,
            radius: 0.1,
            ..Default::default()
        },
    );

    let target = scene.create(
        Some(ComponentID {
            name: "Target".to_string(),
            ..Default::default()
        }),
        None,
    );
    scene.set_world_transform(target, Transform::from_xyz(0.0, 0.0, 5.0).matrix());
    scene.add_component(target, ComponentProjectileTarget::default());
    scene.add_component(
        target,
        ComponentHealth {
            current_health: 60.0,
            max_health: 60.0,
            ..Default::default()
        },
    );

    update_projectile(&mut scene, &mut Network::default(), projectile, 0.5);

    let health = scene
        .read_component::<ComponentHealth, _, _>(target, |health| *health)
        .expect("target should keep health after nonlethal hit");
    assert_eq!(health.current_health, 35.0);
    assert!(!health.dead);
    let hit_count = scene
        .read_component::<ComponentProjectileTarget, _, _>(target, |target| target.hit_count)
        .unwrap();
    assert_eq!(hit_count, 0, "health damage replaces legacy hit counting");
}

#[test]
fn arena_wall_stops_projectile_before_target() {
    let mut scene = calyx_engine::test_support::test_scene();
    add_fixed_cube(&mut scene, vec3(0.0, 0.0, 2.5), vec3(5.0, 1.0, 0.25));
    let projectile = scene.create(None, None);
    scene.add_component(
        projectile,
        ComponentProjectile {
            direction: vec3(0.0, 0.0, 1.0),
            speed: 10.0,
            damage: 25.0,
            lifetime_remaining: 1.0,
            radius: 0.1,
            ..Default::default()
        },
    );
    let target = scene.create(None, None);
    scene.set_world_transform(target, Transform::from_xyz(0.0, 0.0, 5.0).matrix());
    scene.add_component(target, ComponentProjectileTarget::default());
    scene.add_component(
        target,
        ComponentHealth {
            current_health: 60.0,
            max_health: 60.0,
            ..Default::default()
        },
    );
    scene.prepare();

    update_projectile(&mut scene, &mut Network::default(), projectile, 0.5);
    scene.flush_deletes();

    let health = scene
        .read_component::<ComponentHealth, _, _>(target, |health| health.current_health)
        .expect("target should keep its health");
    assert_eq!(health, 60.0, "the wall should absorb the round");
    assert!(
        !scene.objects().any(|object| object == projectile),
        "the round should be destroyed on the wall"
    );
}

#[test]
fn round_crosses_brush_and_hits_the_target_in_it() {
    let mut scene = calyx_engine::test_support::test_scene();
    add_fixed_box(
        &mut scene,
        vec3(0.0, 0.75, 4.0),
        vec3(3.0, 0.75, 3.0),
        crate::collision::BRUSH,
    );
    let projectile = scene.create(None, None);
    scene.add_component(
        projectile,
        ComponentProjectile {
            direction: vec3(0.0, 0.0, 1.0),
            speed: 10.0,
            damage: 25.0,
            lifetime_remaining: 1.0,
            radius: 0.1,
            ..Default::default()
        },
    );
    let target = scene.create(None, None);
    scene.set_world_transform(target, Transform::from_xyz(0.0, 0.0, 5.0).matrix());
    scene.add_component(target, ComponentProjectileTarget::default());
    scene.add_component(
        target,
        ComponentHealth {
            current_health: 60.0,
            max_health: 60.0,
            ..Default::default()
        },
    );
    scene.prepare();

    update_projectile(&mut scene, &mut Network::default(), projectile, 0.2);
    scene.flush_deletes();
    assert!(
        scene.objects().any(|object| object == projectile),
        "brush lets the round in"
    );
    update_projectile(&mut scene, &mut Network::default(), projectile, 0.5);
    scene.flush_deletes();
    let health = scene
        .read_component::<ComponentHealth, _, _>(target, |health| health.current_health)
        .unwrap();
    assert_eq!(health, 35.0, "the round hits the tank in the brush");
}

#[test]
fn round_crosses_a_tank_blocker_and_hits_the_target_behind_it() {
    let mut scene = calyx_engine::test_support::test_scene();
    add_fixed_box(
        &mut scene,
        vec3(0.0, 0.0, 2.5),
        vec3(5.0, 1.0, 0.5),
        TANK_BLOCKER,
    );
    let projectile = scene.create(None, None);
    scene.add_component(
        projectile,
        ComponentProjectile {
            direction: vec3(0.0, 0.0, 1.0),
            speed: 10.0,
            damage: 25.0,
            lifetime_remaining: 1.0,
            radius: 0.1,
            ..Default::default()
        },
    );
    let target = scene.create(None, None);
    scene.set_world_transform(target, Transform::from_xyz(0.0, 0.0, 5.0).matrix());
    scene.add_component(target, ComponentProjectileTarget::default());
    scene.add_component(
        target,
        ComponentHealth {
            current_health: 60.0,
            max_health: 60.0,
            ..Default::default()
        },
    );
    scene.prepare();

    // Through the blocker in one step, then on to the target.
    update_projectile(&mut scene, &mut Network::default(), projectile, 0.35);
    scene.flush_deletes();
    assert!(
        scene.objects().any(|object| object == projectile),
        "the blocker lets the round through"
    );
    update_projectile(&mut scene, &mut Network::default(), projectile, 0.5);
    scene.flush_deletes();

    let health = scene
        .read_component::<ComponentHealth, _, _>(target, |health| health.current_health)
        .unwrap();
    assert_eq!(health, 35.0, "the round hits the target behind the blocker");
}

#[test]
fn projectile_is_destroyed_when_it_reaches_a_wall() {
    let mut scene = calyx_engine::test_support::test_scene();
    add_fixed_cube(&mut scene, vec3(0.0, 0.0, 2.5), vec3(5.0, 1.0, 0.25));
    let projectile = scene.create(None, None);
    scene.add_component(
        projectile,
        ComponentProjectile {
            direction: vec3(0.0, 0.0, 1.0),
            speed: 10.0,
            damage: 25.0,
            lifetime_remaining: 1.0,
            radius: 0.1,
            ..Default::default()
        },
    );
    scene.prepare();

    update_projectile(&mut scene, &mut Network::default(), projectile, 0.1);
    scene.flush_deletes();
    assert!(
        scene.objects().any(|object| object == projectile),
        "the round has not reached the wall yet"
    );

    update_projectile(&mut scene, &mut Network::default(), projectile, 0.5);
    scene.flush_deletes();
    assert!(!scene.objects().any(|object| object == projectile));
}

#[test]
fn projectile_expires_after_its_lifetime_in_open_space() {
    let mut scene = calyx_engine::test_support::test_scene();
    let projectile = scene.create(None, None);
    scene.add_component(
        projectile,
        ComponentProjectile {
            direction: vec3(0.0, 0.0, 1.0),
            speed: 10.0,
            damage: 25.0,
            lifetime_remaining: 0.5,
            radius: 0.1,
            ..Default::default()
        },
    );
    scene.prepare();

    update_projectile(&mut scene, &mut Network::default(), projectile, 0.2);
    scene.flush_deletes();
    let remaining = scene
        .read_component::<ComponentProjectile, _, _>(projectile, |component| {
            component.lifetime_remaining
        })
        .expect("the round outlives its first update");
    assert!((remaining - 0.3).abs() < 1e-5, "remaining {remaining}");
    let position = scene.world_transform(projectile).position;
    assert!((position.z - 2.0).abs() < 1e-5, "position {position:?}");

    update_projectile(&mut scene, &mut Network::default(), projectile, 0.2);
    scene.flush_deletes();
    assert!(scene.objects().any(|object| object == projectile));

    // The last update covers only the 0.1 s left, then removes the round.
    update_projectile(&mut scene, &mut Network::default(), projectile, 0.2);
    scene.flush_deletes();
    assert!(!scene.objects().any(|object| object == projectile));
}

#[test]
fn lethal_projectile_hit_records_the_kill_for_its_shooter() {
    let mut scene = calyx_engine::test_support::test_scene();
    let tank = scene.create(
        Some(ComponentID {
            name: "Tank".to_string(),
            ..Default::default()
        }),
        None,
    );
    scene.add_component(tank, ComponentTankController::default());
    scene.add_component(tank, ComponentCombatStats::default());
    scene.add_component(tank, ComponentKillFeed::default());
    let target = scene.create(
        Some(ComponentID {
            name: "Target A".to_string(),
            ..Default::default()
        }),
        None,
    );
    scene.set_world_transform(target, Transform::from_xyz(0.0, 0.0, 5.0).matrix());
    scene.add_component(target, ComponentProjectileTarget::default());
    scene.add_component(
        target,
        ComponentHealth {
            current_health: 40.0,
            max_health: 40.0,
            destroy_on_death: true,
            ..Default::default()
        },
    );
    let fire = |scene: &mut calyx_engine::scene::Scene, damage: f32| {
        let projectile = scene.create(None, None);
        scene.add_component(
            projectile,
            ComponentProjectile {
                direction: vec3(0.0, 0.0, 1.0),
                speed: 10.0,
                damage,
                lifetime_remaining: 1.0,
                radius: 0.1,
                shooter: GameObjectRef::new(scene.uuid(tank)),
                ..Default::default()
            },
        );
        update_projectile(scene, &mut Network::default(), projectile, 0.5);
    };
    let kills = |scene: &calyx_engine::scene::Scene| {
        scene
            .read_component::<ComponentCombatStats, _, _>(tank, |stats| stats.kills)
            .unwrap()
    };

    fire(&mut scene, 25.0);
    assert_eq!(kills(&scene), 0, "a hit that does not kill is no kill");

    fire(&mut scene, 25.0);
    assert_eq!(kills(&scene), 1);
    let feed: Vec<(Option<String>, String)> = scene
        .read_component::<ComponentKillFeed, _, _>(tank, |feed| {
            feed.entries()
                .map(|entry| (entry.killer.clone(), entry.victim.clone()))
                .collect()
        })
        .unwrap();
    assert_eq!(
        feed,
        vec![(Some("Tank".to_string()), "Target A".to_string())]
    );
}

#[test]
fn lethal_projectile_hit_marks_health_dead_and_can_destroy_target() {
    let mut scene = calyx_engine::test_support::test_scene();
    let projectile = scene.create(None, None);
    scene.add_component(
        projectile,
        ComponentProjectile {
            direction: vec3(0.0, 0.0, 1.0),
            speed: 10.0,
            damage: 100.0,
            lifetime_remaining: 1.0,
            radius: 0.1,
            ..Default::default()
        },
    );

    let target = scene.create(None, None);
    scene.set_world_transform(target, Transform::from_xyz(0.0, 0.0, 5.0).matrix());
    scene.add_component(target, ComponentProjectileTarget::default());
    scene.add_component(
        target,
        ComponentHealth {
            current_health: 40.0,
            max_health: 40.0,
            destroy_on_death: true,
            ..Default::default()
        },
    );

    update_projectile(&mut scene, &mut Network::default(), projectile, 0.5);

    scene.flush_deletes();
    assert!(
        !scene.objects().any(|object| object == target),
        "destroy_on_death targets should be removed after lethal damage"
    );
}

#[test]
fn lethal_damage_respawns_player_and_restores_health() {
    let mut scene = calyx_engine::test_support::test_scene();
    let spawn = scene.create(None, None);
    let player = scene.create(None, None);
    scene.set_world_transform(spawn, Transform::from_xyz(8.0, 0.0, 4.0).matrix());
    scene.set_world_transform(player, Transform::from_xyz(-4.0, 0.0, 0.0).matrix());
    scene.add_component(spawn, ComponentSpawnPoint::default());
    scene.add_component(
        player,
        ComponentHealth {
            max_health: 40.0,
            current_health: 40.0,
            ..Default::default()
        },
    );
    scene.add_component(
        player,
        ComponentRespawnState {
            respawn_delay: 1.0,
            ..Default::default()
        },
    );

    apply_projectile_damage(&mut scene, &mut Network::default(), player, 40.0, None);

    assert!(scene
        .read_component::<ComponentHealth, _, _>(player, |health| health.dead)
        .expect("player should keep health while awaiting respawn"));
    assert!(scene
        .read_component::<ComponentRespawnState, _, _>(player, |state| state.death_requested)
        .expect("lethal damage should request a respawn"));

    assert!(!update_respawn_state(&mut scene, player, 0.0));
    assert!(update_respawn_state(&mut scene, player, 1.0));

    let health = scene
        .read_component::<ComponentHealth, _, _>(player, |health| *health)
        .expect("respawned player should keep health");
    assert_eq!(health.current_health, 40.0);
    assert!(!health.dead);
    assert_eq!(scene.world_transform(player).position, vec3(8.0, 0.0, 4.0));
}

#[test]
fn invulnerable_player_ignores_projectile_damage() {
    let mut scene = calyx_engine::test_support::test_scene();
    let player = scene.create(None, None);
    scene.add_component(player, ComponentHealth::default());
    scene.add_component(
        player,
        ComponentRespawnState {
            invulnerability_remaining: 1.0,
            ..Default::default()
        },
    );

    apply_projectile_damage(&mut scene, &mut Network::default(), player, 25.0, None);

    let health = scene
        .read_component::<ComponentHealth, _, _>(player, |health| *health)
        .expect("player should keep health");
    assert_eq!(health.current_health, health.max_health);
    assert!(!health.dead);
}

#[test]
fn waiting_to_respawn_player_ignores_projectile_damage() {
    let mut scene = calyx_engine::test_support::test_scene();
    let player = scene.create(None, None);
    scene.add_component(player, ComponentHealth::default());
    scene.add_component(
        player,
        ComponentRespawnState {
            alive: false,
            respawn_remaining: 1.0,
            ..Default::default()
        },
    );

    apply_projectile_damage(&mut scene, &mut Network::default(), player, 25.0, None);

    let health = scene
        .read_component::<ComponentHealth, _, _>(player, |health| *health)
        .expect("player should keep health");
    let state = scene
        .read_component::<ComponentRespawnState, _, _>(player, |state| *state)
        .expect("player should keep its respawn timer");
    assert_eq!(health.current_health, health.max_health);
    assert!(!state.death_requested);
    assert_eq!(state.respawn_remaining, 1.0);
}

#[test]
fn confirmed_damage_feedback_rejects_invalid_dead_and_immune_hits_and_clamps_overkill() {
    let mut scene = calyx_engine::test_support::test_scene();
    let shooter = scene.create(None, None);
    let victim = scene.create(None, None);
    scene.add_component(shooter, ComponentTankController::default());
    scene.add_component(shooter, ComponentCombatStats::default());
    scene.add_component(victim, ComponentHealth::default());
    for amount in [0.0, -2.0, f32::NAN, f32::INFINITY] {
        super::apply_projectile_damage(
            &mut scene,
            &mut Network::default(),
            victim,
            amount,
            Some(shooter),
        );
    }
    assert_eq!(
        scene.read_component::<ComponentHealth, _, _>(victim, |health| health.current_health),
        Some(100.0)
    );
    assert_eq!(
        scene.read_component::<ComponentCombatStats, _, _>(shooter, |stats| stats.feedback.len()),
        Some(0)
    );
    scene.add_component(
        victim,
        ComponentRespawnState {
            invulnerability_remaining: 1.0,
            ..Default::default()
        },
    );
    super::apply_projectile_damage(
        &mut scene,
        &mut Network::default(),
        victim,
        35.0,
        Some(shooter),
    );
    assert_eq!(
        scene.read_component::<ComponentCombatStats, _, _>(shooter, |stats| stats.feedback.len()),
        Some(0)
    );
    scene.write_component::<ComponentRespawnState, _>(victim, |state| {
        state.invulnerability_remaining = 0.0
    });
    super::apply_projectile_damage(
        &mut scene,
        &mut Network::default(),
        victim,
        150.0,
        Some(shooter),
    );
    super::apply_projectile_damage(
        &mut scene,
        &mut Network::default(),
        victim,
        150.0,
        Some(shooter),
    );
    assert_eq!(
        scene.read_component::<ComponentCombatStats, _, _>(shooter, |stats| stats
            .feedback
            .iter()
            .map(|hit| hit.amount)
            .collect::<Vec<_>>()),
        Some(vec![100.0])
    );
    assert_eq!(
        scene.read_component::<ComponentCombatStats, _, _>(shooter, |stats| stats.kills),
        Some(1)
    );
}

fn add_fixed_cube(
    scene: &mut calyx_engine::scene::Scene,
    position: nalgebra_glm::Vec3,
    half_extents: nalgebra_glm::Vec3,
) {
    add_fixed_box(scene, position, half_extents, CollisionGroups::ALL);
}

/// A fixed box collider in `groups`.
fn add_fixed_box(
    scene: &mut calyx_engine::scene::Scene,
    position: nalgebra_glm::Vec3,
    half_extents: nalgebra_glm::Vec3,
    groups: CollisionGroups,
) -> calyx_engine::scene::GameObject {
    let object = scene.create(None, None);
    scene.set_transform(
        object,
        &Transform::from_components(position, Default::default(), vec3(1.0, 1.0, 1.0)).matrix(),
    );
    scene.add_component(
        object,
        ComponentRigidBody {
            ty: RigidBodyType::Fixed,
            ..Default::default()
        },
    );
    scene.add_component(
        object,
        ComponentCollider {
            shape: ColliderShape::Cuboid { half_extents },
            groups,
            ..Default::default()
        },
    );
    object
}
