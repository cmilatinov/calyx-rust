use super::{advance_speed, resolve_hull_movement, turn_hull};
use crate::collision::TANK_BLOCKER;
use crate::tank::ComponentTankController;
use calyx_engine::component::{
    ColliderShape, CollisionGroups, ComponentCollider, ComponentRigidBody,
};
use calyx_engine::math::Transform;
use nalgebra::UnitQuaternion;
use nalgebra_glm::vec3;
use rapier3d::dynamics::RigidBodyType;

#[test]
fn hull_movement_stops_before_middle_cover() {
    let mut scene = calyx_engine::test_support::test_scene();
    add_fixed_cube(&mut scene, vec3(0.0, 1.0, 3.0), vec3(1.0, 1.0, 1.0));
    scene.prepare();

    let movement = resolve_hull_movement(
        &scene,
        &Transform::from_xyz(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 4.0),
    );

    assert!(movement.z > 0.9);
    assert!(movement.z < 1.0);
}

#[test]
fn hull_cannot_drive_into_a_tank_blocker() {
    let mut scene = calyx_engine::test_support::test_scene();
    add_fixed_box(
        &mut scene,
        vec3(0.0, 1.0, 3.0),
        vec3(4.0, 1.0, 1.0),
        TANK_BLOCKER,
    );
    scene.prepare();

    let movement = resolve_hull_movement(
        &scene,
        &Transform::from_xyz(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 4.0),
    );
    assert!(movement.z > 0.9, "movement: {movement:?}");
    assert!(movement.z < 1.0, "the blocker stops the hull: {movement:?}");

    // Nor can the hull turn its corners into it.
    let mut transform = Transform::from_xyz(0.0, 0.0, 0.95);
    assert!(!turn_hull(
        &scene,
        &mut transform,
        std::f32::consts::FRAC_PI_4
    ));
}

#[test]
fn diagonal_hull_movement_slides_along_wall() {
    let mut scene = calyx_engine::test_support::test_scene();
    add_fixed_cube(&mut scene, vec3(2.0, 1.0, 0.0), vec3(0.5, 1.0, 10.0));
    scene.prepare();

    let movement = resolve_hull_movement(
        &scene,
        &Transform::from_xyz(0.0, 0.0, 0.0),
        vec3(3.0, 0.0, 2.0),
    );

    assert!(movement.x > 0.7);
    assert!(movement.x < 0.75);
    assert!(movement.z > 1.9);
}

#[test]
fn yawed_hull_slides_along_wall_using_world_normal() {
    let mut scene = calyx_engine::test_support::test_scene();
    add_fixed_cube(&mut scene, vec3(2.0, 1.0, 0.0), vec3(0.5, 1.0, 10.0));
    scene.prepare();
    let mut transform = Transform::from_xyz(0.0, 0.0, 0.0);
    transform.rotation = UnitQuaternion::from_euler_angles(0.0, std::f32::consts::FRAC_PI_2, 0.0);

    let movement = resolve_hull_movement(&scene, &transform, vec3(3.0, 0.0, 2.0));

    assert!(movement.x > 0.45, "movement: {movement:?}");
    assert!(movement.x < 0.5, "movement: {movement:?}");
    assert!(movement.z > 1.9, "movement: {movement:?}");
}

#[test]
fn hull_movement_ignores_projectile_colliders() {
    let mut scene = calyx_engine::test_support::test_scene();
    let projectile = scene.create(None, None);
    scene.set_transform(projectile, &Transform::from_xyz(0.0, 0.75, 2.0).matrix());
    scene.add_component(
        projectile,
        ComponentRigidBody {
            gravity_scale: 0.0,
            ..Default::default()
        },
    );
    scene.add_component(
        projectile,
        ComponentCollider {
            shape: ColliderShape::Sphere { radius: 0.18 },
            ..Default::default()
        },
    );
    scene.prepare();

    let movement = resolve_hull_movement(
        &scene,
        &Transform::from_xyz(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 4.0),
    );

    assert!((movement.z - 4.0).abs() < 1e-4, "movement: {movement:?}");
}

