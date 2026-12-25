//! What a view leaves out when it switches off shadows or effects of its scene.

use super::*;
use crate::component::{
    AntiAliasingMethod, ComponentAntiAliasing, ComponentBloom, ComponentColorGrading,
};

/// The passes of the last chain, in order.
fn passes(renderer: &SceneRenderer) -> Vec<&str> {
    let plan = renderer.last_post_process_plan();
    let passes = plan.passes.iter();
    passes
        .map(|planned| renderer.post_process().passes()[planned.pass].name())
        .collect()
}

#[test]
fn a_view_without_shadows_runs_no_shadow_pass_and_frees_the_maps() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let cube = context.assets().cube().expect("missing cube mesh");
    let material = pbr_material(&context, "test/switched_off_shadows");
    let mut builder = SceneBuilder::new(context.clone());
    sun_over_box(&mut builder, &context, &cube, &material);
    let scene = builder.finish();
    let options = SceneRendererOptions {
        shadows: true,
        ..Default::default()
    };
    let mut renderer = SceneRenderer::new(&context, options, (64, 64)).unwrap();
    let (camera, transform) = overhead_camera();
    let mut cascades = |shadows| {
        let view = SceneView {
            shadows,
            ..SceneView::new(&camera, &transform)
        };
        renderer.render_scene_base(&view, &scene, None, None);
        renderer.finalize_scene();
        (
            renderer.shadow_stats().cascades,
            renderer.shadow_maps_allocated().0,
        )
    };
    let all = (SHADOW_CASCADE_COUNT, true);
    assert_eq!(
        [true, false, true].map(&mut cascades),
        [all, (0, false), all]
    );
}

#[test]
fn an_effect_that_a_view_switches_off_runs_no_pass_and_stays_listed() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let mut builder = SceneBuilder::new(context.clone());
    let volume = builder.spawn("volume");
    builder.add_component(volume, ComponentGlobalPostProcessVolume::default());
    builder.add_component(volume, ComponentAmbientOcclusion::default());
    builder.add_component(volume, ComponentBloom::default());
    builder.add_component(volume, ComponentColorGrading::default());
    builder.add_component(volume, ComponentOutline::default());
    let anti_aliasing = ComponentAntiAliasing {
        method: AntiAliasingMethod::Taa,
        ..Default::default()
    };
    builder.add_component(volume, anti_aliasing);
    let scene = builder.finish();
    let mut renderer = renderer(&context, 1, (32, 32));
    let (camera, transform) = front_camera(1.0, 5.0);
    let mut listed = vec![
        ComponentAmbientOcclusion::type_uuid(),
        ComponentAntiAliasing::type_uuid(),
        ComponentBloom::type_uuid(),
        ComponentColorGrading::type_uuid(),
        ComponentOutline::type_uuid(),
        ComponentTonemap::type_uuid(),
    ];
    listed.sort();
    let mut draw = |effects_off: &[Uuid]| {
        let view = SceneView {
            continuous: true,
            effects_off,
            ..SceneView::new(&camera, &transform)
        };
        renderer.render_scene_base(&view, &scene, None, None);
        renderer.finalize_scene();
        let mut effects: Vec<_> = renderer.post_process_settings().view_effects().collect();
        effects.sort();
        assert_eq!(effects, listed);
        let occludes = renderer.ambient_occlusion().target_size().is_some();
        let moves = renderer.motion_vectors.target().is_some();
        (passes(&renderer).join(" "), occludes, moves)
    };

    let all = "bloom tonemap color_grading outline taa";
    assert_eq!(draw(&[]), (all.into(), true, true));
    for (effect, expected) in [
        (
            ComponentBloom::type_uuid(),
            ("tonemap color_grading outline taa", true, true),
        ),
        (
            ComponentTonemap::type_uuid(),
            ("bloom color_grading outline taa", true, true),
        ),
        (
            ComponentOutline::type_uuid(),
            ("bloom tonemap color_grading taa", true, true),
        ),
        (ComponentAmbientOcclusion::type_uuid(), (all, false, true)),
        (
            ComponentAntiAliasing::type_uuid(),
            ("bloom tonemap color_grading outline", true, false),
        ),
    ] {
        let (passes, occludes, moves) = expected;
        assert_eq!(draw(&[effect]), (passes.into(), occludes, moves));
    }
    assert_eq!(draw(&listed.clone()), (String::new(), false, false));
    assert_eq!(draw(&[]), (all.into(), true, true), "on again");
}
