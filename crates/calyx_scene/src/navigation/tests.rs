use nalgebra_glm::{vec3, Mat4, Vec3};

use crate as calyx_engine;
use crate::assets::mesh::Mesh;
use crate::assets::AssetRef;
use crate::component::{
    component, ColliderShape, CollisionGroups, ComponentCollider, ComponentEventContext,
    ComponentRigidBody, ComponentStart, GroupMask, HookTarget, Orientation, RigidBodyType,
};
use crate::navigation::ComponentNavMeshSurface;
use crate::scene::{GameObject, Scene};
use crate::test_support::{test_registries, test_scene};

const START: Vec3 = Vec3::new(-6.0, 0.0, 0.0);
const TARGET: Vec3 = Vec3::new(6.0, 0.0, 0.0);

pub(super) fn cuboid(half_extents: Vec3) -> ComponentCollider {
    ComponentCollider {
        shape: ColliderShape::Cuboid { half_extents },
        ..Default::default()
    }
}

pub(super) fn spawn(scene: &mut Scene, position: Vec3, collider: ComponentCollider) -> GameObject {
    let object = scene.create(None, None);
    scene.set_transform(object, &nalgebra_glm::translation(&position));
    scene.add_component(object, collider);
    object
}

/// Ground from -8 to 8 with its top at zero.
pub(super) fn spawn_ground(scene: &mut Scene) -> GameObject {
    spawn(scene, vec3(0.0, -0.5, 0.0), cuboid(vec3(8.0, 0.5, 8.0)))
}

/// A wall between [`START`] and [`TARGET`] that covers the ground's width.
pub(super) fn spawn_wall(scene: &mut Scene) -> GameObject {
    spawn(scene, vec3(0.0, 1.5, 0.0), cuboid(vec3(0.5, 1.5, 8.0)))
}

pub(super) fn spawn_surface(scene: &mut Scene, surface: ComponentNavMeshSurface) -> GameObject {
    let object = scene.create(None, None);
    scene.add_component(object, surface);
    object
}

/// Whether the mesh of `surface` has a way from [`START`] to [`TARGET`].
pub(super) fn is_open(scene: &Scene, surface: GameObject) -> bool {
    let mesh = scene.nav_mesh(surface).expect("the surface has a mesh");
    !mesh.find_path(START, TARGET).unwrap().is_partial
}

/// Whether a wall that `change` was applied to blocks the way.
fn blocks(change: impl FnOnce(&mut Scene, GameObject)) -> bool {
    let mut scene = test_scene();
    spawn_ground(&mut scene);
    let wall = spawn_wall(&mut scene);
    let surface = spawn_surface(
        &mut scene,
        ComponentNavMeshSurface {
            groups: GroupMask(0b11),
            ..Default::default()
        },
    );
    change(&mut scene, wall);
    scene.start();
    !is_open(&scene, surface)
}

fn with_body(ty: RigidBodyType) -> impl FnOnce(&mut Scene, GameObject) {
    move |scene, wall| {
        scene.add_component(
            wall,
            ComponentRigidBody {
                ty,
                ..Default::default()
            },
        );
    }
}

fn in_groups(memberships: u32) -> impl FnOnce(&mut Scene, GameObject) {
    move |scene, wall| {
        scene.write_component::<ComponentCollider, _>(wall, |collider| {
            collider.groups = CollisionGroups::new(memberships, u32::MAX);
        });
    }
}

#[test]
fn colliders_that_stand_still_count() {
    assert!(blocks(|_, _| {}));
    assert!(blocks(with_body(RigidBodyType::Fixed)));
    assert!(!blocks(with_body(RigidBodyType::Dynamic)));
    assert!(!blocks(with_body(RigidBodyType::KinematicPositionBased)));
    assert!(!blocks(with_body(RigidBodyType::KinematicVelocityBased)));
    // A collider belongs to the body of an object above it.
    assert!(!blocks(|scene, wall| {
        let parent = scene.create(None, None);
        scene.add_component(parent, ComponentRigidBody::default());
        scene.set_parent(wall, Some(parent)).unwrap();
    }));
}

