use crate::component::{
    ColliderShape, CollisionGroups, ComponentCollider, ComponentRigidBody, RigidBodyType,
};
use crate::core::Time;
use crate::math::Transform;
use crate::physics::{PhysicsConfiguration, PhysicsContext, PhysicsQuery};
use crate::test_support::test_scene;
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec3, Vec3};
use rapier3d::dynamics::RigidBodyActivation;
use rapier3d::prelude::SharedShape;

fn time_with_delta(dt: f32) -> Time {
    let mut time = Time::new(120.0);
    time.delta_time = dt;
    time.time_scale = 1.0;
    time
}

#[test]
fn prepare_registers_rigid_body() {
    let mut scene = test_scene();
    let go = scene.create(None, None);
    scene.add_component(go, ComponentRigidBody::default());

    scene.prepare();

    assert!(!scene.physics().bodies.is_empty());
}

#[test]
fn prepare_registers_collider() {
    let mut scene = test_scene();
    let go = scene.create(None, None);
    scene.add_component(go, ComponentRigidBody::default());
    scene.add_component(go, ComponentCollider::default());

    scene.prepare();

    assert!(!scene.physics().colliders.is_empty());
}

#[test]
fn prepare_removes_deleted_physics_objects() {
    let mut scene = test_scene();
    let go = scene.create(None, None);
    scene.add_component(go, ComponentRigidBody::default());
    scene.add_component(go, ComponentCollider::default());
    scene.prepare();

    assert_eq!(scene.physics().bodies.len(), 1);
    assert_eq!(scene.physics().colliders.len(), 1);
    assert!(scene.physics().entity_rigid_body.contains_key(&go.entity()));
    assert!(scene.physics().entity_collider.contains_key(&go.entity()));

    scene.delete(go);
    scene.prepare();

    assert_eq!(scene.physics().bodies.len(), 0);
    assert_eq!(scene.physics().colliders.len(), 0);
    assert!(!scene.physics().entity_rigid_body.contains_key(&go.entity()));
    assert!(!scene.physics().entity_collider.contains_key(&go.entity()));
    assert!(scene.physics().collider_object.is_empty());
}

#[test]
fn dynamic_body_falls_under_gravity() {
    let mut scene = test_scene();
    let go = scene.create(None, None);

    scene.set_transform(go, &nalgebra_glm::translation(&Vec3::new(0.0, 10.0, 0.0)));
    scene.add_component(
        go,
        ComponentRigidBody {
            ty: RigidBodyType::Dynamic,
            ..Default::default()
        },
    );
    scene.add_component(
        go,
        ComponentCollider {
            shape: ColliderShape::Sphere { radius: 0.5 },
            ..Default::default()
        },
    );

    scene.prepare();

    let time = time_with_delta(1.0 / 60.0);
    let config = PhysicsConfiguration::default();

    // Step multiple frames to accumulate movement
    for _ in 0..60 {
        PhysicsContext::update(&mut scene, &time, &config);
    }

    let pos = scene.world_transform(go).position;
    assert!(pos.y < 10.0, "body should have fallen, y={}", pos.y);
}

#[test]
fn static_body_does_not_move() {
    let mut scene = test_scene();
    let go = scene.create(None, None);

    scene.set_transform(go, &nalgebra_glm::translation(&Vec3::new(0.0, 5.0, 0.0)));
    scene.add_component(
        go,
        ComponentRigidBody {
            ty: RigidBodyType::Fixed,
            ..Default::default()
        },
    );
    scene.add_component(
        go,
        ComponentCollider {
            shape: ColliderShape::Cuboid {
                half_extents: Vec3::new(5.0, 0.5, 5.0),
            },
            ..Default::default()
        },
    );

    scene.prepare();

    let time = time_with_delta(1.0 / 60.0);
    let config = PhysicsConfiguration::default();

    for _ in 0..60 {
        PhysicsContext::update(&mut scene, &time, &config);
    }

    let pos = scene.world_transform(go).position;
    assert!(
        (pos.y - 5.0).abs() < 1e-5,
        "static body should not move, y={}",
        pos.y
    );
}

#[test]
fn collider_attached_to_parent_rigid_body() {
    let mut scene = test_scene();
    let parent = scene.create(None, None);
    let child = scene.create(None, Some(parent));

    scene.add_component(parent, ComponentRigidBody::default());
    scene.add_component(child, ComponentCollider::default());

    scene.prepare();

    assert!(!scene.physics().bodies.is_empty());
    assert!(!scene.physics().colliders.is_empty());
}

#[test]
fn moving_transform_syncs_to_rapier() {
    let mut scene = test_scene();
    let go = scene.create(None, None);
    scene.add_component(
        go,
        ComponentRigidBody {
            ty: RigidBodyType::Fixed,
            ..Default::default()
        },
    );

    // Initial prepare registers the body
    scene.prepare();
    let entity = go.entity();
    let handle = *scene.physics().entity_rigid_body.get(&entity).unwrap();
    let pos = *scene.physics().bodies[handle].translation();
    assert!((pos.y - 0.0).abs() < 1e-5);

    // Move the game object (simulating editor gizmo drag)
    scene.set_transform(go, &nalgebra_glm::translation(&Vec3::new(0.0, 7.0, 0.0)));

    // Next prepare should sync the new position to rapier
    scene.prepare();
    let pos = *scene.physics().bodies[handle].translation();
    assert!(
        (pos.y - 7.0).abs() < 1e-5,
        "rapier body should be at y=7, got y={}",
        pos.y
    );
}

#[test]
fn moving_dynamic_transform_syncs_to_rapier() {
    let mut scene = test_scene();
    let go = scene.create(None, None);
    let rotation = UnitQuaternion::from_euler_angles(0.0, 0.75, 0.0);
    scene.set_world_transform(
        go,
        Transform::from_components(Vec3::zeros(), rotation, vec3(1.0, 1.0, 1.0)).matrix(),
    );
    scene.add_component(
        go,
        ComponentRigidBody {
            ty: RigidBodyType::Dynamic,
            ..Default::default()
        },
    );

    scene.prepare();
    let entity = go.entity();
    let handle = *scene.physics().entity_rigid_body.get(&entity).unwrap();
    let pos = *scene.physics().bodies[handle].translation();
    assert!((pos.y - 0.0).abs() < 1e-5);

    let mut moved = scene.world_transform(go);
    moved.position = Vec3::new(0.0, 7.0, 0.0);
    scene.set_world_transform(go, moved.matrix());

    scene.prepare();
    let pos = *scene.physics().bodies[handle].translation();
    let body_rotation = scene.physics().bodies[handle].rotation();
    assert!(
        (pos.y - 7.0).abs() < 1e-5,
        "dynamic rapier body should be at y=7 after an explicit transform edit, got y={}",
        pos.y
    );
    assert!(body_rotation.angle_to(&rotation) < 1e-5);

    let time = time_with_delta(0.0);
    let config = PhysicsConfiguration::default();
    PhysicsContext::update(&mut scene, &time, &config);
    let pos = scene.world_transform(go).position;
    let updated_rotation = scene.world_transform(go).rotation;
    assert!(
        (pos.y - 7.0).abs() < 1e-5,
        "dynamic scene transform should not be reset by a stale rapier pose, got y={}",
        pos.y
    );
    assert!(updated_rotation.angle_to(&rotation) < 1e-5);
}

