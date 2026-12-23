use std::path::Path;
use std::sync::Arc;

use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec3, Mat4, Vec3};
use rapier3d::dynamics::RigidBodyType;
use rapier3d::pipeline::QueryFilter;
use rapier3d::prelude::{ShapeType, SharedShape};
use serde::de::DeserializeSeed;
use uuid::Uuid;

use crate::assets::mesh::Mesh;
use crate::assets::AssetRef;
use crate::component::{ColliderShape, ComponentCollider, ComponentRigidBody, ComponentTransform};
use crate::core::Time;
use crate::physics::{ContactKind, PhysicsConfiguration, PhysicsContext};
use crate::registries::Registries;
use crate::scene::{GameObject, Prefab, PrefabData, Scene};
use crate::test_support::{test_registries, test_registries_with_assets};
use crate::utils::ContextSeed;

type MakeShape = fn(AssetRef<Mesh>) -> ColliderShape;

const HULL: MakeShape = |mesh| ColliderShape::ConvexHull { mesh };
const TRIANGLES: MakeShape = |mesh| ColliderShape::TriangleMesh { mesh };

/// A box from -1 to 1 on each axis.
fn box_mesh() -> Mesh {
    let mut mesh = Mesh::new();
    mesh.vertices = (0..8)
        .map(|corner| {
            let side = |bit: i32| if corner & bit == 0 { -1.0 } else { 1.0 };
            vec3(side(1), side(2), side(4))
        })
        .collect();
    mesh.indices = vec![
        0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6,
        1, 3, 5, 3, 7, 5,
    ];
    mesh
}

/// A V-shaped trough along Z: its rims at y 1, its bottom at y 0.
fn trough_mesh() -> Mesh {
    let mut mesh = Mesh::new();
    mesh.vertices = vec![
        vec3(-1.0, 1.0, -1.0),
        vec3(-1.0, 1.0, 1.0),
        vec3(0.0, 0.0, -1.0),
        vec3(0.0, 0.0, 1.0),
        vec3(1.0, 1.0, -1.0),
        vec3(1.0, 1.0, 1.0),
    ];
    mesh.indices = vec![0, 1, 2, 1, 3, 2, 2, 3, 4, 3, 5, 4];
    mesh
}

fn add_mesh(registries: &Registries, name: &str, mesh: Mesh) -> AssetRef<Mesh> {
    let handle = registries.assets().create(name.into(), mesh).unwrap();
    AssetRef::from_id(handle.id())
}

fn spawn(
    scene: &mut Scene,
    body: Option<RigidBodyType>,
    shape: ColliderShape,
    position: Vec3,
    scale: Vec3,
) -> GameObject {
    let go = scene.create(None, None);
    scene.set_transform(go, &placed(position, scale));
    if let Some(ty) = body {
        scene.add_component(
            go,
            ComponentRigidBody {
                ty,
                ..Default::default()
            },
        );
    }
    scene.add_component(
        go,
        ComponentCollider {
            shape,
            ..Default::default()
        },
    );
    go
}

fn placed(position: Vec3, scale: Vec3) -> Mat4 {
    nalgebra_glm::translation(&position) * nalgebra_glm::scaling(&scale)
}

/// The height at which a ray straight down over `x` first hits, and what.
fn height_at(scene: &Scene, x: f32) -> Option<(GameObject, f32)> {
    let hit = scene.physics().cast_ray(
        vec3(x, 10.0, 0.0),
        vec3(0.0, -1.0, 0.0),
        20.0,
        true,
        QueryFilter::default(),
    )?;
    Some((scene.collider_object(hit.collider)?, hit.point.y))
}

fn assert_height(scene: &Scene, x: f32, object: GameObject, height: f32) {
    let (hit, y) = height_at(scene, x).expect("the ray should hit");
    assert!(hit == object, "the ray hit another object");
    assert!((y - height).abs() < 1e-3, "hit at {y}, not {height}");
}

fn held_shape(scene: &Scene, object: GameObject) -> Option<SharedShape> {
    let handle = scene.physics().entity_collider.get(&object.entity())?;
    Some(scene.physics().colliders[*handle].shared_shape().clone())
}