#[test]
fn disabled_colliders_and_those_in_other_groups_do_not_count() {
    assert!(!blocks(|scene, wall| {
        scene.set_component_enabled::<ComponentCollider>(wall, false);
    }));
    assert!(!blocks(|scene, wall| {
        with_body(RigidBodyType::Fixed)(scene, wall);
        scene.set_component_enabled::<ComponentRigidBody>(wall, false);
    }));
    assert!(!blocks(in_groups(0b100)));
    assert!(blocks(in_groups(0b110)));
}

#[test]
fn only_what_is_in_the_box_counts() {
    let mut scene = test_scene();
    spawn_ground(&mut scene);
    let surface = spawn_surface(
        &mut scene,
        ComponentNavMeshSurface {
            center: vec3(4.0, 0.0, 0.0),
            size: vec3(8.0, 4.0, 8.0),
            ..Default::default()
        },
    );
    scene.set_transform(surface, &nalgebra_glm::translation(&vec3(-1.0, 0.0, 0.0)));
    scene.start();
    let mesh = scene.nav_mesh(surface).unwrap();
    let xs = || mesh.ground().flatten().map(|point| point.x);
    assert!(xs().all(|x| (-1.0..=7.0).contains(&x)));
    assert!(xs().any(|x| x < 0.0) && xs().any(|x| x > 6.0));
}

#[test]
fn every_shape_can_be_walked_on() {
    let registries = test_registries();
    let mut mesh = Mesh::new();
    mesh.vertices = vec![
        vec3(-1.0, 0.0, -1.0),
        vec3(-1.0, 0.0, 1.0),
        vec3(1.0, 0.0, 1.0),
        vec3(1.0, 0.0, -1.0),
        vec3(0.0, -1.0, 0.0),
    ];
    // The square on top, and the sides of the pyramid below it, in the winding that
    // imported meshes have.
    mesh.indices = vec![0, 2, 1, 0, 3, 2, 1, 4, 0, 2, 4, 1, 3, 4, 2, 0, 4, 3];
    let mesh = registries.assets().create("ground".into(), mesh).unwrap();
    let mesh = || AssetRef::from_id(mesh.id());
    let large = vec3(4.0, 4.0, 4.0);
    let one = vec3(1.0, 1.0, 1.0);
    for (shape, scale, top) in [
        (ColliderShape::Sphere { radius: 4.0 }, one, 4.0),
        (
            ColliderShape::Capsule {
                orientation: Orientation::X,
                height: 4.0,
                radius: 4.0,
            },
            one,
            4.0,
        ),
        (
            ColliderShape::Cone {
                height: 1.0,
                radius: 6.0,
            },
            one,
            1.0,
        ),
        // Only mesh shapes take the scale.
        (
            ColliderShape::Cuboid {
                half_extents: large,
            },
            large,
            4.0,
        ),
        (ColliderShape::ConvexHull { mesh: mesh() }, large, 0.0),
        (ColliderShape::TriangleMesh { mesh: mesh() }, large, 0.0),
        // A mirrored mesh still has its outside on the outside.
        (
            ColliderShape::TriangleMesh { mesh: mesh() },
            vec3(-4.0, 4.0, 4.0),
            0.0,
        ),
    ] {
        let mut scene = registries.scene();
        let object = scene.create(None, None);
        scene.set_transform(object, &nalgebra_glm::scaling(&scale));
        scene.add_component(
            object,
            ComponentCollider {
                shape,
                ..Default::default()
            },
        );
        let surface = spawn_surface(
            &mut scene,
            ComponentNavMeshSurface {
                size: vec3(20.0, 20.0, 20.0),
                ..Default::default()
            },
        );
        scene.start();
        let mesh = scene.nav_mesh(surface).unwrap();
        let above = vec3(0.0, top, 0.0);
        let nearest = mesh.nearest_point(above).expect("there is ground");
        assert!((nearest - above).norm() < 0.35, "{nearest} for {above}");
    }
}