#[test]
fn constructed_body_and_collider_match_transform_rotation() {
    let rotation = UnitQuaternion::from_euler_angles(0.3, 0.75, -0.5);
    let transform = Transform::from_components(vec3(1.0, 2.0, 3.0), rotation, vec3(1.0, 1.0, 1.0));

    let body =
        PhysicsContext::rigid_body_from_component(&transform, &ComponentRigidBody::default(), true);
    let collider = PhysicsContext::collider_from_component(
        &transform,
        SharedShape::ball(1.0),
        &ComponentCollider::default(),
        true,
    );

    assert!(body.rotation().angle_to(&rotation) < 1e-5);
    assert!(collider.rotation().angle_to(&rotation) < 1e-5);
}

#[test]
fn cuboid_collider_shape() {
    let mut scene = test_scene();
    let go = scene.create(None, None);
    scene.add_component(go, ComponentRigidBody::default());
    scene.add_component(
        go,
        ComponentCollider {
            shape: ColliderShape::Cuboid {
                half_extents: Vec3::new(1.0, 2.0, 3.0),
            },
            ..Default::default()
        },
    );

    scene.prepare();

    assert_eq!(scene.physics().colliders.len(), 1);
}

#[test]
fn a_colliders_bounds_follow_its_object() {
    let mut scene = test_scene();
    let object = scene.create(None, None);
    assert!(scene.physics().collider_bounds(object).is_none());
    scene.add_component(
        object,
        ComponentCollider {
            shape: ColliderShape::Cuboid {
                half_extents: vec3(1.0, 2.0, 3.0),
            },
            ..Default::default()
        },
    );
    scene.set_transform(object, &Transform::from_xyz(10.0, 0.0, 0.0).matrix());
    scene.prepare();
    let (least, greatest) = scene.physics().collider_bounds(object).unwrap();
    assert!((least - vec3(9.0, -2.0, -3.0)).norm() < 1e-4);
    assert!((greatest - vec3(11.0, 2.0, 3.0)).norm() < 1e-4);
}

#[test]
fn raycast_hits_collider_object() {
    let mut scene = test_scene();
    let target = scene.create(None, None);
    scene.set_transform(
        target,
        &nalgebra_glm::translation(&Vec3::new(0.0, 0.0, 5.0)),
    );
    scene.add_component(
        target,
        ComponentRigidBody {
            ty: RigidBodyType::Fixed,
            ..Default::default()
        },
    );
    scene.add_component(
        target,
        ComponentCollider {
            shape: ColliderShape::Sphere { radius: 0.5 },
            ..Default::default()
        },
    );

    scene.prepare();

    let hit = scene
        .physics()
        .cast_ray(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            10.0,
            true,
            PhysicsQuery::default(),
        )
        .expect("ray should hit the target sphere");

    assert_eq!(hit.object, target);
    assert!(
        (hit.distance - 4.5).abs() < 1e-4,
        "unexpected distance {}",
        hit.distance
    );
    assert!(
        (hit.point.z - 4.5).abs() < 1e-4,
        "unexpected hit point {:?}",
        hit.point
    );
}

#[test]
fn shape_cast_hits_collider_object() {
    let mut scene = test_scene();
    let target = scene.create(None, None);
    scene.set_transform(
        target,
        &nalgebra_glm::translation(&Vec3::new(0.0, 0.0, 5.0)),
    );
    scene.add_component(
        target,
        ComponentRigidBody {
            ty: RigidBodyType::Fixed,
            ..Default::default()
        },
    );
    scene.add_component(
        target,
        ComponentCollider {
            shape: ColliderShape::Sphere { radius: 0.5 },
            ..Default::default()
        },
    );

    scene.prepare();

    let hit = scene
        .physics()
        .cast_shape(
            ColliderShape::Sphere { radius: 0.5 },
            Vec3::new(0.0, 0.0, 0.0),
            UnitQuaternion::identity(),
            Vec3::new(0.0, 0.0, 10.0),
            1.0,
            PhysicsQuery::default(),
        )
        .expect("shape cast should hit the target sphere");

    assert_eq!(hit.object, target);
    assert!(
        (hit.time_of_impact - 0.4).abs() < 1e-4,
        "unexpected time of impact {}",
        hit.time_of_impact
    );
}

#[test]
fn collision_events_generated_on_contact() {
    let mut scene = test_scene();

    // Create a dynamic sphere that will fall onto a static floor.
    // Rigid body on parent, collider on child — matches engine convention.
    let ball = scene.create(None, None);
    scene.set_transform(ball, &nalgebra_glm::translation(&Vec3::new(0.0, 2.0, 0.0)));
    scene.add_component(
        ball,
        ComponentRigidBody {
            ty: RigidBodyType::Dynamic,
            ..Default::default()
        },
    );
    let ball_col = scene.create(None, Some(ball));
    scene.add_component(
        ball_col,
        ComponentCollider {
            shape: ColliderShape::Sphere { radius: 0.5 },
            ..Default::default()
        },
    );

    let floor = scene.create(None, None);
    scene.set_transform(floor, &nalgebra_glm::translation(&Vec3::new(0.0, 0.0, 0.0)));
    scene.add_component(
        floor,
        ComponentRigidBody {
            ty: RigidBodyType::Fixed,
            ..Default::default()
        },
    );
    let floor_col = scene.create(None, Some(floor));
    scene.add_component(
        floor_col,
        ComponentCollider {
            shape: ColliderShape::Cuboid {
                half_extents: Vec3::new(10.0, 0.1, 10.0),
            },
            ..Default::default()
        },
    );

    scene.prepare();

    let time = time_with_delta(1.0 / 60.0);
    let config = PhysicsConfiguration::default();

    let mut found_start = false;
    // Step enough frames for the ball to fall and hit the floor.
    for _ in 0..120 {
        PhysicsContext::update(&mut scene, &time, &config);
        if scene.physics().events.started(ball_col).count() > 0 {
            found_start = true;
        }
    }
    assert!(
        found_start,
        "expected a collision-start event between ball and floor"
    );
}

#[test]
fn collision_events_cleared_each_step() {
    let mut scene = test_scene();
    let go = scene.create(None, None);
    scene.add_component(go, ComponentRigidBody::default());
    scene.add_component(go, ComponentCollider::default());
    scene.prepare();

    let time = time_with_delta(1.0 / 60.0);
    let config = PhysicsConfiguration::default();

    // Step once — events should be empty (no contacts).
    PhysicsContext::update(&mut scene, &time, &config);
    assert!(
        scene.physics().events.collisions().is_empty(),
        "no collisions expected for a single isolated object"
    );
}

#[test]
fn involves_filter_returns_matching_events() {
    let mut scene = test_scene();

    let a = scene.create(None, None);
    scene.set_transform(a, &nalgebra_glm::translation(&Vec3::new(0.0, 2.0, 0.0)));
    scene.add_component(
        a,
        ComponentRigidBody {
            ty: RigidBodyType::Dynamic,
            ..Default::default()
        },
    );
    let a_col = scene.create(None, Some(a));
    scene.add_component(
        a_col,
        ComponentCollider {
            shape: ColliderShape::Sphere { radius: 0.5 },
            ..Default::default()
        },
    );

    let b = scene.create(None, None);
    scene.add_component(
        b,
        ComponentRigidBody {
            ty: RigidBodyType::Fixed,
            ..Default::default()
        },
    );
    let b_col = scene.create(None, Some(b));
    scene.add_component(
        b_col,
        ComponentCollider {
            shape: ColliderShape::Cuboid {
                half_extents: Vec3::new(10.0, 0.1, 10.0),
            },
            ..Default::default()
        },
    );

    scene.prepare();

    let time = time_with_delta(1.0 / 60.0);
    let config = PhysicsConfiguration::default();

    let mut found_via_involves = false;
    for _ in 0..120 {
        PhysicsContext::update(&mut scene, &time, &config);
        if scene.physics().events.started(a_col).count() > 0 {
            found_via_involves = true;
        }
    }
    assert!(
        found_via_involves,
        "involves() should find events for collider a_col"
    );
}

