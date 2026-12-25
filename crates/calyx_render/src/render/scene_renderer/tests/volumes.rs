use super::*;
use crate::component::{ComponentBloom, ComponentLocalPostProcessVolume, LocalVolumeShape};
use crate::test_support::{spawn_volumes, volume};

#[test]
fn the_scene_renderer_resolves_settings_at_the_camera_it_draws_with() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let mut scene = context.scene();
    spawn_volumes(&mut scene, &[volume(true, 0, 0.0)]);
    let bloom = ComponentBloom {
        intensity: 1.0,
        radius: 6,
        ..Default::default()
    };
    let local = scene.create(None, None);
    scene.set_transform(local, &Transform::from_xyz(20.0, 0.0, 0.0).matrix());
    scene.add_component(
        local,
        ComponentLocalPostProcessVolume {
            shape: LocalVolumeShape::Box {
                half_extents: vec3(1.0, 1.0, 1.0),
            },
            blend_distance: 2.0,
            weight: 1.0,
            priority: 0,
            ..Default::default()
        },
    );
    scene.add_component(local, bloom);
    let mut renderer = SceneRenderer::new(&context, Default::default(), (4, 4))
        .expect("scene renderer should load its assets");
    let camera = Camera::new(1.0, 60f32.to_radians(), 0.1, 100.0);
    let mut frame = |position: Vec3| {
        let transform =
            Transform::from_components(position, UnitQuaternion::identity(), vec3(1.0, 1.0, 1.0));
        renderer.render_scene_base(&SceneView::new(&camera, &transform), &scene, None, None);
        renderer.finalize_scene();
        renderer
            .post_process_settings()
            .get::<ComponentBloom>()
            .copied()
    };
    assert_eq!(frame(Vec3::zeros()), None, "outside the volume");
    assert_eq!(frame(vec3(20.0, 0.0, 0.0)), Some(bloom), "inside it");
}