#[test]
fn hull_does_not_turn_its_corners_into_a_wall() {
    let mut scene = calyx_engine::test_support::test_scene();
    // The wall face sits at x = 0.8, just clear of the hull's 0.75 half
    // width; a quarter turn would swing the 1.0 half length into it.
    add_fixed_cube(&mut scene, vec3(1.3, 1.0, 0.0), vec3(0.5, 1.0, 10.0));
    scene.prepare();
    let mut transform = Transform::from_xyz(0.0, 0.0, 0.0);

    assert!(!turn_hull(
        &scene,
        &mut transform,
        std::f32::consts::FRAC_PI_2
    ));
    assert_eq!(transform.rotation, UnitQuaternion::identity());

    let mut open_transform = Transform::from_xyz(-5.0, 0.0, 0.0);
    assert!(turn_hull(
        &scene,
        &mut open_transform,
        std::f32::consts::FRAC_PI_2
    ));
}

#[test]
fn throttle_accelerates_to_top_speed_and_coasting_stops() {
    let controller = ComponentTankController::default();
    let to_top = controller.move_speed / controller.acceleration;

    let (speed, distance) = advance_speed(0.0, 1.0, &controller, to_top * 0.5);
    assert!((speed - controller.move_speed * 0.5).abs() < 1e-4);
    assert!((distance - controller.move_speed * 0.5 * to_top * 0.25).abs() < 1e-4);

    let (speed, distance) = advance_speed(0.0, 1.0, &controller, to_top + 1.0);
    assert_eq!(speed, controller.move_speed);
    assert!((distance - (controller.move_speed * (to_top * 0.5 + 1.0))).abs() < 1e-3);

    let (speed, _) = advance_speed(0.0, -1.0, &controller, 10.0);
    assert_eq!(speed, -controller.reverse_speed);

    let to_rest = controller.move_speed / controller.friction;
    let (speed, distance) = advance_speed(controller.move_speed, 0.0, &controller, 10.0);
    assert_eq!(speed, 0.0);
    assert!((distance - controller.move_speed * to_rest * 0.5).abs() < 1e-3);
}

#[test]
fn reverse_throttle_brakes_then_reverses() {
    let controller = ComponentTankController::default();
    let to_rest = controller.move_speed / controller.braking;

    let (speed, distance) = advance_speed(controller.move_speed, -1.0, &controller, to_rest);
    assert!(speed.abs() < 1e-4);
    assert!((distance - controller.move_speed * to_rest * 0.5).abs() < 1e-4);

    let (speed, _) = advance_speed(controller.move_speed, -1.0, &controller, to_rest + 0.1);
    assert!((speed + controller.acceleration * 0.1).abs() < 1e-3);
}

#[test]
fn speed_does_not_depend_on_how_time_is_split() {
    let controller = ComponentTankController::default();
    let inputs = [(1.0, 0.8), (-1.0, 0.7), (0.0, 1.0), (-1.0, 0.4), (1.0, 0.6)];
    let drive = |frames_per_second: usize| {
        let dt = 1.0 / frames_per_second as f32;
        let mut speed = 0.0;
        let mut distance = 0.0;
        for (throttle, duration) in inputs {
            for _ in 0..(duration * frames_per_second as f32).round() as usize {
                let (next, step) = advance_speed(speed, throttle, &controller, dt);
                speed = next;
                distance += step;
            }
        }
        (speed, distance)
    };

    let (slow_speed, slow_distance) = drive(30);
    let (fast_speed, fast_distance) = drive(240);
    assert!((slow_speed - fast_speed).abs() < 1e-3);
    assert!((slow_distance - fast_distance).abs() < 1e-3);
}

#[test]
fn hull_drives_through_brush() {
    let mut scene = calyx_engine::test_support::test_scene();
    add_fixed_box(
        &mut scene,
        vec3(0.0, 0.75, 3.0),
        vec3(2.0, 0.75, 1.0),
        crate::collision::BRUSH,
    );
    scene.prepare();
    let movement = resolve_hull_movement(
        &scene,
        &Transform::from_xyz(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 4.0),
    );
    assert_eq!(movement, vec3(0.0, 0.0, 4.0), "brush is not cover");
    let mut transform = Transform::from_xyz(0.0, 0.0, 3.0);
    assert!(turn_hull(&scene, &mut transform, 1.0), "nor stops a turn");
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