#[test]
fn child_of_dynamic_body_follows_it_after_update() {
    let mut scene = test_scene();
    let body = scene.create(None, None);
    let child = scene.create(None, Some(body));
    scene.set_transform(body, &nalgebra_glm::translation(&Vec3::new(0.0, 10.0, 0.0)));
    scene.set_transform(child, &nalgebra_glm::translation(&Vec3::new(1.0, 0.0, 0.0)));
    scene.add_component(
        body,
        ComponentRigidBody {
            ty: RigidBodyType::Dynamic,
            ..Default::default()
        },
    );
    scene.add_component(
        body,
        ComponentCollider {
            shape: ColliderShape::Sphere { radius: 0.5 },
            ..Default::default()
        },
    );
    scene.prepare();
    // Cache the child's world transform before physics moves the body.
    assert!((scene.world_transform(child).position.y - 10.0).abs() < 1e-5);

    let time = time_with_delta(1.0 / 60.0);
    let config = PhysicsConfiguration::default();
    for _ in 0..30 {
        PhysicsContext::update(&mut scene, &time, &config);
    }

    let body_world = scene.world_transform(body).position;
    let child_world = scene.world_transform(child).position;
    assert!(body_world.y < 10.0, "body should fall, y={}", body_world.y);
    assert!(
        (child_world - (body_world + Vec3::new(1.0, 0.0, 0.0))).norm() < 1e-4,
        "child {child_world:?} should follow body {body_world:?}"
    );
}

#[test]
fn prepare_removes_body_when_rigid_body_component_removed() {
    let mut scene = test_scene();
    let go = scene.create(None, None);
    scene.add_component(go, ComponentRigidBody::default());
    scene.add_component(go, ComponentCollider::default());
    scene.prepare();
    assert_eq!(scene.physics().bodies.len(), 1);

    scene.remove_component::<ComponentRigidBody>(go);
    scene.prepare();

    assert_eq!(scene.physics().bodies.len(), 0);
    assert!(!scene.physics().entity_rigid_body.contains_key(&go.entity()));
    // The collider survives, detached, and is now a standalone collider.
    assert_eq!(scene.physics().colliders.len(), 1);
    let handle = scene.physics().entity_collider[&go.entity()];
    assert!(scene.physics().colliders[handle].parent().is_none());
}

#[test]
fn prepare_attaches_a_collider_to_the_body_it_has_now() {
    let mut scene = test_scene();
    let [first, second] = [1.0, 5.0].map(|x| {
        let body = scene.create(None, None);
        scene.set_transform(body, &nalgebra_glm::translation(&Vec3::new(x, 0.0, 0.0)));
        body
    });
    let object = scene.create(None, Some(first));
    scene.add_component(object, ComponentCollider::default());
    let parent = |scene: &mut crate::scene::Scene| {
        scene.prepare();
        let physics = scene.physics();
        let collider = &physics.colliders[physics.entity_collider[&object.entity()]];
        let parent = collider.parent();
        // The collider stays on its object, whatever body holds it.
        let x = collider.translation().x;
        let expected = scene.world_transform(object).position.x;
        assert!((x - expected).abs() < 1e-5, "{x} is not {expected}");
        parent
    };
    assert_eq!(parent(&mut scene), None);

    scene.add_component(first, ComponentRigidBody::default());
    let body = parent(&mut scene);
    assert_eq!(
        body,
        Some(scene.physics().entity_rigid_body[&first.entity()])
    );

    scene.add_component(second, ComponentRigidBody::default());
    scene.set_parent(object, Some(second)).unwrap();
    let body = parent(&mut scene);
    assert_eq!(
        body,
        Some(scene.physics().entity_rigid_body[&second.entity()])
    );

    scene.set_parent(object, None).unwrap();
    assert_eq!(parent(&mut scene), None);
}

#[test]
fn a_resting_body_falls_once_its_collider_moves_off_it() {
    let mut scene = test_scene();
    let floor = scene.create(None, None);
    scene.add_component(floor, ComponentCollider::default());
    let body = scene.create(None, None);
    scene.set_transform(body, &nalgebra_glm::translation(&Vec3::new(0.0, 1.1, 0.0)));
    scene.add_component(body, ComponentRigidBody::default());
    let foot = scene.create(None, Some(body));
    scene.add_component(foot, ComponentCollider::default());
    scene.prepare();
    let time = time_with_delta(1.0 / 60.0);
    let config = PhysicsConfiguration::default();
    for _ in 0..300 {
        PhysicsContext::update(&mut scene, &time, &config);
    }
    let handle = scene.physics().entity_rigid_body[&body.entity()];
    assert!(scene.physics().bodies[handle].is_sleeping());
    let rest = scene.world_transform(body).position.y;

    scene.set_parent(foot, None).unwrap();
    scene.prepare();
    for _ in 0..60 {
        PhysicsContext::update(&mut scene, &time, &config);
    }
    let fallen = rest - scene.world_transform(body).position.y;
    assert!(fallen > 1.0, "fell {fallen} from {rest}");
}

#[test]
fn prepare_removes_collider_when_collider_component_removed() {
    let mut scene = test_scene();
    let go = scene.create(None, None);
    scene.add_component(go, ComponentRigidBody::default());
    scene.add_component(go, ComponentCollider::default());
    scene.prepare();
    assert_eq!(scene.physics().colliders.len(), 1);

    scene.remove_component::<ComponentCollider>(go);
    scene.prepare();

    assert_eq!(scene.physics().colliders.len(), 0);
    assert!(!scene.physics().entity_collider.contains_key(&go.entity()));
    assert!(scene.physics().collider_object.is_empty());
    assert_eq!(scene.physics().bodies.len(), 1);
}

/// Builds a dynamic ball above a fixed floor and returns `(ball, floor_col)`.
fn ball_over_floor(
    scene: &mut crate::scene::Scene,
    floor_enabled: bool,
) -> (crate::scene::GameObject, crate::scene::GameObject) {
    let ball = scene.create(None, None);
    scene.set_transform(ball, &nalgebra_glm::translation(&Vec3::new(0.0, 2.0, 0.0)));
    scene.add_component(
        ball,
        ComponentRigidBody {
            ty: RigidBodyType::Dynamic,
            ..Default::default()
        },
    );
    let ball_col = scene.create(None, Some(ball));
    scene.add_component(
        ball_col,
        ComponentCollider {
            shape: ColliderShape::Sphere { radius: 0.5 },
            ..Default::default()
        },
    );

    let floor = scene.create(None, None);
    scene.add_component(
        floor,
        ComponentRigidBody {
            ty: RigidBodyType::Fixed,
            ..Default::default()
        },
    );
    let floor_col = scene.create(None, Some(floor));
    scene.add_component(
        floor_col,
        ComponentCollider {
            shape: ColliderShape::Cuboid {
                half_extents: Vec3::new(10.0, 0.1, 10.0),
            },
            ..Default::default()
        },
    );
    scene.set_component_enabled::<ComponentCollider>(floor_col, floor_enabled);
    (ball, floor_col)
}