/// Puts a wall in the way when the scene starts.
#[component(uuid = "8a4e0c5d-71f2-4b39-b6d8-2f9c3e7a1d60", hooks(Start))]
#[derive(Default)]
struct WallBuilder {}

impl ComponentStart for WallBuilder {
    fn start(_: HookTarget<Self>, ctx: ComponentEventContext) {
        spawn_wall(ctx.scene);
    }
}

#[test]
fn a_scene_starts_with_the_meshes_of_its_saved_colliders() {
    let mut scene = test_scene();
    spawn_ground(&mut scene);
    let surface = spawn_surface(&mut scene, ComponentNavMeshSurface::default());
    let builder = scene.create(None, None);
    scene.add_component(builder, WallBuilder::default());
    scene.prepare();
    assert!(scene.nav_mesh(surface).is_none(), "it has not started");

    scene.start();
    assert_eq!(scene.objects_with::<ComponentCollider>().count(), 2);
    assert!(is_open(&scene, surface));
    scene.prepare();
    assert!(is_open(&scene, surface));
}

#[test]
fn a_surface_in_a_prefab_spawned_during_play_gets_a_mesh_and_a_removed_one_loses_it() {
    let mut scene = test_scene();
    let template = spawn_surface(&mut scene, ComponentNavMeshSurface::default());
    let prefab = scene.create_prefab(template);
    scene.delete(template);
    spawn_ground(&mut scene);
    scene.start();
    spawn_wall(&mut scene);
    let surface = scene.instantiate_prefab(&prefab, None).unwrap();
    scene.prepare();
    assert!(!is_open(&scene, surface));

    scene.remove_component::<ComponentNavMeshSurface>(surface);
    scene.prepare();
    assert!(scene.nav_mesh(surface).is_none());
}

#[test]
fn a_box_too_large_to_generate_gives_no_mesh() {
    let mut scene = test_scene();
    spawn_ground(&mut scene);
    let surface = spawn_surface(
        &mut scene,
        ComponentNavMeshSurface {
            size: vec3(1e5, 10.0, 1e5),
            ..Default::default()
        },
    );
    scene.start();
    assert!(scene.nav_mesh(surface).is_none());
}

#[test]
fn a_preview_follows_the_colliders_of_the_selected_surface() {
    let mut scene = test_scene();
    spawn_ground(&mut scene);
    let wall = spawn_wall(&mut scene);
    let surface = spawn_surface(&mut scene, ComponentNavMeshSurface::default());
    let saved = serde_json::to_string(&scene).unwrap();
    let selected = Some(scene.uuid(surface));

    scene.preview_nav_mesh(selected, true);
    assert!(!is_open(&scene, surface));
    assert_eq!(serde_json::to_string(&scene).unwrap(), saved);

    let aside: Mat4 = nalgebra_glm::translation(&vec3(0.0, 1.5, 12.0));
    scene.set_transform(wall, &aside);
    scene.preview_nav_mesh(selected, true);
    assert!(is_open(&scene, surface));

    scene.preview_nav_mesh(Some(scene.uuid(wall)), true);
    assert!(scene.nav_mesh(surface).is_none());
}

#[test]
fn a_preview_without_waiting_arrives_in_a_later_call() {
    let mut scene = test_scene();
    spawn_ground(&mut scene);
    let surface = spawn_surface(&mut scene, ComponentNavMeshSurface::default());
    let selected = Some(scene.uuid(surface));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while scene.nav_mesh(surface).is_none() {
        assert!(std::time::Instant::now() < deadline);
        scene.preview_nav_mesh(selected, false);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(is_open(&scene, surface));
}
