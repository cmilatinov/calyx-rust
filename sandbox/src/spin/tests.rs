use super::*;
use calyx_engine::test_support::{test_scene, HeadlessSceneRunner};
use nalgebra_glm::vec3;

#[test]
fn a_spinning_object_turns_in_place_at_its_speed() {
    let mut scene = test_scene();
    let sails = scene.create(None, None);
    scene.set_transform(
        sails,
        &calyx_engine::math::Transform::from_xyz(1.0, 2.0, 3.0).matrix(),
    );
    scene.add_component(sails, ComponentSpin { speed: 90.0 });
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.set_step_seconds(0.1);
    runner.step_many(10);
    let transform = runner.scene().transform(sails);
    let up = transform.rotation * vec3(1.0, 0.0, 0.0);
    assert!((up - vec3(0.0, 1.0, 0.0)).norm() < 1e-3, "{up:?}");
    assert!((transform.position - vec3(1.0, 2.0, 3.0)).norm() < 1e-5);
}