fn step(scene: &mut crate::scene::Scene, frames: usize) {
    let time = time_with_delta(1.0 / 60.0);
    let config = PhysicsConfiguration::default();
    for _ in 0..frames {
        PhysicsContext::update(scene, &time, &config);
    }
}

#[test]
fn disabled_collider_lets_bodies_pass_through() {
    let mut scene = test_scene();
    let (ball, floor_col) = ball_over_floor(&mut scene, false);
    scene.prepare();

    let handle = scene.physics().entity_collider[&floor_col.entity()];
    assert!(!scene.physics().colliders[handle].is_enabled());

    step(&mut scene, 120);

    let y = scene.world_transform(ball).position.y;
    assert!(y < -1.0, "ball should fall through a disabled floor, y={y}");
}

#[test]
fn enabled_collider_stops_bodies() {
    let mut scene = test_scene();
    let (ball, _) = ball_over_floor(&mut scene, true);
    scene.prepare();

    step(&mut scene, 120);

    let y = scene.world_transform(ball).position.y;
    assert!(y > 0.0, "ball should rest on an enabled floor, y={y}");
}

#[test]
fn toggling_collider_enabled_applies_to_physics() {
    let mut scene = test_scene();
    let (ball, floor_col) = ball_over_floor(&mut scene, true);
    scene.prepare();
    step(&mut scene, 120);
    assert!(scene.world_transform(ball).position.y > 0.0);

    assert!(scene.set_component_enabled::<ComponentCollider>(floor_col, false));
    scene.prepare();
    let handle = scene.physics().entity_collider[&floor_col.entity()];
    assert!(!scene.physics().colliders[handle].is_enabled());

    step(&mut scene, 120);
    let y = scene.world_transform(ball).position.y;
    assert!(
        y < -1.0,
        "ball should fall once the floor is disabled, y={y}"
    );

    assert!(scene.set_component_enabled::<ComponentCollider>(floor_col, true));
    scene.prepare();
    assert!(scene.physics().colliders[handle].is_enabled());
}

#[test]
fn queries_miss_a_collider_from_the_step_after_it_is_disabled() {
    let mut scene = test_scene();
    let (_, floor_col) = ball_over_floor(&mut scene, true);
    let floor_below = |scene: &crate::scene::Scene| {
        let at = Vec3::new(5.0, 1.0, 0.0);
        let down = Vec3::new(0.0, -1.0, 0.0);
        let hit = scene
            .physics()
            .cast_ray(at, down, 5.0, true, PhysicsQuery::default());
        hit.is_some()
    };
    scene.prepare();
    step(&mut scene, 2);
    assert!(floor_below(&scene));

    assert!(scene.set_component_enabled::<ComponentCollider>(floor_col, false));
    scene.prepare();
    assert!(!floor_below(&scene));
    step(&mut scene, 1);
    assert!(!floor_below(&scene));

    assert!(scene.set_component_enabled::<ComponentCollider>(floor_col, true));
    scene.prepare();
    step(&mut scene, 1);
    assert!(floor_below(&scene));
}

/// Builds a dynamic body with a unit sphere collider on the same object and
/// syncs it into the physics world.
fn synced_body(scene: &mut crate::scene::Scene) -> crate::scene::GameObject {
    let go = scene.create(None, None);
    scene.add_component(
        go,
        ComponentRigidBody {
            ty: RigidBodyType::Dynamic,
            ..Default::default()
        },
    );
    scene.add_component(
        go,
        ComponentCollider {
            shape: ColliderShape::Sphere { radius: 1.0 },
            ..Default::default()
        },
    );
    scene.prepare();
    go
}

fn collider_radius(scene: &crate::scene::Scene, go: crate::scene::GameObject) -> f32 {
    let handle = scene.physics().entity_collider[&go.entity()];
    scene.physics().colliders[handle]
        .shape()
        .as_ball()
        .expect("collider should be a ball")
        .radius
}

fn body_type(
    scene: &crate::scene::Scene,
    go: crate::scene::GameObject,
) -> rapier3d::dynamics::RigidBodyType {
    let handle = scene.physics().entity_rigid_body[&go.entity()];
    scene.physics().bodies[handle].body_type()
}

/// Syncs physics and asserts the edits every write-path test makes, a
/// radius of 2.5 and a fixed body, reached the physics world.
fn assert_resized_and_fixed(scene: &mut crate::scene::Scene, go: crate::scene::GameObject) {
    scene.prepare();
    assert_eq!(collider_radius(scene, go), 2.5);
    assert_eq!(body_type(scene, go), RigidBodyType::Fixed.into());
}

#[test]
fn write_component_edits_reach_physics() {
    let mut scene = test_scene();
    let go = synced_body(&mut scene);

    scene.write_component::<ComponentCollider, _>(go, |c| {
        c.shape = ColliderShape::Sphere { radius: 2.5 }
    });
    scene.write_component::<ComponentRigidBody, _>(go, |c| c.ty = RigidBodyType::Fixed);

    assert_resized_and_fixed(&mut scene, go);
}

#[test]
fn inspector_edits_reach_physics() {
    let mut scene = test_scene();
    let go = synced_body(&mut scene);

    // The inspector edits a component through `edit_component_dyn`, with a
    // registry prototype as the type-erased handle.
    scene.edit_component_dyn(go, &ComponentCollider::default(), |instance, _| {
        let c = instance
            .as_reflect_mut()
            .downcast_mut::<ComponentCollider>()
            .expect("instance should be a collider");
        c.shape = ColliderShape::Sphere { radius: 2.5 };
        crate::scene::ComponentEdit {
            value: (),
            written: true,
        }
    });
    scene.edit_component_dyn(go, &ComponentRigidBody::default(), |instance, _| {
        let c = instance
            .as_reflect_mut()
            .downcast_mut::<ComponentRigidBody>()
            .expect("instance should be a rigid body");
        c.ty = RigidBodyType::Fixed;
        crate::scene::ComponentEdit {
            value: (),
            written: true,
        }
    });

    assert_resized_and_fixed(&mut scene, go);
}

/// Writes `value` at `path` inside `prototype`'s component on `go` by
/// deserializing the component in place, as the editor's undo does.
fn restore_value(
    scene: &mut crate::scene::Scene,
    go: crate::scene::GameObject,
    prototype: &dyn crate::component::Component,
    path: &[&str],
    value: serde_json::Value,
) {
    let restored = scene.write_component_dyn(go, prototype, |instance| {
        let mut serialized = instance.serialize().expect("component serializes");
        let mut target = &mut serialized;
        for segment in path {
            target = &mut target[*segment];
        }
        *target = value;
        instance.deserialize_in_place(&serialized)
    });
    assert_eq!(restored, Some(true));
}

#[test]
fn undo_restores_reach_physics() {
    let mut scene = test_scene();
    let go = synced_body(&mut scene);
    let fixed = serde_json::to_value(RigidBodyType::Fixed).expect("body type serializes");

    restore_value(
        &mut scene,
        go,
        &ComponentCollider::default(),
        &["shape", "Sphere", "radius"],
        serde_json::json!(2.5),
    );
    restore_value(
        &mut scene,
        go,
        &ComponentRigidBody::default(),
        &["ty"],
        fixed,
    );

    assert_resized_and_fixed(&mut scene, go);
}