/// Runs `frames` frames, returning the pairs that started touching.
fn run(scene: &mut Scene, frames: usize) -> Vec<(GameObject, GameObject)> {
    let mut time = Time::new(120.0);
    time.delta_time = 1.0 / 60.0;
    time.time_scale = 1.0;
    let config = PhysicsConfiguration::default();
    let mut started = Vec::new();
    for _ in 0..frames {
        scene.prepare();
        PhysicsContext::update(scene, &time, &config);
        started.extend(
            scene
                .physics()
                .events
                .collisions
                .iter()
                .filter(|event| event.kind == ContactKind::Started)
                .map(|event| (event.object_a, event.object_b)),
        );
    }
    started
}

/// Casts a ray and a sphere at a scaled box of `make`'s kind, then settles a
/// dynamic sphere on it.
fn check_queries_and_contacts(make: MakeShape, shape_type: ShapeType) {
    let registries = test_registries();
    let mesh = add_mesh(&registries, "box", box_mesh());
    let mut scene = registries.scene();
    let ground = spawn(
        &mut scene,
        None,
        make(mesh),
        vec3(0.0, 1.0, 0.0),
        vec3(4.0, 0.5, 2.0),
    );
    scene.prepare();

    let shape = held_shape(&scene, ground).expect("the mesh should make a collider");
    assert!(shape.shape_type() == shape_type);
    // The scaled box is 8 wide and its top is at 1 + 0.5.
    assert_height(&scene, 0.3, ground, 1.5);
    assert_height(&scene, 3.9, ground, 1.5);
    assert!(height_at(&scene, 4.1).is_none());

    let hit = scene
        .physics()
        .cast_shape(
            ColliderShape::Sphere { radius: 0.5 },
            vec3(0.3, 5.0, 0.2),
            UnitQuaternion::identity(),
            vec3(0.0, -1.0, 0.0),
            10.0,
            QueryFilter::default(),
        )
        .expect("the cast sphere should hit");
    assert!(hit.entity == ground.entity());
    assert!((hit.hit.time_of_impact - 3.0).abs() < 1e-2);

    let ball = spawn(
        &mut scene,
        Some(RigidBodyType::Dynamic),
        ColliderShape::Sphere { radius: 0.5 },
        vec3(0.3, 3.0, 0.2),
        vec3(1.0, 1.0, 1.0),
    );
    let started = run(&mut scene, 240);
    let y = scene.world_transform(ball).position.y;
    assert!((y - 2.0).abs() < 0.02, "the ball rests at {y}");
    let speed = ComponentRigidBody::linear_velocity(&scene, ball)
        .unwrap()
        .norm();
    assert!(speed < 0.01, "the ball still moves at {speed}");
    assert!(started
        .iter()
        .any(|&(a, b)| (a, b) == (ball, ground) || (a, b) == (ground, ball)));
}

#[test]
fn queries_and_contacts_work_against_a_convex_hull() {
    check_queries_and_contacts(HULL, ShapeType::ConvexPolyhedron);
}

#[test]
fn queries_and_contacts_work_against_a_triangle_mesh() {
    check_queries_and_contacts(TRIANGLES, ShapeType::TriMesh);
}

#[test]
fn a_hull_fills_the_hollow_a_triangle_mesh_keeps() {
    let registries = test_registries();
    let mesh = add_mesh(&registries, "trough", trough_mesh());
    for (make, height) in [(HULL, 1.0), (TRIANGLES, 0.0)] {
        let mut scene = registries.scene();
        let trough = spawn(
            &mut scene,
            None,
            make(mesh.clone()),
            Vec3::zeros(),
            vec3(1.0, 1.0, 1.0),
        );
        scene.prepare();
        assert_height(&scene, 0.0, trough, height);
    }
}

#[test]
fn a_dynamic_hull_settles() {
    let registries = test_registries();
    let mesh = add_mesh(&registries, "box", box_mesh());
    let mut scene = registries.scene();
    spawn(
        &mut scene,
        None,
        TRIANGLES(mesh.clone()),
        Vec3::zeros(),
        vec3(10.0, 1.0, 10.0),
    );
    let hull = spawn(
        &mut scene,
        Some(RigidBodyType::Dynamic),
        HULL(mesh),
        vec3(0.0, 3.0, 0.0),
        vec3(0.5, 0.5, 0.5),
    );
    run(&mut scene, 240);
    let y = scene.world_transform(hull).position.y;
    assert!((y - 1.5).abs() < 0.02, "the hull rests at {y}");
}

