//! What a renderer counts of its draws while the profiler records.

use super::*;
use crate::profiler;

/// Renders `scene` once from [`overhead_camera`] and returns what was counted.
fn counts(
    context: &Registries,
    scene: &Scene,
    particles: &ParticleSimulation,
    shadows: bool,
) -> Option<RenderCounts> {
    let options = SceneRendererOptions {
        shadows,
        object_ids: false,
        ..Default::default()
    };
    let mut renderer = SceneRenderer::new(context, options, (64, 64)).unwrap();
    let (camera, transform) = overhead_camera();
    let view = SceneView::new(&camera, &transform);
    renderer.render_scene_base(&view, scene, Some(particles), None);
    renderer.finalize_scene();
    renderer.render_counts()
}

#[test]
fn a_recorded_render_counts_its_draws_static_batches_and_shadow_lights() {
    let _capture = profiler::tests::CAPTURE.lock();
    let assets = TestAssets::engine();
    let context = assets.registries();
    let cube = context.assets().cube().unwrap();
    let material = pbr_material(&context, "test/counts");
    let mut builder = SceneBuilder::new(context.clone());
    let one = Vec3::repeat(1.0);
    let spawn = |builder: &mut SceneBuilder, name, position, scale| {
        spawn_box(builder, name, &cube, &material, position, scale)
    };
    // The ground and the crate merge into one static batch. The distant box is in a
    // chunk of its own, out of the view and of every cascade.
    spawn(&mut builder, "ground", Vec3::zeros(), vec3(8.0, 0.1, 8.0));
    spawn(&mut builder, "crate", vec3(2.0, 0.5, 0.0), one);
    spawn(&mut builder, "distant", vec3(0.0, 0.5, 300.0), one);
    // These two can move, so they stay two instances of one draw.
    for x in [-1.0, -3.0] {
        let object = spawn(&mut builder, "moving", vec3(x, 0.5, 0.0), one);
        builder.add_component(object, crate::component::ComponentRigidBody::default());
    }
    spawn_particle(&mut builder, "spark", vec3(0.0, 2.0, 0.0), Color::RED, 0.5);
    spawn_sun(&mut builder, vec3(1.0, -1.0, 0.0));
    let scene = builder.finish();
    let mut particles = ParticleSimulation::new();
    particles.simulate(&scene, context.render_context(), 0.0);

    assert_eq!(counts(&context, &scene, &particles, true), None);

    let request = profiler::request_capture();
    profiler::new_frame();
    let lit = counts(&context, &scene, &particles, true);
    let without_shadows = counts(&context, &scene, &particles, false);
    drop(request);
    profiler::new_frame();

    // The static batch and the moving boxes are 2 draws of 3 instances, with 12
    // triangles for each of the 4 boxes. The particle is a quad, and the lighting and
    // the tone mapping are a full-screen triangle each.
    let camera = RenderCounts {
        draw_calls: 2 + 1 + 2,
        triangles: 4 * 12 + 2 + 2,
        instances: 3 + 1 + 2,
        static_batches_drawn: 1,
        static_batches_culled: 1,
        shadow_lights: 0,
    };
    assert_eq!(without_shadows, Some(camera));
    // Each cascade draws the boxes again.
    let cascades = SHADOW_CASCADE_COUNT as u32;
    let expected = RenderCounts {
        draw_calls: camera.draw_calls + 2 * cascades,
        triangles: camera.triangles + u64::from(4 * 12 * cascades),
        instances: camera.instances + u64::from(3 * cascades),
        shadow_lights: 1,
        ..camera
    };
    assert_eq!(lit, Some(expected));
}