#[test]
fn write_after_sync_applies_on_next_sync() {
    let mut scene = test_scene();
    let go = synced_body(&mut scene);
    step(&mut scene, 1);

    scene.write_component::<ComponentCollider, _>(go, |c| {
        c.shape = ColliderShape::Sphere { radius: 2.5 }
    });
    scene.write_component::<ComponentRigidBody, _>(go, |c| c.ty = RigidBodyType::Fixed);
    step(&mut scene, 1);
    assert_eq!(collider_radius(&scene, go), 1.0);

    assert_resized_and_fixed(&mut scene, go);
}

#[test]
fn sync_does_not_record_its_own_writes() {
    let mut scene = test_scene();
    synced_body(&mut scene);

    assert!(scene.take_writes::<ComponentRigidBody>().is_empty());
    assert!(scene.take_writes::<ComponentCollider>().is_empty());
}

#[test]
fn can_sleep_toggle_restores_sleep_thresholds() {
    let mut scene = test_scene();
    let go = synced_body(&mut scene);
    let handle = scene.physics().entity_rigid_body[&go.entity()];

    scene.write_component::<ComponentRigidBody, _>(go, |c| c.can_sleep = false);
    scene.prepare();
    let activation = *scene.physics().bodies[handle].activation();
    assert!(activation.normalized_linear_threshold < 0.0);
    assert!(activation.angular_threshold < 0.0);

    scene.write_component::<ComponentRigidBody, _>(go, |c| c.can_sleep = true);
    scene.prepare();
    let activation = *scene.physics().bodies[handle].activation();
    assert_eq!(
        activation.normalized_linear_threshold,
        RigidBodyActivation::default_normalized_linear_threshold()
    );
    assert_eq!(
        activation.angular_threshold,
        RigidBodyActivation::default_angular_threshold()
    );
}

#[test]
fn rigid_body_enabled_applies_at_creation_and_on_change() {
    let mut scene = test_scene();
    let go = scene.create(None, None);
    scene.add_component(go, ComponentRigidBody::default());
    scene.set_component_enabled::<ComponentRigidBody>(go, false);
    scene.prepare();
    let handle = scene.physics().entity_rigid_body[&go.entity()];
    assert!(!scene.physics().bodies[handle].is_enabled());

    scene.set_component_enabled::<ComponentRigidBody>(go, true);
    scene.prepare();
    assert!(scene.physics().bodies[handle].is_enabled());
}

/// A disabled rigid body is skipped by the simulation: it does not fall
/// under gravity until it is enabled again.
#[test]
fn a_disabled_rigid_body_is_skipped() {
    let mut scene = test_scene();
    let go = scene.create(None, None);
    scene.set_transform(go, &nalgebra_glm::translation(&Vec3::new(0.0, 5.0, 0.0)));
    scene.add_component(go, ComponentRigidBody::default());
    scene.set_component_enabled::<ComponentRigidBody>(go, false);
    scene.prepare();

    step(&mut scene, 60);
    let y = scene.world_transform(go).position.y;
    assert!((y - 5.0).abs() < 1e-4, "a disabled body stays put, y={y}");

    scene.set_component_enabled::<ComponentRigidBody>(go, true);
    scene.prepare();
    step(&mut scene, 60);
    let y = scene.world_transform(go).position.y;
    assert!(y < 4.0, "an enabled body falls, y={y}");
}

/// A static ground with its top face at y = 0.
fn add_ground(scene: &mut crate::scene::Scene) {
    let ground = scene.create(None, None);
    scene.set_transform(
        ground,
        &nalgebra_glm::translation(&Vec3::new(0.0, -0.5, 0.0)),
    );
    scene.add_component(
        ground,
        ComponentCollider {
            shape: ColliderShape::Cuboid {
                half_extents: Vec3::new(10.0, 0.5, 10.0),
            },
            ..Default::default()
        },
    );
}

/// Runs `frames` editor frames: a prepare, then a physics update.
fn run_frames(scene: &mut crate::scene::Scene, frames: usize) {
    let time = time_with_delta(1.0 / 60.0);
    let config = PhysicsConfiguration::default();
    for _ in 0..frames {
        scene.prepare();
        PhysicsContext::update(scene, &time, &config);
    }
}

fn falling_ball(
    scene: &mut crate::scene::Scene,
    collider_on_child: bool,
) -> crate::scene::GameObject {
    let ball = scene.create(None, None);
    scene.set_transform(ball, &nalgebra_glm::translation(&Vec3::new(2.0, 2.0, 1.0)));
    scene.add_component(ball, ComponentRigidBody::default());
    let collider = if collider_on_child {
        scene.create(None, Some(ball))
    } else {
        ball
    };
    scene.add_component(
        collider,
        ComponentCollider {
            shape: ColliderShape::Sphere { radius: 0.5 },
            ..Default::default()
        },
    );
    ball
}

#[test]
fn collider_on_the_rigid_body_object_lands_on_the_ground() {
    let mut scene = test_scene();
    add_ground(&mut scene);
    let ball = falling_ball(&mut scene, false);

    run_frames(&mut scene, 180);

    let y = scene.world_transform(ball).position.y;
    assert!(
        (y - 0.5).abs() < 0.05,
        "ball should rest on the ground, y={y}"
    );
}

#[test]
fn child_collider_lands_on_the_ground() {
    let mut scene = test_scene();
    add_ground(&mut scene);
    let ball = falling_ball(&mut scene, true);

    run_frames(&mut scene, 180);

    let y = scene.world_transform(ball).position.y;
    assert!(
        (y - 0.5).abs() < 0.05,
        "ball should rest on the ground, y={y}"
    );
}

#[test]
fn moved_body_collider_is_queried_at_its_new_position() {
    let mut scene = test_scene();
    let target = scene.create(None, None);
    scene.set_transform(
        target,
        &nalgebra_glm::translation(&Vec3::new(0.0, 0.0, 5.0)),
    );
    scene.add_component(
        target,
        ComponentRigidBody {
            ty: RigidBodyType::Fixed,
            ..Default::default()
        },
    );
    scene.add_component(
        target,
        ComponentCollider {
            shape: ColliderShape::Sphere { radius: 0.5 },
            ..Default::default()
        },
    );
    scene.prepare();

    // Move the body without stepping physics, as a frame where the fixed
    // step does not run, then query right after the prepare.
    scene.set_transform(
        target,
        &nalgebra_glm::translation(&Vec3::new(0.0, 0.0, 8.0)),
    );
    scene.prepare();

    let hit = scene
        .physics()
        .cast_ray(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            10.0,
            true,
            PhysicsQuery::default(),
        )
        .expect("ray should hit the moved sphere");
    assert!(
        (hit.distance - 7.5).abs() < 1e-4,
        "unexpected distance {}",
        hit.distance
    );
}

/// Two fixed spheres on the +Z axis: a near one in group 2 only and a
/// far one with the default groups.
fn grouped_targets(
    scene: &mut crate::scene::Scene,
) -> (crate::scene::GameObject, crate::scene::GameObject) {
    let sphere = |scene: &mut crate::scene::Scene, z: f32, groups: CollisionGroups| {
        let target = scene.create(None, None);
        scene.set_transform(target, &nalgebra_glm::translation(&Vec3::new(0.0, 0.0, z)));
        scene.add_component(
            target,
            ComponentRigidBody {
                ty: RigidBodyType::Fixed,
                ..Default::default()
            },
        );
        scene.add_component(
            target,
            ComponentCollider {
                shape: ColliderShape::Sphere { radius: 0.5 },
                groups,
                ..Default::default()
            },
        );
        target
    };
    let near = sphere(scene, 3.0, CollisionGroups::new(0b10, u32::MAX));
    let far = sphere(scene, 6.0, CollisionGroups::ALL);
    scene.prepare();
    (near, far)
}