#[test]
fn a_dynamic_body_refuses_a_triangle_mesh() {
    let registries = test_registries();
    let mesh = add_mesh(&registries, "box", box_mesh());
    let mut scene = registries.scene();
    let one = vec3(1.0, 1.0, 1.0);
    let body = spawn(
        &mut scene,
        Some(RigidBodyType::Dynamic),
        TRIANGLES(mesh.clone()),
        Vec3::zeros(),
        one,
    );
    // A collider on a child attaches to the same body.
    let child = scene.create(None, Some(body));
    scene.add_component(
        child,
        ComponentCollider {
            shape: TRIANGLES(mesh),
            ..Default::default()
        },
    );
    run(&mut scene, 3);
    for object in [body, child] {
        assert!(held_shape(&scene, object).is_none());
        assert!(scene.physics().refused_colliders.contains(&object.entity()));
    }

    // Static and kinematic bodies take it, and turning dynamic drops it.
    for (ty, held) in [
        (RigidBodyType::Fixed, true),
        (RigidBodyType::Dynamic, false),
        (RigidBodyType::KinematicPositionBased, true),
        (RigidBodyType::KinematicVelocityBased, true),
    ] {
        scene.write_component::<ComponentRigidBody, _>(body, |rb| rb.ty = ty);
        run(&mut scene, 1);
        assert_eq!(held_shape(&scene, body).is_some(), held, "{ty:?}");
        assert_eq!(held_shape(&scene, child).is_some(), held, "{ty:?}");
    }
    assert!(scene.physics().refused_colliders.is_empty());
}

#[test]
fn colliders_share_a_shape_per_mesh_and_scale() {
    let registries = test_registries();
    let mesh = add_mesh(&registries, "box", box_mesh());
    let mut scene = registries.scene();
    let one = vec3(1.0, 1.0, 1.0);
    let a = spawn(&mut scene, None, HULL(mesh.clone()), Vec3::zeros(), one);
    let b = spawn(
        &mut scene,
        None,
        HULL(mesh.clone()),
        vec3(5.0, 0.0, 0.0),
        one,
    );
    let shape = |scene: &Scene, object| held_shape(scene, object).unwrap().0;

    scene.prepare();
    let first = shape(&scene, a);
    assert!(Arc::ptr_eq(&first, &shape(&scene, b)));
    assert_eq!(scene.physics().mesh_shapes.len(), 1);

    // Nothing changed, so nothing is built.
    scene.prepare();
    assert!(Arc::ptr_eq(&first, &shape(&scene, a)));

    // A new scale makes a new shape and leaves the other's alone.
    scene.set_transform(b, &placed(vec3(5.0, 0.0, 0.0), vec3(1.0, 3.0, 1.0)));
    scene.prepare();
    assert_height(&scene, 5.0, b, 3.0);
    assert!(Arc::ptr_eq(&first, &shape(&scene, a)));
    assert_eq!(scene.physics().mesh_shapes.len(), 2);

    // A shape no collider uses is dropped.
    scene.delete(b);
    scene.prepare();
    assert_eq!(scene.physics().mesh_shapes.len(), 1);
}

/// Writes a box as an OBJ file, its top at `top`.
fn write_box_obj(path: &Path, top: f32) {
    let mesh = box_mesh();
    let mut obj = String::new();
    for vertex in &mesh.vertices {
        let y = if vertex.y > 0.0 { top } else { vertex.y };
        obj += &format!("v {} {y} {}\n", vertex.x, vertex.z);
    }
    for face in mesh.indices.chunks_exact(3) {
        obj += &format!("f {} {} {}\n", face[0] + 1, face[1] + 1, face[2] + 1);
    }
    std::fs::write(path, obj).unwrap();
}

