use super::{
    advance_fire_cooldown, advance_reload, aim_and_fire, can_fire, follow_camera_xz, is_reloading,
    spawn_projectile, ComponentTankController,
};
use crate::health::ComponentHealth;
use crate::hull::update_hull;
use crate::projectile::{update_projectile, ComponentProjectile, ComponentProjectileTarget};
use crate::spawn::ComponentRespawnState;
use crate::tank_camera::ground_intersection;
use crate::tank_input::TankInput;
use calyx_engine::component::{ColliderShape, ComponentCollider, ComponentID, ComponentRigidBody};
use calyx_engine::math::Transform;
use calyx_engine::net::Network;
use calyx_engine::render::Camera;
use calyx_engine::scene::{GameObject, GameObjectRef, Prefab};
use calyx_engine::test_support::TestAssets;
use calyx_engine::utils::Uuid;
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec2, vec3, Vec3};

#[test]
fn player_prefab_instances_remap_their_reticles_and_move_them_independently() {
    use calyx_engine::component::ComponentMesh;
    use calyx_engine::scene::{Prefab, PrefabData};

    let prefab: Prefab =
        serde_json::from_str::<PrefabData>(include_str!("../../assets/game/prefabs/tank.cxprefab"))
            .unwrap()
            .into();
    let mut scene = calyx_engine::test_support::test_scene();
    let mut crosshairs = Vec::new();
    for _ in 0..2 {
        let (_, dropped) = scene.instantiate_prefab_reporting(&prefab, None).unwrap();
        assert!(dropped.is_empty(), "{dropped:?}");
        let controller = scene
            .objects()
            .filter_map(|object| {
                scene.read_component::<ComponentTankController, _, _>(object, |c| *c)
            })
            .find(|controller| !crosshairs.contains(&controller.crosshair.id()))
            .unwrap();
        let crosshair = controller.crosshair.game_object(&scene).unwrap();
        assert!(!prefab.data.components.contains_key(&scene.uuid(crosshair)));
        let parts = scene.children(crosshair).collect::<Vec<_>>();
        assert_eq!(parts.len(), 10);
        for part in parts {
            assert!(!prefab.data.components.contains_key(&scene.uuid(part)));
            assert!(scene.has::<ComponentMesh>(part));
        }
        let aim = vec3(3.0 + crosshairs.len() as f32 * 5.0, 0.0, 9.0);
        super::update_crosshair(&mut scene, &controller, Some(aim));
        assert!((scene.world_transform(crosshair).position - aim).norm() < 1e-5);
        crosshairs.push(controller.crosshair.id());
    }
    let first = scene.find(crosshairs[0]).unwrap();
    assert!((scene.world_transform(first).position - vec3(3.0, 0.0, 9.0)).norm() < 1e-5);
}

#[test]
fn top_down_camera_center_ray_intersects_ground() {
    let tank_transform = Transform::from_xyz(0.0, 0.5, 0.0);
    let camera_transform = Transform::from_components(
        vec3(0.0, 16.0, -10.0),
        UnitQuaternion::from_euler_angles(std::f32::consts::FRAC_PI_3, 0.0, 0.0),
        vec3(1.0, 1.0, 1.0),
    );
    let camera_forward = camera_transform.forward();

    assert!(camera_forward.y < 0.0);
    assert!(camera_forward.z > 0.0);

    let viewport = vec2(1280.0, 720.0);
    let camera = Camera::new(viewport.x / viewport.y, 70.0f32.to_radians(), 0.1, 1000.0);
    let ray = camera
        .screen_ray(&camera_transform, viewport * 0.5, viewport)
        .expect("center ray should exist");
    let hit = ground_intersection(&ray, tank_transform.position.y)
        .expect("center ray should intersect the tank ground plane");

    assert!((hit.x - tank_transform.position.x).abs() < 1e-3);
    assert!((hit.y - tank_transform.position.y).abs() < 1e-3);
}