#[test]
fn queries_filter_colliders_by_groups() {
    let mut scene = test_scene();
    let (near, far) = grouped_targets(&mut scene);
    let physics = scene.physics();
    let ray = |query: PhysicsQuery| {
        physics
            .cast_ray(Vec3::zeros(), Vec3::new(0.0, 0.0, 1.0), 10.0, true, query)
            .map(|hit| hit.object)
    };
    let shape = |query: PhysicsQuery| {
        physics
            .cast_shape(
                ColliderShape::Sphere { radius: 0.2 },
                Vec3::zeros(),
                UnitQuaternion::identity(),
                Vec3::new(0.0, 0.0, 10.0),
                1.0,
                query,
            )
            .map(|hit| hit.object)
    };
    let overlap = |z: f32, query: PhysicsQuery| {
        physics.intersect_shape(
            ColliderShape::Sphere { radius: 0.2 },
            Vec3::new(0.0, 0.0, z),
            UnitQuaternion::identity(),
            query,
        )
    };
    let group_2 = PhysicsQuery::in_groups(CollisionGroups::new(0b10, 0b10));
    let group_1 = PhysicsQuery::in_groups(CollisionGroups::new(0b01, 0b01));

    // Without groups, and with groups the near sphere is in, it blocks.
    assert_eq!(ray(PhysicsQuery::default()), Some(near));
    assert_eq!(ray(group_2), Some(near));
    assert_eq!(shape(group_2), Some(near));
    assert_eq!(overlap(3.0, group_2), Some(near));
    // A query in a group it is not in passes through to the far one.
    assert_eq!(ray(group_1), Some(far));
    assert_eq!(shape(group_1), Some(far));
    assert_eq!(overlap(3.0, group_1), None);
    assert_eq!(overlap(6.0, group_1), Some(far));
}

#[test]
fn queries_leave_out_the_excluded_object_and_what_the_filter_refuses() {
    let mut scene = test_scene();
    let (near, far) = grouped_targets(&mut scene);
    // A child of the near sphere, halfway to the far one.
    let child = scene.create(None, Some(near));
    scene.set_transform(child, &nalgebra_glm::translation(&Vec3::new(0.0, 0.0, 1.5)));
    scene.add_component(
        child,
        ComponentCollider {
            shape: ColliderShape::Sphere { radius: 0.5 },
            ..Default::default()
        },
    );
    scene.prepare();
    let physics = scene.physics();
    let hits = |query: PhysicsQuery| {
        let sphere = ColliderShape::Sphere { radius: 0.2 };
        let along = Vec3::new(0.0, 0.0, 10.0);
        let ray = physics.cast_ray(Vec3::zeros(), along, 10.0, true, query);
        let shape = physics.cast_shape(
            sphere,
            Vec3::zeros(),
            UnitQuaternion::identity(),
            along,
            1.0,
            query,
        );
        let hit = ray.map(|hit| hit.object);
        assert_eq!(hit, shape.map(|hit| hit.object), "ray and shape differ");
        hit
    };
    let overlap = |query: PhysicsQuery| {
        physics.intersect_shape(
            ColliderShape::Sphere { radius: 0.2 },
            Vec3::new(0.0, 0.0, 3.0),
            UnitQuaternion::identity(),
            query,
        )
    };

    let everything = PhysicsQuery::default();
    assert_eq!(hits(everything), Some(near));
    assert_eq!(overlap(everything), Some(near));
    // The collider on the excluded object's child stays.
    assert_eq!(hits(everything.excluding(near)), Some(child));
    assert_eq!(overlap(everything.excluding(near)), None);
    assert_eq!(hits(everything.excluding(far)), Some(near));

    let is_far = |object| object == far;
    assert_eq!(hits(everything.filtered(&is_far)), Some(far));
    assert_eq!(hits(everything.filtered(&is_far).excluding(far)), None);

    // Groups and the excluded object apply together: only the child and the
    // far sphere are in group 1.
    let group_1 = PhysicsQuery::in_groups(CollisionGroups::new(0b01, 0b01));
    assert_eq!(hits(group_1), Some(child));
    assert_eq!(hits(group_1.excluding(child)), Some(far));
}

/// A collider that interacts with nothing is out of reach of every group,
/// but not of a query that ignores groups.
#[test]
fn a_query_without_groups_sees_a_collider_that_interacts_with_nothing() {
    let mut scene = test_scene();
    let target = scene.create(None, None);
    scene.add_component(
        target,
        ComponentCollider {
            groups: CollisionGroups::new(1, 0),
            ..Default::default()
        },
    );
    scene.prepare();
    let overlap = |query| {
        scene.physics().intersect_shape(
            ColliderShape::Sphere { radius: 0.2 },
            Vec3::zeros(),
            UnitQuaternion::identity(),
            query,
        )
    };
    assert_eq!(overlap(PhysicsQuery::default()), Some(target));
    assert_eq!(overlap(PhysicsQuery::in_groups(CollisionGroups::ALL)), None);
}

#[test]
fn collider_groups_reach_rapier_and_follow_edits() {
    let mut scene = test_scene();
    let (near, far) = grouped_targets(&mut scene);
    let groups = |scene: &crate::scene::Scene, object: crate::scene::GameObject| {
        let handle = scene.physics().entity_collider[&object.entity()];
        scene.physics().colliders[handle].collision_groups()
    };
    assert_eq!(groups(&scene, far), CollisionGroups::ALL.into());
    assert_eq!(
        groups(&scene, far),
        rapier3d::geometry::InteractionGroups::all()
    );
    assert_eq!(
        groups(&scene, near),
        CollisionGroups::new(0b10, u32::MAX).into()
    );

    scene.write_component::<ComponentCollider, _>(near, |collider| {
        collider.groups = CollisionGroups::new(0b100, 0b1);
    });
    scene.prepare();
    assert_eq!(
        groups(&scene, near),
        CollisionGroups::new(0b100, 0b1).into()
    );
}

#[test]
fn collision_groups_interact_as_rapier_decides() {
    let hull = CollisionGroups::new(0b01, 0b01);
    let round = CollisionGroups::new(0b10, 0b10);
    let tank_only = CollisionGroups::new(0b01, u32::MAX);
    assert!(CollisionGroups::ALL.interacts_with(&hull));
    assert!(tank_only.interacts_with(&hull));
    assert!(!tank_only.interacts_with(&round));
    for (a, b) in [(tank_only, hull), (tank_only, round), (hull, round)] {
        let rapier: rapier3d::geometry::InteractionGroups = a.into();
        assert_eq!(a.interacts_with(&b), rapier.test(b.into()));
    }
}

/// A dynamic ball at `position`, its collider's mass on top of `mass`.
fn spawn_ball(
    scene: &mut crate::scene::Scene,
    position: Vec3,
    mass: f32,
) -> crate::scene::GameObject {
    let go = scene.create(None, None);
    scene.set_transform(go, &nalgebra_glm::translation(&position));
    scene.add_component(
        go,
        ComponentRigidBody {
            mass,
            ..Default::default()
        },
    );
    scene.add_component(
        go,
        ComponentCollider {
            shape: ColliderShape::Sphere { radius: 0.5 },
            density: 1.0,
            ..Default::default()
        },
    );
    go
}

