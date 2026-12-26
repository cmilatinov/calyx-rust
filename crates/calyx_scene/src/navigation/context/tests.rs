use std::time::{Duration, Instant};

use nalgebra_glm::{vec3, Vec3};

use super::*;
use crate::component::{ColliderShape, ComponentCollider, ComponentRigidBody, RigidBodyType};
use crate::navigation::tests::{cuboid, is_open, spawn, spawn_ground, spawn_surface, spawn_wall};
use crate::navigation::ComponentNavMeshAgent;
use crate::scene::GameObjectRef;
use crate::test_support::{test_scene, HeadlessSceneRunner};

const SECONDS: f32 = 1.0 / 60.0;
const DYNAMIC: ComponentNavMeshSurface = ComponentNavMeshSurface {
    center: Vec3::new(0.0, 0.0, 0.0),
    size: Vec3::new(20.0, 10.0, 20.0),
    agent_radius: 0.5,
    agent_height: 2.0,
    step_height: 0.4,
    max_slope: 45.0,
    groups: crate::component::GroupMask::ALL,
    dynamic: true,
};

/// A started scene with ground and `surface`.
fn start(surface: ComponentNavMeshSurface) -> (HeadlessSceneRunner, GameObject) {
    let mut scene = test_scene();
    spawn_ground(&mut scene);
    let surface = spawn_surface(&mut scene, surface);
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.set_step_seconds(SECONDS.into());
    runner.step();
    (runner, surface)
}

/// Runs long enough for a rebuild that has to wait for its turn.
fn step_over_interval(runner: &mut HeadlessSceneRunner) {
    runner.step_many((REBUILD_INTERVAL / SECONDS) as usize + 2);
}

fn move_to(scene: &mut Scene, object: GameObject, position: Vec3) {
    scene.set_world_transform(object, nalgebra_glm::translation(&position));
}

fn mesh(runner: &HeadlessSceneRunner, surface: GameObject) -> Arc<NavMesh> {
    runner.scene().nav_mesh(surface).unwrap()
}

#[test]
fn a_dynamic_mesh_follows_its_colliders() {
    let (mut runner, surface) = start(DYNAMIC);
    assert!(is_open(runner.scene(), surface));
    let wall = spawn_wall(runner.scene_mut());
    // The first change does not wait for its turn.
    runner.step();
    assert!(!is_open(runner.scene(), surface), "added");

    type Change = fn(&mut Scene, GameObject);
    let changes: [(&str, bool, Change); 6] = [
        ("moved away", true, |scene, wall| {
            move_to(scene, wall, vec3(0.0, 1.5, 14.0));
        }),
        ("moved back", false, |scene, wall| {
            move_to(scene, wall, vec3(0.0, 1.5, 0.0));
        }),
        ("reshaped", true, |scene, wall| {
            scene.write_component::<ComponentCollider, _>(wall, |collider| {
                collider.shape = ColliderShape::Cuboid {
                    half_extents: vec3(0.5, 1.5, 3.0),
                };
            });
        }),
        ("reshaped back", false, |scene, wall| {
            scene.write_component::<ComponentCollider, _>(wall, |collider| {
                *collider = cuboid(vec3(0.5, 1.5, 8.0));
            });
        }),
        ("disabled", true, |scene, wall| {
            scene.set_component_enabled::<ComponentCollider>(wall, false);
        }),
        ("enabled", false, |scene, wall| {
            scene.set_component_enabled::<ComponentCollider>(wall, true);
        }),
    ];
    for (name, open, change) in changes {
        change(runner.scene_mut(), wall);
        step_over_interval(&mut runner);
        assert_eq!(is_open(runner.scene(), surface), open, "{name}");
    }
    runner.scene_mut().delete(wall);
    step_over_interval(&mut runner);
    assert!(is_open(runner.scene(), surface), "removed");
}

#[test]
fn a_static_mesh_stays_until_its_surface_is_made_dynamic() {
    let (mut runner, surface) = start(ComponentNavMeshSurface {
        dynamic: false,
        ..DYNAMIC
    });
    spawn_wall(runner.scene_mut());
    step_over_interval(&mut runner);
    assert!(is_open(runner.scene(), surface));

    runner
        .scene_mut()
        .write_component::<ComponentNavMeshSurface, _>(surface, |surface| surface.dynamic = true);
    runner.step();
    assert!(!is_open(runner.scene(), surface));
}