#[test]
fn a_reloaded_mesh_rebuilds_its_shapes() {
    let root = std::env::temp_dir().join(format!("calyx-mesh-collider-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("block.obj");
    write_box_obj(&path, 1.0);
    let registries = test_registries_with_assets(vec![root.clone()]);
    let id = registries.assets().asset_id_from_path(&path).unwrap();
    let mut scene = registries.scene();
    let one = vec3(1.0, 1.0, 1.0);
    let hull = spawn(
        &mut scene,
        None,
        HULL(AssetRef::from_id(id)),
        Vec3::zeros(),
        one,
    );
    let triangles = spawn(
        &mut scene,
        None,
        TRIANGLES(AssetRef::from_id(id)),
        vec3(5.0, 0.0, 0.0),
        one,
    );
    scene.prepare();
    assert_height(&scene, 0.3, hull, 1.0);
    assert_height(&scene, 5.3, triangles, 1.0);

    write_box_obj(&path, 2.0);
    registries.assets().reload_by_id::<Mesh>(id).unwrap();
    scene.prepare();
    assert_height(&scene, 0.3, hull, 2.0);
    assert_height(&scene, 5.3, triangles, 2.0);
    assert_eq!(scene.physics().mesh_shapes.len(), 2);

    drop(scene);
    drop(registries);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_mesh_that_makes_no_shape_leaves_the_collider_out() {
    let registries = test_registries();
    let mut flat = box_mesh();
    for vertex in &mut flat.vertices {
        vertex.y = 0.0;
    }
    let mut line = box_mesh();
    for vertex in &mut line.vertices {
        *vertex = vec3(vertex.x, 0.0, 0.0);
    }
    let mut no_triangles = box_mesh();
    no_triangles.indices.clear();
    let empty = add_mesh(&registries, "empty", Mesh::new());
    let one = vec3(1.0, 1.0, 1.0);
    for shape in [
        HULL(AssetRef::default()),
        TRIANGLES(AssetRef::default()),
        HULL(empty.clone()),
        TRIANGLES(empty),
        HULL(add_mesh(&registries, "line", line)),
        TRIANGLES(add_mesh(&registries, "no_triangles", no_triangles)),
    ] {
        let mut scene = registries.scene();
        let object = spawn(
            &mut scene,
            None,
            ColliderShape::Sphere { radius: 1.0 },
            Vec3::zeros(),
            one,
        );
        scene.prepare();
        assert!(held_shape(&scene, object).is_some());
        scene.write_component::<ComponentCollider, _>(object, |c| c.shape = shape);
        scene.prepare();
        assert!(held_shape(&scene, object).is_none());
        assert!(height_at(&scene, 0.0).is_none());
        // A primitive brings the collider back.
        scene.write_component::<ComponentCollider, _>(object, |c| {
            c.shape = ColliderShape::Sphere { radius: 1.0 }
        });
        scene.prepare();
        assert_height(&scene, 0.0, object, 1.0);
    }

    // Parry decides whether a flat hull is a shape; it must not panic.
    let flat = add_mesh(&registries, "flat", flat);
    let mut scene = registries.scene();
    spawn(&mut scene, None, HULL(flat), Vec3::zeros(), one);
    scene.prepare();
}

#[test]
fn mesh_shapes_round_trip_in_scenes_and_prefabs() {
    let registries = test_registries();
    let mesh = add_mesh(&registries, "box", box_mesh());
    for make in [HULL, TRIANGLES] {
        let shape = make(mesh.clone());
        let mut scene = registries.scene();
        let one = vec3(1.0, 1.0, 1.0);
        let object = spawn(&mut scene, None, shape.clone(), Vec3::zeros(), one);
        let id = scene.uuid(object);
        let read = |scene: &Scene, object| {
            scene.read_component::<ComponentCollider, _, _>(object, |c| c.shape.clone())
        };

        let saved = serde_json::to_string(&scene).unwrap();
        let mut loaded: Scene = ContextSeed::<Registries, Scene>::new(&registries)
            .deserialize(&mut serde_json::Deserializer::from_str(&saved))
            .unwrap();
        let object_loaded = loaded.find(id).unwrap();
        assert!(read(&loaded, object_loaded).as_ref() == Some(&shape));
        loaded.prepare();
        assert_height(&loaded, 0.0, object_loaded, 1.0);

        let saved = serde_json::to_string(&scene.create_prefab(object)).unwrap();
        let prefab: Prefab = serde_json::from_str::<PrefabData>(&saved).unwrap().into();
        let mut target = registries.scene();
        target.instantiate_prefab(&prefab, None).unwrap();
        target.prepare();
        let instance = target
            .objects_with::<ComponentCollider>()
            .next()
            .expect("the prefab should hold the collider");
        assert!(read(&target, instance).as_ref() == Some(&shape));
        assert!(target.has::<ComponentTransform>(instance));
        assert_height(&target, 0.0, instance, 1.0);
    }
}