fn no_gravity() -> PhysicsConfiguration {
    PhysicsConfiguration {
        gravity: Vec3::zeros(),
        ..Default::default()
    }
}

fn body_mass(scene: &crate::scene::Scene, go: crate::scene::GameObject) -> f32 {
    let handle = scene.physics().entity_rigid_body[&go.entity()];
    scene.physics().bodies[handle].mass()
}

#[test]
fn body_given_a_velocity_moves_at_it() {
    let mut scene = test_scene();
    let go = spawn_ball(&mut scene, Vec3::zeros(), 1.0);
    scene.prepare();
    let time = time_with_delta(1.0 / 60.0);
    PhysicsContext::update(&mut scene, &time, &no_gravity());

    assert!(ComponentRigidBody::set_linear_velocity(
        &mut scene,
        go,
        vec3(2.0, 0.0, -1.0)
    ));
    assert!(ComponentRigidBody::set_angular_velocity(
        &mut scene,
        go,
        vec3(0.0, 3.0, 0.0)
    ));
    for _ in 0..60 {
        PhysicsContext::update(&mut scene, &time, &no_gravity());
    }

    let position = scene.world_transform(go).position;
    assert!(
        (position - vec3(2.0, 0.0, -1.0)).norm() < 1e-3,
        "one second at (2, 0, -1) should end there, at {position:?}"
    );
    let linear = ComponentRigidBody::linear_velocity(&scene, go).unwrap();
    let angular = ComponentRigidBody::angular_velocity(&scene, go).unwrap();
    assert!((linear - vec3(2.0, 0.0, -1.0)).norm() < 1e-4, "{linear:?}");
    assert!((angular - vec3(0.0, 3.0, 0.0)).norm() < 1e-4, "{angular:?}");
}

#[test]
fn impulse_wakes_a_resting_body_and_moves_it_by_its_mass() {
    let mut scene = test_scene();
    let go = spawn_ball(&mut scene, Vec3::zeros(), 2.0);
    scene.prepare();
    let time = time_with_delta(1.0 / 60.0);
    for _ in 0..240 {
        PhysicsContext::update(&mut scene, &time, &no_gravity());
    }
    let handle = scene.physics().entity_rigid_body[&go.entity()];
    assert!(scene.physics().bodies[handle].is_sleeping());
    assert_eq!(
        ComponentRigidBody::linear_velocity(&scene, go),
        Some(Vec3::zeros())
    );

    let impulse = vec3(0.0, 0.0, 5.0);
    assert!(ComponentRigidBody::apply_impulse(&mut scene, go, impulse));
    assert!(ComponentRigidBody::apply_torque_impulse(
        &mut scene,
        go,
        vec3(1.0, 0.0, 0.0)
    ));
    PhysicsContext::update(&mut scene, &time, &no_gravity());

    assert!(!scene.physics().bodies[handle].is_sleeping());
    let linear = ComponentRigidBody::linear_velocity(&scene, go).unwrap();
    let expected = impulse / body_mass(&scene, go);
    assert!(
        (linear - expected).norm() < 1e-4,
        "{linear:?} != {expected:?}"
    );
    let angular = ComponentRigidBody::angular_velocity(&scene, go).unwrap();
    assert!(angular.x > 0.0 && angular.y.abs() < 1e-5 && angular.z.abs() < 1e-5);
    assert!(scene.world_transform(go).position.z > 0.0);
}

#[test]
fn velocity_and_impulse_set_on_the_frame_a_body_is_created_reach_its_first_step() {
    let mut scene = test_scene();
    let thrown = spawn_ball(&mut scene, Vec3::zeros(), 0.0);
    let pushed = spawn_ball(&mut scene, vec3(10.0, 0.0, 0.0), 0.0);

    assert!(ComponentRigidBody::set_linear_velocity(
        &mut scene,
        thrown,
        vec3(0.0, 4.0, 0.0)
    ));
    assert!(ComponentRigidBody::set_angular_velocity(
        &mut scene,
        thrown,
        vec3(0.0, 0.0, 6.0)
    ));
    assert!(ComponentRigidBody::apply_impulse(
        &mut scene,
        pushed,
        vec3(1.0, 0.0, 0.0)
    ));
    assert_eq!(ComponentRigidBody::linear_velocity(&scene, thrown), None);

    scene.prepare();
    PhysicsContext::update(&mut scene, &time_with_delta(1.0 / 60.0), &no_gravity());

    let linear = ComponentRigidBody::linear_velocity(&scene, thrown).unwrap();
    let angular = ComponentRigidBody::angular_velocity(&scene, thrown).unwrap();
    assert!((linear - vec3(0.0, 4.0, 0.0)).norm() < 1e-4, "{linear:?}");
    assert!((angular - vec3(0.0, 0.0, 6.0)).norm() < 1e-4, "{angular:?}");
    assert!(scene.world_transform(thrown).position.y > 0.0);
    let pushed_velocity = ComponentRigidBody::linear_velocity(&scene, pushed).unwrap();
    let expected = vec3(1.0, 0.0, 0.0) / body_mass(&scene, pushed);
    assert!(
        (pushed_velocity - expected).norm() < 1e-4,
        "{pushed_velocity:?} != {expected:?}"
    );
}

#[test]
fn velocity_waits_for_a_physics_step() {
    let mut scene = test_scene();
    let go = spawn_ball(&mut scene, Vec3::zeros(), 1.0);
    scene.prepare();

    ComponentRigidBody::set_linear_velocity(&mut scene, go, vec3(1.0, 0.0, 0.0));
    // Too little time for a step: the velocity stays queued.
    PhysicsContext::update(&mut scene, &time_with_delta(1.0 / 240.0), &no_gravity());
    assert_eq!(
        ComponentRigidBody::linear_velocity(&scene, go),
        Some(Vec3::zeros())
    );

    PhysicsContext::update(&mut scene, &time_with_delta(1.0 / 60.0), &no_gravity());
    let linear = ComponentRigidBody::linear_velocity(&scene, go).unwrap();
    assert!((linear - vec3(1.0, 0.0, 0.0)).norm() < 1e-4, "{linear:?}");
}

#[test]
fn velocity_needs_a_rigid_body() {
    let mut scene = test_scene();
    let go = scene.create(None, None);

    assert!(!ComponentRigidBody::set_linear_velocity(
        &mut scene,
        go,
        vec3(1.0, 0.0, 0.0)
    ));
    assert!(!ComponentRigidBody::apply_impulse(
        &mut scene,
        go,
        vec3(1.0, 0.0, 0.0)
    ));
    assert_eq!(ComponentRigidBody::linear_velocity(&scene, go), None);
}

#[test]
fn queued_motion_is_dropped_with_its_rigid_body() {
    let mut scene = test_scene();
    let go = spawn_ball(&mut scene, Vec3::zeros(), 1.0);
    ComponentRigidBody::set_linear_velocity(&mut scene, go, vec3(1.0, 0.0, 0.0));
    scene.remove_component::<ComponentRigidBody>(go);
    scene.prepare();
    scene.add_component(go, ComponentRigidBody::default());
    scene.prepare();
    PhysicsContext::update(&mut scene, &time_with_delta(1.0 / 60.0), &no_gravity());

    assert_eq!(
        ComponentRigidBody::linear_velocity(&scene, go),
        Some(Vec3::zeros())
    );
}

/// A small xorshift generator, so each seed's throw is the same on every run.
struct ThrowRng {
    state: u64,
}