/// The file [`with_match_scene`] adds.
const MATCH_FILE: &str = "match.cxscene";

/// The sandbox's assets and the tests' match scene.
fn with_match_scene() -> calyx_engine::test_support::TestAssets {
    calyx_engine::test_support::TestAssets::sandbox()
        .with_file(MATCH_FILE, crate::match_scene::MATCH_SCENE)
}

#[test]
fn sandbox_scene_deserializes_objects() {
    let mut test_assets = with_match_scene();
    let assets = test_assets.registries();
    let scene_ref = assets
        .assets()
        .reload_by_path::<calyx_engine::scene::Scene>(&test_assets.added_path(MATCH_FILE))
        .expect("sandbox scene should load");

    let scene = scene_ref.read();
    let object_count = scene.objects().count();
    let named_object_count = scene
        .objects()
        .filter(|game_object| !scene.name(*game_object).is_empty())
        .count();

    assert!(
        object_count > 0,
        "sandbox scene should deserialize graph objects"
    );
    assert!(
        named_object_count > 0,
        "sandbox scene should deserialize ComponentID data"
    );

    let mut game = calyx_engine::context::GameContext::new(assets);
    game.scenes.load_scene(scene_ref.readonly());
    assert!(
        game.scenes.current_scene().objects().count() > 0,
        "scene manager should install deserialized scene objects"
    );
}

#[test]
fn editor_simulation_start_preserves_sandbox_camera_transform() {
    let mut test_assets = with_match_scene();
    let assets = test_assets.registries();
    let scene_ref = assets
        .assets()
        .reload_by_path::<calyx_engine::scene::Scene>(&test_assets.added_path(MATCH_FILE))
        .expect("sandbox scene should load");

    let mut game = calyx_engine::context::GameContext::new(assets);
    game.scenes.load_scene(scene_ref.readonly());
    let authoring_camera_transform = {
        let scene = game.scenes.current_scene();
        let (camera, _) = scene
            .main_camera()
            .expect("sandbox scene should have a main camera");
        scene.world_transform(camera)
    };
    let authoring_tank_scale = {
        let scene = game.scenes.current_scene();
        let tank = scene
            .objects()
            .find(|go| scene.name(*go) == "Tank")
            .expect("sandbox scene should have a Tank");
        scene.transform(tank).scale
    };

    game.scenes.start_simulation();

    let simulation_camera_transform = {
        let scene = game.scenes.simulation_scene();
        let (camera, _) = scene
            .main_camera()
            .expect("simulation scene should have a main camera");
        scene.world_transform(camera)
    };

    assert_eq!(
        simulation_camera_transform.position,
        authoring_camera_transform.position
    );
    assert_eq!(
        simulation_camera_transform.rotation,
        authoring_camera_transform.rotation
    );
    let simulation_tank_scale = {
        let scene = game.scenes.simulation_scene();
        let tank = scene
            .objects()
            .find(|go| scene.name(*go) == "Tank")
            .expect("simulation scene should have a Tank");
        scene.transform(tank).scale
    };
    assert_eq!(simulation_tank_scale, authoring_tank_scale);
}

