//! The navigation demo's mesh.

use calyx_engine::navigation::ComponentNavMeshSurface;
use calyx_engine::scene::{GameObject, Scene, SceneData};
use calyx_engine::test_support::TestAssets;
use nalgebra_glm::vec3;

#[test]
fn a_path_leads_around_the_walls_and_up_the_ramp() {
    let copy = TestAssets::engine();
    let registries = copy.registries();
    registries.reload_types(|types| demos::plugin_main(types));
    let source = include_str!("../assets/navigation/navigation_demo.cxscene");
    let data: SceneData = serde_json::from_str(source).unwrap();
    let (mut scene, _) = Scene::load(&registries, data);
    scene.start();

    let surface: GameObject = scene
        .objects_with::<ComponentNavMeshSurface>()
        .next()
        .expect("the demo has a surface");
    let mesh = scene.nav_mesh(surface).expect("the surface has a mesh");
    let path = mesh
        .find_path(vec3(-13.0, 0.0, -9.0), vec3(11.0, 2.0, -7.0))
        .unwrap();
    assert!(!path.is_partial, "{path:?}");
    // Around one end of each wall, and onto the ramp from its foot.
    assert!(path.points.iter().any(|point| point.z > 4.0));
    assert!(path.points.iter().any(|point| point.z < -4.0));
    assert!(path
        .points
        .iter()
        .any(|point| point.x > 9.0 && point.z > 3.0));
}
