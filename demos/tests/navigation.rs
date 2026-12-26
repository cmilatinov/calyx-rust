//! The navigation demo's meshes and agents.

use calyx_engine::component::ComponentID;
use calyx_engine::navigation::{ComponentNavMeshAgent, NavMeshAgentState};
use calyx_engine::scene::{GameObject, Scene, SceneData};
use calyx_engine::test_support::{HeadlessSceneRunner, TestAssets};
use nalgebra_glm::{scaling, translation, vec3};

fn demo_scene() -> Scene {
    let copy = TestAssets::engine();
    let registries = copy.registries();
    registries.reload_types(|types| demos::plugin_main(types));
    let source = include_str!("../assets/navigation/navigation_demo.cxscene");
    let data: SceneData = serde_json::from_str(source).unwrap();
    Scene::load(&registries, data).0
}

fn object(scene: &Scene, name: &str) -> GameObject {
    scene
        .objects_with::<ComponentID>()
        .find(|&object| scene.name(object) == name)
        .expect("the demo has the object")
}

fn agent_state(runner: &HeadlessSceneRunner, agent: GameObject) -> Option<NavMeshAgentState> {
    let read = |agent: &ComponentNavMeshAgent| agent.state();
    runner.scene().read_component(agent, read)
}

#[test]
fn a_path_leads_around_the_walls_and_up_the_ramp() {
    let mut scene = demo_scene();
    scene.start();
    let surface = object(&scene, "Navigation Surface");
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
        let agent = object(runner.scene(), "Agent");
        let positions: Vec<_> = (0..1200)
            .map(|_| {
                runner.step();
                runner.scene().world_transform(agent).position
            })
            .collect();
        assert_eq!(
            agent_state(&runner, agent),
            Some(NavMeshAgentState::Arrived)
        );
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

#[test]
fn the_agent_in_the_yard_takes_the_other_way_when_the_gate_closes() {
    // Whether the agent came through the opening away from the gate.
    let run = |closes: bool| {
        let mut runner = HeadlessSceneRunner::from_scene(demo_scene());
        let agent = object(runner.scene(), "Yard Agent");
        runner.step_many(120);
        if closes {
            let gate = object(runner.scene(), "Gate");
            let scale = runner.scene().world_transform(gate).scale;
            let closed = translation(&vec3(0.0, 1.25, 16.5)) * scaling(&scale);
            runner.scene_mut().set_transform(gate, &closed);
        }
        let mut took_the_other_way = false;
        for _ in 0..900 {
            runner.step();
            let position = runner.scene().world_transform(agent).position;
            took_the_other_way |= position.x.abs() < 0.5 && position.z > 24.0;
        }
        assert_eq!(
            agent_state(&runner, agent),
            Some(NavMeshAgentState::Arrived)
        );
        took_the_other_way
    };
    assert!(!run(false));
    assert!(run(true));
}