#[test]
fn editor_simulation_first_update_preserves_camera_without_input() {
    let mut test_assets = with_match_scene();
    let assets = test_assets.registries();
    let scene_ref = assets
        .assets()
        .reload_by_path::<calyx_engine::scene::Scene>(&test_assets.added_path(MATCH_FILE))
        .expect("sandbox scene should load");

    let mut game = calyx_engine::context::GameContext::new(assets);
    game.scenes.load_scene(scene_ref.readonly());
    let authoring_object_count = game.scenes.current_scene().objects().count();
    game.scenes.start_simulation();
    assert_eq!(
        game.scenes.simulation_scene().objects().count(),
        authoring_object_count
    );
    let initial_camera_transform = {
        let scene = game.scenes.simulation_scene();
        let (camera, _) = scene
            .main_camera()
            .expect("simulation scene should have a main camera");
        scene.world_transform(camera)
    };
    let initial_tank_scale = {
        let scene = game.scenes.simulation_scene();
        let tank = scene
            .objects()
            .find(|go| scene.name(*go) == "Tank")
            .expect("simulation scene should have a Tank");
        scene.transform(tank).scale
    };

    let ctx = egui::Context::default();
    let input = calyx_engine::input::Input::from_ctx(&ctx, None, &mut game.resources.input, false);
    let registries = game.registries.clone();
    game.scenes.update(&registries, &mut game.resources, &input);

    let updated_camera_transform = {
        let scene = game.scenes.simulation_scene();
        let (camera, _) = scene
            .main_camera()
            .expect("simulation scene should have a main camera");
        scene.world_transform(camera)
    };

    assert_eq!(
        updated_camera_transform.position,
        initial_camera_transform.position
    );

    let updated_tank_scale = {
        let scene = game.scenes.simulation_scene();
        let tank = scene
            .objects()
            .find(|go| scene.name(*go) == "Tank")
            .expect("simulation scene should have a Tank");
        scene.transform(tank).scale
    };

    assert_eq!(updated_tank_scale, initial_tank_scale);
}

#[test]
fn sandbox_shooting_does_not_move_targets() {
    let mut test_assets = with_match_scene();
    let assets = test_assets.registries();
    let scene_ref = assets
        .assets()
        .reload_by_path::<calyx_engine::scene::Scene>(&test_assets.added_path(MATCH_FILE))
        .expect("sandbox scene should load");
    let scene = scene_ref.read().clone();
    let target_transforms = ["Target A", "Target B"].map(|name| {
        let target = scene
            .objects()
            .find(|go| scene.name(*go) == name)
            .expect("sandbox scene should have target");
        (name, scene.world_transform(target))
    });

    let mut runner = calyx_engine::test_support::HeadlessSceneRunner::from_scene(scene);
    runner.press_key(egui::Key::Space);
    runner.step_many(120);

    for (name, transform) in target_transforms {
        let scene = runner.scene();
        let target = scene
            .objects()
            .find(|go| scene.name(*go) == name)
            .expect("sandbox scene should still have target");
        let updated = scene.world_transform(target);
        assert_eq!(updated.position, transform.position);
        assert_eq!(updated.rotation, transform.rotation);
        assert_eq!(updated.scale, transform.scale);
    }
}

#[test]
fn camera_follow_only_moves_xz_axes() {
    let rotation = UnitQuaternion::from_euler_angles(std::f32::consts::FRAC_PI_2, 0.2, 0.0);
    let mut camera_transform =
        Transform::from_components(vec3(2.0, 16.0, -8.0), rotation, vec3(1.0, 1.0, 1.0));
    let previous_tank_transform = Transform::from_xyz(1.0, 0.5, 2.0);
    let tank_transform = Transform::from_xyz(4.0, 5.0, 7.0);

    follow_camera_xz(
        &mut camera_transform,
        &previous_tank_transform,
        &tank_transform,
    );

    assert!((camera_transform.position.x - 5.0).abs() < 1e-6);
    assert!((camera_transform.position.y - 16.0).abs() < 1e-6);
    assert!((camera_transform.position.z - -3.0).abs() < 1e-6);
    assert_eq!(camera_transform.rotation, rotation);
}

#[test]
fn fire_cooldown_counts_down_to_zero() {
    assert!((advance_fire_cooldown(0.35, 0.1) - 0.25).abs() < 1e-6);
    assert_eq!(advance_fire_cooldown(0.1, 0.35), 0.0);
}

#[test]
fn fire_gate_requires_input_and_expired_cooldown() {
    assert!(can_fire(true, 0.0, 1));
    assert!(!can_fire(false, 0.0, 1));
    assert!(!can_fire(true, 0.1, 1));
    assert!(!can_fire(true, 0.0, 0));
}

