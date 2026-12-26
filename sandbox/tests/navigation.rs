//! A navigation surface over the arena, added in memory: the saved scene has
//! none.

// Matches the crates under test: the particle system component nests deep
// enough that proving it `Send`/`Sync` passes the default limit.
#![recursion_limit = "256"]

use calyx_engine::component::GroupMask;
use calyx_engine::navigation::ComponentNavMeshSurface;
use calyx_engine::scene::Scene;
use calyx_engine::test_support::TestAssets;
use nalgebra_glm::vec3;
use sandbox::collision::HULL_GROUP;
use sandbox::spawn::ComponentSpawnPoint;

#[test]
fn every_spawn_point_of_the_arena_can_be_reached_from_the_first() {
    let copy = TestAssets::game();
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
            ..Default::default()
        },
    );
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
