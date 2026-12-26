//! A navigation surface over the arena, added in memory: the saved scene has
//! none.

// Matches the crates under test: the particle system component nests deep
// enough that proving it `Send`/`Sync` passes the default limit.
#![recursion_limit = "256"]

use std::sync::Arc;

use calyx_engine::component::GroupMask;
use calyx_engine::navigation::ComponentNavMeshSurface;
use calyx_engine::scene::{GameObject, Scene};
use calyx_engine::test_support::{HeadlessSceneRunner, TestAssets};
use nalgebra_glm::vec3;
use sandbox::collision::HULL_GROUP;
use sandbox::spawn::ComponentSpawnPoint;

/// The arena before it starts, and its surface.
fn arena(copy: &TestAssets, dynamic: bool) -> (Scene, GameObject) {
    let registries = copy.registries();
    registries.reload_types(|types| sandbox::plugin_main(types));
    let mut scene = registries
        .assets()
        .reload_by_path::<Scene>(&copy.sandbox_root().join("game/scenes/arena.cxscene"))
        .expect("the arena loads")
        .read()
        .clone();
    let surface = scene.create(None, None);
    scene.add_component(
        surface,
        ComponentNavMeshSurface {
            center: vec3(0.0, 2.0, 22.0),
            size: vec3(88.0, 8.0, 88.0),
            agent_radius: 1.0,
            agent_height: 1.5,
            // What stops a tank, so brush does not count.
            groups: GroupMask(HULL_GROUP),
            dynamic,
            ..Default::default()
        },
    );
    (scene, surface)
}

#[test]
fn every_spawn_point_of_the_arena_can_be_reached_from_the_first() {
    let copy = TestAssets::game();
    let (mut scene, surface) = arena(&copy, false);
    scene.start();

    let mesh = scene.nav_mesh(surface).expect("the arena has a mesh");
    let spawns: Vec<_> = scene
        .objects_with::<ComponentSpawnPoint>()
        .map(|spawn| scene.world_transform(spawn).position)
        .collect();
    assert!(spawns.len() >= 2);
    for &spawn in &spawns[1..] {
        let path = mesh.find_path(spawns[0], spawn).unwrap();
        assert!(!path.is_partial, "{} to {spawn}: {path:?}", spawns[0]);
    }
}

#[test]
fn a_dynamic_mesh_of_the_arena_is_not_generated_again_while_nothing_changes() {
    let copy = TestAssets::game();
    let (scene, surface) = arena(&copy, true);
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    // Start hooks may spawn colliders, which the first frames take in.
    runner.step_many(30);
    let before = runner.scene().nav_mesh(surface).expect("a mesh");
    runner.step_many(120);
    let after = runner.scene().nav_mesh(surface).expect("a mesh");
    assert!(Arc::ptr_eq(&before, &after));
}