#[test]
fn reload_refills_empty_ammo_after_duration() {
    let mut controller = ComponentTankController {
        max_ammo: 3,
        ammo: 0,
        reload_duration: 1.0,
        reload_remaining: 1.0,
        ..Default::default()
    };

    advance_reload(&mut controller, 0.4);
    assert_eq!(controller.ammo, 0);
    assert!(is_reloading(&controller));
    assert!((controller.reload_remaining - 0.6).abs() < 1e-6);

    advance_reload(&mut controller, 0.6);
    assert_eq!(controller.ammo, 3);
    assert!(!is_reloading(&controller));
    assert_eq!(controller.reload_remaining, 0.0);
}

#[test]
fn reload_is_disabled_when_max_ammo_is_zero() {
    let mut controller = ComponentTankController {
        max_ammo: 0,
        ammo: 0,
        reload_remaining: 1.0,
        ..Default::default()
    };

    advance_reload(&mut controller, 1.0);

    assert_eq!(controller.ammo, 0);
    assert_eq!(controller.reload_remaining, 0.0);
}

#[test]
fn reload_clamps_stale_ammo_to_max_ammo() {
    let mut controller = ComponentTankController {
        max_ammo: 3,
        ammo: 6,
        reload_remaining: 1.0,
        ..Default::default()
    };

    advance_reload(&mut controller, 0.1);

    assert_eq!(controller.ammo, 3);
    assert_eq!(controller.reload_remaining, 0.0);
}

#[test]
fn spawned_projectile_has_velocity_and_physics_components() {
    let mut scene = calyx_engine::test_support::test_scene();
    let barrel = scene.create(
        Some(ComponentID {
            name: "Barrel".to_string(),
            ..Default::default()
        }),
        None,
    );
    scene.set_world_transform(
        barrel,
        Transform::from_components(
            vec3(0.0, 0.0, 0.0),
            UnitQuaternion::from_euler_angles(0.0, std::f32::consts::FRAC_PI_2, 0.0),
            vec3(1.0, 1.0, 1.0),
        )
        .matrix(),
    );
    let controller = ComponentTankController {
        barrel: GameObjectRef::new(scene.uuid(barrel)),
        projectile_radius: 0.25,
        projectile_speed: 12.0,
        projectile_damage: 17.0,
        projectile_lifetime: 1.5,
        ..Default::default()
    };

    assert!(spawn_projectile(
        &mut scene,
        barrel,
        &controller,
        &Transform::default(),
        &TankInput {
            number: 0,
            duration: 0.0,
            throttle: 0.0,
            steer: 0.0,
            aim_point: None,
            fire: true,
        }
    ));

    let projectile = scene
        .objects()
        .find(|object| scene.name(*object) == "Projectile")
        .expect("spawn should create a projectile object");
    let projectile_component = scene
        .read_component::<ComponentProjectile, _, _>(projectile, |component| *component)
        .expect("projectile should have velocity/lifetime data");
    assert_eq!(projectile_component.speed, 12.0);
    assert_eq!(projectile_component.damage, 17.0);
    assert_eq!(projectile_component.lifetime_remaining, 1.5);
    assert_eq!(projectile_component.radius, 0.25);
    assert!((projectile_component.direction.x - 1.0).abs() < 1e-5);
    assert!(projectile_component.direction.z.abs() < 1e-5);
    assert!(
        scene
            .world_transform(projectile)
            .rotation
            .angle_to(&scene.world_transform(barrel).rotation)
            < 1e-5
    );

    let rigid_body = scene
        .read_component::<ComponentRigidBody, _, _>(projectile, |component| {
            (component.gravity_scale, component.can_sleep)
        })
        .expect("projectile should have a rigid body");
    assert_eq!(rigid_body.0, 0.0);
    assert!(!rigid_body.1);

    let collider = scene
        .read_component::<ComponentCollider, _, _>(projectile, |component| component.shape.clone())
        .expect("projectile should have a collider");
    let ColliderShape::Sphere { radius } = collider else {
        panic!("projectile collider should be a sphere");
    };
    assert_eq!(radius, controller.projectile_radius);

    let expected_rotation = scene.world_transform(barrel).rotation;
    scene.prepare();
    let mut runner = calyx_engine::test_support::HeadlessSceneRunner::from_scene(scene);
    for step in 1..=10 {
        runner.step();
        let projectile = runner
            .scene()
            .objects()
            .find(|object| runner.scene().name(*object) == "Projectile")
            .expect("projectile should survive the first updates");
        let actual_rotation = runner.scene().world_transform(projectile).rotation;
        let angle = actual_rotation.angle_to(&expected_rotation);
        assert!(
            angle < 1e-5,
            "projectile rotation changed by {angle} radians on step {step}: {actual_rotation:?}"
        );
    }
}

