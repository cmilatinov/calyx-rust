use super::*;
use crate::assets::mesh::Mesh;
use crate::math::Transform;
use crate::render::{Camera, GizmoOptions};
use crate::test_support::test_scene;

/// How many circles the gizmo of a source draws while `selected` is selected.
fn circles(selected: bool) -> usize {
    let mut scene = test_scene();
    let object = scene.create(None, None);
    scene.add_component(object, ComponentAudioSource::default());
    let camera_transform = Transform::from_xyz(0.0, 0.0, -100.0);
    let mut circle_list = Vec::new();
    let mut gizmos = Gizmos {
        camera: &Camera::default(),
        camera_transform: &camera_transform,
        viewport_size: [1920.0, 1080.0],
        options: GizmoOptions {
            selected: selected.then(|| scene.uuid(object)),
            ..Default::default()
        },
        object_id: 0,
        color: vec4(1.0, 1.0, 1.0, 1.0),
        opacity: 1.0,
        depth_test_enabled: true,
        circle_list: &mut circle_list,
        cube_list: &mut Vec::new(),
        lines_mesh: &mut Mesh::new(),
        points_mesh: &mut Mesh::new(),
        icons_mesh: &mut Mesh::new(),
    };
    let ctx = ComponentReadContext {
        registries: scene.registries(),
        scene: &scene,
        game_object: object,
    };
    ComponentAudioSource::draw_gizmos(HookTarget::new(object), ctx, &mut gizmos);
    circle_list.len()
}

#[test]
fn a_selected_source_shows_its_two_distances() {
    // A sphere is four circles.
    assert_eq!(circles(true), 8);
    assert_eq!(circles(false), 0);
}
