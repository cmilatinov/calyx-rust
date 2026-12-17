use super::*;
use calyx_engine::component::{
    ComponentBone, ComponentCamera, ComponentMesh, ComponentPointLight, ComponentTransform,
};
use nalgebra_glm::Vec3;

#[test]
fn setting_a_parent_transform_moves_the_child() {
    use nalgebra_glm as glm;
    let registries = calyx_engine::test_support::test_registries();
    let mut scene = registries.scene();
    let parent = scene.create(None, None);
    let child = scene.create(None, Some(parent));
    scene.set_transform(parent, &glm::translation(&Vec3::new(1.0, 0.0, 0.0)));
    scene.set_transform(child, &glm::translation(&Vec3::new(0.0, 1.0, 0.0)));
    assert!((scene.world_transform(child).position - Vec3::new(1.0, 1.0, 0.0)).norm() < 1e-5);

    let component_registry = registries.components();
    let prototype = component_registry
        .component(ComponentTransform::type_uuid())
        .expect("transform should be registered");
    let value = serde_json::json!({
        "transform": {
            "position": [5.0, 0.0, 0.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [1.0, 1.0, 1.0],
        }
    });
    set_component_value(
        &mut scene,
        parent,
        ComponentTransform::type_uuid(),
        prototype,
        &value,
    )
    .expect("the transform should be set");

    let child_world = scene.world_transform(child).position;
    assert!(
        (child_world - Vec3::new(5.0, 1.0, 0.0)).norm() < 1e-5,
        "child world position {child_world:?}"
    );
}

#[test]
fn disabling_a_component_that_cannot_be_disabled_is_a_bad_request() {
    let registries = calyx_engine::test_support::test_registries();
    let components = registries.components();
    for (type_uuid, name) in [
        (ComponentCamera::type_uuid(), "camera"),
        (ComponentMesh::type_uuid(), "mesh"),
        (ComponentPointLight::type_uuid(), "point light"),
    ] {
        assert!(ensure_can_disable(&components, type_uuid, name).is_ok());
    }
    for (type_uuid, name) in [
        (ComponentBone::type_uuid(), "bone"),
        (ComponentTransform::type_uuid(), "transform"),
    ] {
        let (kind, message) = ensure_can_disable(&components, type_uuid, name).unwrap_err();
        assert_eq!(kind, ErrorKind::BadRequest);
        assert!(
            message.contains(&format!("{name} cannot be disabled")),
            "{message}"
        );
    }
}