#[test]
fn a_tank_drives_aims_and_fires_from_input_values_alone() {
    let mut scene = calyx_engine::test_support::test_scene();
    let mut create = |name: &str, parent| {
        scene.create(
            Some(ComponentID {
                name: name.to_string(),
                ..Default::default()
            }),
            parent,
        )
    };
    let tank = create("Tank", None);
    let turret = create("Turret", Some(tank));
    let barrel = create("Barrel", Some(turret));
    let mut controller = ComponentTankController {
        turret: GameObjectRef::new(scene.uuid(turret)),
        barrel: GameObjectRef::new(scene.uuid(barrel)),
        ..Default::default()
    };
    let input = TankInput {
        number: 0,
        duration: 0.05,
        throttle: 1.0,
        steer: 0.0,
        aim_point: Some(vec3(1000.0, 0.0, 0.0)),
        fire: false,
    };
    let mut step = |scene: &mut calyx_engine::scene::Scene, input: &TankInput| {
        let previous = scene.world_transform(tank);
        let current = update_hull(scene, tank, input, &mut controller);
        aim_and_fire(
            scene,
            tank,
            input,
            &mut controller,
            &previous,
            &current,
            true,
        );
        controller
    };
    for _ in 0..20 {
        step(&mut scene, &input);
    }

    let driven = scene.world_transform(tank).position;
    assert!(driven.z > 5.0, "the tank drove forward: {driven:?}");
    let aim = scene.world_transform(barrel).forward();
    assert!(aim.x > 0.99, "the turret turned to the aim point: {aim:?}");
    assert_eq!(scene.objects_with::<ComponentProjectile>().count(), 0);

    let controller = step(
        &mut scene,
        &TankInput {
            fire: true,
            ..input
        },
    );
    assert_eq!(scene.objects_with::<ComponentProjectile>().count(), 1);
    assert_eq!(controller.ammo, controller.max_ammo - 1);
}

/// The authored tank on level ground at the origin, facing along z, and a
/// second one.
fn two_tanks(
    at: Vec3,
) -> (
    calyx_engine::scene::Scene,
    GameObject,
    GameObject,
    TestAssets,
) {
    let copy = TestAssets::sandbox();
    let registries = copy.registries();
    registries.reload_types(|types| crate::plugin_main(types));
    let prefab = registries
        .assets()
        .load_by_id::<Prefab>(Uuid::from_u128(0x3320b997_505d_3203_7529_7e9dca148584))
        .unwrap();
    let mut scene = registries.scene();
    let [shooter, target] = [Vec3::zeros(), at].map(|position| {
        let root = scene.instantiate_prefab(&prefab.read(), None).unwrap();
        let tank = scene
            .descendants_with::<ComponentTankController>(root)
            .next()
            .unwrap();
        let mut transform = scene.world_transform(tank);
        transform.position = position;
        scene.set_world_transform(tank, transform.matrix());
        tank
    });
    (scene, shooter, target, copy)
}