impl ThrowRng {
    fn new(seed: u64) -> Self {
        Self {
            state: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
        }
    }

    /// A value in `[low, high)`.
    fn range(&mut self, low: f32, high: f32) -> f32 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        let unit = (self.state >> 40) as f32 / (1u64 << 24) as f32;
        low + unit * (high - low)
    }

    fn vector(&mut self, extent: f32) -> Vec3 {
        vec3(
            self.range(-extent, extent),
            self.range(-extent, extent),
            self.range(-extent, extent),
        )
    }
}

/// Every body's pose after each step, as raw bits, in creation order.
type PoseRecording = Vec<Vec<u32>>;

/// Throws eight cubes from seeded positions and velocities onto the ground, in
/// a fresh scene, and records every body's pose after each of 90 steps.
fn record_throw(seed: u64) -> PoseRecording {
    let mut scene = test_scene();
    add_ground(&mut scene);
    let mut rng = ThrowRng::new(seed);
    let cubes: Vec<_> = (0..8)
        .map(|index| {
            let cube = scene.create(None, None);
            let start = vec3(
                (index % 4) as f32 * 0.6 - 0.9,
                1.5 + (index / 4) as f32 * 0.7,
                0.0,
            ) + rng.vector(0.1);
            scene.set_transform(cube, &nalgebra_glm::translation(&start));
            scene.add_component(cube, ComponentRigidBody::default());
            scene.add_component(
                cube,
                ComponentCollider {
                    shape: ColliderShape::Cuboid {
                        half_extents: Vec3::new(0.25, 0.25, 0.25),
                    },
                    density: 1.0,
                    ..Default::default()
                },
            );
            ComponentRigidBody::set_linear_velocity(&mut scene, cube, rng.vector(3.0));
            ComponentRigidBody::set_angular_velocity(&mut scene, cube, rng.vector(10.0));
            cube
        })
        .collect();
    scene.prepare();

    let time = time_with_delta(1.0 / 60.0);
    let config = PhysicsConfiguration::default();
    (0..90)
        .map(|_| {
            PhysicsContext::update(&mut scene, &time, &config);
            cubes
                .iter()
                .flat_map(|cube| {
                    let handle = scene.physics().entity_rigid_body[&cube.entity()];
                    let pose = scene.physics().bodies[handle].position();
                    let rotation = pose.rotation.coords;
                    [
                        pose.translation.x,
                        pose.translation.y,
                        pose.translation.z,
                        rotation.x,
                        rotation.y,
                        rotation.z,
                        rotation.w,
                    ]
                    .map(f32::to_bits)
                })
                .collect()
        })
        .collect()
}

#[test]
fn the_same_throw_steps_to_the_same_poses_in_two_fresh_scenes() {
    let diverged: Vec<_> = (0..20u64)
        .filter_map(|seed| {
            let first = record_throw(seed);
            let second = record_throw(seed);
            first
                .iter()
                .zip(&second)
                .position(|(a, b)| a != b)
                .map(|step| (seed, step))
        })
        .collect();
    assert!(
        diverged.is_empty(),
        "(seed, first differing step) for throws that diverged: {diverged:?}"
    );
}

#[test]
fn slow_motion_slows_physics_by_the_time_scale_once() {
    let mut scene = test_scene();
    let go = scene.create(None, None);
    scene.add_component(
        go,
        ComponentRigidBody {
            ty: RigidBodyType::Dynamic,
            gravity_scale: 0.0,
            ..Default::default()
        },
    );
    scene.prepare();
    ComponentRigidBody::set_linear_velocity(&mut scene, go, Vec3::new(4.0, 0.0, 0.0));
    let mut time = Time::new(120.0);
    time.time_scale = 0.25;
    for _ in 0..60 {
        time.advance_by(1.0 / 60.0);
        PhysicsContext::update(&mut scene, &time, &PhysicsConfiguration::default());
    }
    // A quarter of a second at 4 m/s.
    let x = scene.world_transform(go).position.x;
    assert!((x - 1.0).abs() < 0.1, "{x} m");
}

/// An object with a body of type `ty`, turned, scaled and below a turned
/// parent, so that writing its pose back would round it.
fn turned_body(scene: &mut crate::scene::Scene, ty: RigidBodyType) -> crate::scene::GameObject {
    let transform = |position, angle: f32, scale| {
        let rotation = UnitQuaternion::from_euler_angles(angle, angle * 1.7, angle * 0.3);
        Transform::from_components(position, rotation, scale).matrix()
    };
    let parent = scene.create(None, None);
    let scale = vec3(1.0, 1.0, 1.0);
    scene.set_transform(parent, &transform(vec3(13.7, 2.3, -31.1), 0.7, scale));
    let object = scene.create(None, Some(parent));
    let scale = vec3(1.3, 0.7, 2.1);
    scene.set_transform(object, &transform(vec3(5.1, -7.7, 3.3), 0.4, scale));
    let body = ComponentRigidBody {
        ty,
        ..Default::default()
    };
    scene.add_component(object, body);
    object
}

#[test]
fn a_body_that_physics_does_not_move_keeps_its_exact_transform() {
    for ty in [
        RigidBodyType::Fixed,
        RigidBodyType::KinematicPositionBased,
        RigidBodyType::KinematicVelocityBased,
    ] {
        let mut scene = test_scene();
        let object = turned_body(&mut scene, ty);
        let before = scene.world_transform(object);
        for _ in 0..1000 {
            scene.prepare();
            PhysicsContext::update(&mut scene, &time_with_delta(1.0 / 60.0), &no_gravity());
        }
        assert_eq!(scene.world_transform(object), before, "{ty:?}");
    }
}

#[test]
fn a_sleeping_body_keeps_its_exact_transform() {
    let mut scene = test_scene();
    let object = turned_body(&mut scene, RigidBodyType::Dynamic);
    let run = |scene: &mut crate::scene::Scene| {
        for _ in 0..300 {
            scene.prepare();
            PhysicsContext::update(scene, &time_with_delta(1.0 / 60.0), &no_gravity());
        }
        let physics = scene.physics();
        let handle = physics.entity_rigid_body[&object.entity()];
        assert!(physics.bodies[handle].is_sleeping());
        scene.world_transform(object)
    };
    let before = run(&mut scene);
    assert_eq!(run(&mut scene), before);
}

#[test]
fn a_still_body_below_a_moving_one_stays_where_it_is() {
    let mut scene = test_scene();
    let carrier = scene.create(None, None);
    scene.add_component(
        carrier,
        ComponentRigidBody {
            ty: RigidBodyType::KinematicVelocityBased,
            ..Default::default()
        },
    );
    let still = scene.create(None, Some(carrier));
    scene.set_transform(still, &nalgebra_glm::translation(&vec3(0.0, 3.0, 0.0)));
    scene.add_component(
        still,
        ComponentRigidBody {
            ty: RigidBodyType::Fixed,
            ..Default::default()
        },
    );
    scene.prepare();
    ComponentRigidBody::set_linear_velocity(&mut scene, carrier, vec3(2.0, 0.0, 0.0));
    for _ in 0..60 {
        scene.prepare();
        PhysicsContext::update(&mut scene, &time_with_delta(1.0 / 60.0), &no_gravity());
    }
    assert!(scene.world_transform(carrier).position.x > 1.5);
    let still = scene.world_transform(still).position;
    assert!((still - vec3(0.0, 3.0, 0.0)).norm() < 1e-3, "{still}");
}