#[test]
fn what_does_not_count_causes_no_rebuild() {
    let (mut runner, surface) = start(DYNAMIC);
    let before = mesh(&runner, surface);
    let scene = runner.scene_mut();
    let falling = spawn(scene, vec3(3.0, 4.0, 0.0), cuboid(vec3(0.5, 0.5, 0.5)));
    scene.add_component(falling, ComponentRigidBody::default());
    let pushed = spawn(scene, vec3(-3.0, 1.0, 0.0), cuboid(vec3(0.5, 0.5, 0.5)));
    scene.add_component(
        pushed,
        ComponentRigidBody {
            ty: RigidBodyType::KinematicPositionBased,
            ..Default::default()
        },
    );
    let ground = scene.objects_with::<ComponentCollider>().next().unwrap();
    for step in 0..60 {
        let scene = runner.scene_mut();
        move_to(scene, pushed, vec3(-3.0, 1.0, step as f32 * 0.05));
        runner.step();
    }
    // Rounding moves the ground a little, as it does with a fixed body.
    let nudged = vec3(0.0, -0.5 + 1e-5, 0.0);
    move_to(runner.scene_mut(), ground, nudged);
    // Another component puts the object elsewhere in the scene's storage.
    runner
        .scene_mut()
        .add_component(ground, ComponentNavMeshAgent::default());
    step_over_interval(&mut runner);
    assert!(runner.scene().world_transform(falling).position.y < 1.0);
    assert!(Arc::ptr_eq(&before, &mesh(&runner, surface)));
}

#[test]
fn a_collider_that_keeps_moving_causes_few_rebuilds() {
    for time_scale in [1.0, 2.0, 0.5] {
        rebuild_for_a_moving_collider(time_scale);
    }
}

fn rebuild_for_a_moving_collider(time_scale: f32) {
    let (mut runner, surface) = start(DYNAMIC);
    runner.resources_mut().time.time_scale = time_scale;
    let wall = spawn_wall(runner.scene_mut());
    let mut last = mesh(&runner, surface);
    let mut rebuilds = 0;
    let steps = 90;
    for step in 1..=steps {
        let z = 14.0 * (1.0 - step as f32 / steps as f32);
        move_to(runner.scene_mut(), wall, vec3(0.0, 1.5, z));
        runner.step();
        let next = mesh(&runner, surface);
        rebuilds += usize::from(!Arc::ptr_eq(&last, &next));
        last = next;
    }
    // One at once and then one for each interval.
    let most = (steps as f32 * SECONDS * time_scale / REBUILD_INTERVAL) as usize + 1;
    assert!(
        (most - 1..=most).contains(&rebuilds),
        "{rebuilds} rebuilds at {time_scale}"
    );
    runner.resources_mut().time.time_scale = 1.0;

    step_over_interval(&mut runner);
    assert!(!is_open(runner.scene(), surface), "where it stopped counts");
}

#[test]
fn the_old_mesh_stays_while_another_thread_makes_the_new_one() {
    let (mut runner, surface) = start(DYNAMIC);
    runner.resources_mut().waits_for_background_work = false;
    let before = mesh(&runner, surface);
    spawn_wall(runner.scene_mut());
    runner.step();
    assert!(Arc::ptr_eq(&before, &mesh(&runner, surface)));
    let deadline = Instant::now() + Duration::from_secs(60);
    while is_open(runner.scene(), surface) {
        assert!(Instant::now() < deadline);
        runner.step();
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_scene_can_end_during_a_rebuild() {
    let (mut runner, surface) = start(DYNAMIC);
    runner.resources_mut().waits_for_background_work = false;
    spawn_wall(runner.scene_mut());
    runner.step();
    let entity = surface.entity();
    let is_building = |runner: &HeadlessSceneRunner| {
        runner.scene().navigation().surfaces[&entity]
            .build
            .is_some()
    };
    assert!(is_building(&runner));
    // A new scene takes its place, and then a surface goes with its build.
    let mut scene = test_scene();
    spawn_ground(&mut scene);
    let surface = spawn_surface(&mut scene, DYNAMIC);
    runner.load_scene(scene);
    spawn_wall(runner.scene_mut());
    runner.step();
    runner.scene_mut().delete(surface);
    runner.step_many(2);
    assert!(runner.scene().navigation().surfaces.is_empty());
}

#[test]
fn an_agent_takes_the_same_new_way_on_every_run() {
    let run = || {
        let (mut runner, surface) = start(DYNAMIC);
        let scene = runner.scene_mut();
        let agent = scene.create(None, None);
        move_to(scene, agent, vec3(-6.0, 0.0, 0.0));
        let mut component = ComponentNavMeshAgent::default();
        component.surface = GameObjectRef::new(scene.uuid(surface));
        component.set_destination(vec3(6.0, 0.0, 0.0));
        scene.add_component(agent, component);
        let mut positions = Vec::new();
        for step in 0..500 {
            if step == 60 {
                let wall = cuboid(vec3(0.5, 1.5, 5.0));
                spawn(runner.scene_mut(), vec3(0.0, 1.5, 0.0), wall);
            }
            runner.step();
            positions.push(runner.scene().world_transform(agent).position);
        }
        positions
    };
    let positions = run();
    assert!(positions.iter().any(|position| position.z.abs() > 5.0));
    assert!((positions.last().unwrap() - vec3(6.0, 0.0, 0.0)).norm() < 0.01);
    assert_eq!(positions, run());
}