/// Whether a shot of `shooter`, aimed at `ground`, hits `target`.
fn hits(
    scene: &mut calyx_engine::scene::Scene,
    shooter: GameObject,
    target: GameObject,
    ground: Vec3,
) -> bool {
    let health = |scene: &calyx_engine::scene::Scene| {
        scene
            .read_component::<ComponentHealth, _, _>(target, |health| health.current_health)
            .unwrap()
    };
    let before = health(scene);
    let controller = scene
        .read_component::<ComponentTankController, _, _>(shooter, |controller| *controller)
        .unwrap();
    let input = TankInput {
        number: 0,
        duration: 0.0,
        throttle: 0.0,
        steer: 0.0,
        aim_point: Some(ground),
        fire: true,
    };
    let from = scene.world_transform(shooter);
    assert!(spawn_projectile(scene, shooter, &controller, &from, &input));
    let round = scene.objects_with::<ComponentProjectile>().next().unwrap();
    for _ in 0..150 {
        update_projectile(scene, &mut Network::default(), round, 1.0 / 60.0);
        scene.flush_deletes();
        if scene.objects_with::<ComponentProjectile>().next().is_none() {
            break;
        }
    }
    health(scene) < before
}

#[test]
fn a_tanks_shot_hits_another_tank() {
    let controller = ComponentTankController::default();
    let range = controller.projectile_speed * controller.projectile_lifetime;
    let (mut scene, shooter, target, _assets) = two_tanks(vec3(0.0, 0.0, 6.0));
    for tank in [shooter, target] {
        let _ = scene.write_component::<ComponentRespawnState, _>(tank, |state| {
            state.invulnerability_remaining = 0.0;
        });
        let _ = scene.write_component::<ComponentHealth, _>(tank, |health| {
            health.max_health = 1000.0;
            health.current_health = 1000.0;
        });
    }
    // Close by and at the end of the range on level ground, on a raised deck,
    // and below one.
    for at in [
        vec3(0.0, 0.0, 3.0),
        vec3(0.0, 0.0, 6.0),
        vec3(0.0, 0.0, 20.0),
        vec3(0.0, 0.0, range),
        vec3(0.0, 1.5, 12.0),
        vec3(0.0, -1.5, 12.0),
        vec3(0.0, 1.5, 6.0),
    ] {
        let mut transform = scene.world_transform(target);
        transform.position = at;
        scene.set_world_transform(target, transform.matrix());
        assert!(hits(&mut scene, shooter, target, at), "at {at:?}");
    }
    // Beside it is a miss.
    let beside = vec3(2.0, 0.0, 12.0);
    let mut transform = scene.world_transform(target);
    transform.position = beside;
    scene.set_world_transform(target, transform.matrix());
    assert!(!hits(&mut scene, shooter, target, beside));
}

#[test]
fn a_tanks_shot_hits_a_practice_target_and_a_sentry() {
    let (mut scene, shooter, _, _assets) = two_tanks(vec3(50.0, 0.0, 50.0));
    // Both stand half a metre above the ground in the arena.
    for hit_radius in [1.0, 1.25] {
        let target = scene.create(None, None);
        scene.add_component(target, ComponentHealth::default());
        scene.add_component(
            target,
            ComponentProjectileTarget {
                hit_radius,
                ..Default::default()
            },
        );
        for distance in [4.0, 12.0, 40.0] {
            let at = Transform::from_xyz(0.0, 0.5, distance);
            scene.set_world_transform(target, at.matrix());
            let _ =
                scene.write_component::<ComponentHealth, _>(target, ComponentHealth::restore_full);
            let ground = vec3(0.0, 0.0, distance);
            assert!(
                hits(&mut scene, shooter, target, ground),
                "radius {hit_radius} at {distance}"
            );
        }
        scene.delete(target);
        scene.flush_deletes();
    }
}
