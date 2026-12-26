//! The navigation demo's mesh and agent.

use calyx_engine::component::Component;
use calyx_engine::navigation::{ComponentNavMeshAgent, ComponentNavMeshSurface, NavMeshAgentState};
use calyx_engine::scene::{GameObject, Scene, SceneData};
use calyx_engine::test_support::{HeadlessSceneRunner, TestAssets};
use nalgebra_glm::vec3;

fn demo_scene() -> Scene {
    let copy = TestAssets::engine();
    let registries = copy.registries();
    registries.reload_types(|types| demos::plugin_main(types));
    let source = include_str!("../assets/navigation/navigation_demo.cxscene");
    let data: SceneData = serde_json::from_str(source).unwrap();
    Scene::load(&registries, data).0
}

fn object_with<C: Component + 'static>(scene: &Scene) -> GameObject {
    scene
        .objects_with::<C>()
        .next()
        .expect("the demo has an object with the component")
}

#[test]
fn a_path_leads_around_the_walls_and_up_the_ramp() {
    let mut scene = demo_scene();
    scene.start();
    let surface = object_with::<ComponentNavMeshSurface>(&scene);
    let mesh = scene.nav_mesh(surface).expect("the surface has a mesh");
    let path = mesh
        .find_path(vec3(-13.0, 0.0, -9.0), vec3(11.0, 2.0, -7.0))
        .unwrap();
    assert!(!path.is_partial, "{path:?}");
    // Around one end of each wall, and onto the ramp near its foot, where its
    // side is no higher than a step.
    assert!(path.points.iter().any(|point| point.z > 4.0));
    assert!(path.points.iter().any(|point| point.z < -4.0));
    assert!(path
        .points
        .iter()
        .any(|point| point.x > 9.0 && point.z > 2.6));
}

#[test]
fn the_agent_walks_around_the_walls_and_up_the_ramp() {
    let run = || {
        let mut runner = HeadlessSceneRunner::from_scene(demo_scene());
        let agent = object_with::<ComponentNavMeshAgent>(runner.scene());
        let positions: Vec<_> = (0..1200)
            .map(|_| {
                runner.step();
                runner.scene().world_transform(agent).position
            })
            .collect();
        let state = runner
            .scene()
            .read_component::<ComponentNavMeshAgent, _, _>(agent, |agent| agent.state());
        assert_eq!(state, Some(NavMeshAgentState::Arrived));
        positions
    };
    let positions = run();
    // Around one end of each wall, and up to the platform.
    assert!(positions.iter().any(|point| point.z > 4.0));
    assert!(positions
        .iter()
        .any(|point| point.x > 0.0 && point.z < -4.0));
    let end = positions.last().unwrap();
    assert!((end - vec3(11.0, 2.0, -7.0)).norm() < 0.5, "{end}");
    // The same run again ends up in the same places.
    assert_eq!(positions, run());
}
