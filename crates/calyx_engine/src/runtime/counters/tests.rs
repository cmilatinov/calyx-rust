use super::*;
use crate::component::{ComponentCollider, ComponentParticleSystem, ComponentRigidBody};
use crate::context::{GameContext, UpdatedScene};
use crate::input::Input;
use crate::profiler::{ProfileReport, RangeReport};
use crate::test_support::TestAssets;

/// The profile of one frame that counts the scene of `game` and `render`.
fn profile(game: &GameContext, render: Option<RenderCounts>) -> ProfileReport {
    let request = profiler::request_capture();
    profiler::new_frame();
    let frame = profiler::first_captured_frame();
    record(game, render);
    profiler::new_frame();
    drop(request);
    profiler::new_frame();
    let RangeReport::Ready { report, .. } = profiler::report_range(frame, 1) else {
        panic!("the frame was recorded");
    };
    *report
}

fn record(game: &GameContext, render: Option<RenderCounts>) {
    let context = game.registries.render_context();
    let scene = game.scenes.current_scene();
    record_frame_counters(context, scene, &game.particles, render);
}

fn last(report: &ProfileReport, name: &str) -> Option<u64> {
    let mut counters = report.counters.iter();
    Some(counters.find(|counter| counter.name == name)?.last)
}

#[test]
fn a_recorded_frame_counts_the_scene_and_the_gpu_memory() {
    let _capture = profiler::tests::CAPTURE.lock();
    let assets = TestAssets::engine();
    let mut game = GameContext::new(assets.registries());
    let scene = game.scenes.current_scene_mut();
    let already_there = scene.objects().count() as u64;
    for _ in 0..3 {
        let object = scene.create(None, None);
        scene.add_component(object, ComponentCollider::default());
    }
    let falling = scene.create(None, None);
    scene.add_component(falling, ComponentRigidBody::default());
    let emitter = scene.create(None, None);
    let mut particles = ComponentParticleSystem::default();
    particles.emission.burst_count = 7;
    particles.emission.max_particles = 5;
    scene.add_component(emitter, particles);
    game.prepare_scene(UpdatedScene::Current);
    let ctx = egui::Context::default();
    let input = Input::from_ctx(&ctx, None, &mut game.resources.input, false);
    assert!(game.update_scene(UpdatedScene::Current, &input).is_empty());

    let drawn = RenderCounts {
        draw_calls: 9,
        ..Default::default()
    };
    let report = profile(&game, Some(drawn));
    assert_eq!(last(&report, "Objects"), Some(already_there + 5));
    assert_eq!(last(&report, "Rigid bodies"), Some(1));
    assert_eq!(last(&report, "Colliders"), Some(3));
    assert_eq!(last(&report, "Live particles"), Some(5));
    assert_eq!(last(&report, "Draw calls"), Some(9));

    // The memory is of the whole device, and grows by a texture of 16 MB.
    let context = game.registries.render_context();
    let size = egui_wgpu::wgpu::Extent3d {
        width: 2048,
        height: 2048,
        depth_or_array_layers: 1,
    };
    let _texture = context
        .device()
        .create_texture(&egui_wgpu::wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: egui_wgpu::wgpu::TextureDimension::D2,
            format: egui_wgpu::wgpu::TextureFormat::Rgba8Unorm,
            usage: egui_wgpu::wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
    let report = profile(&game, None);
    assert!(last(&report, "Texture bytes").unwrap() >= 16 * 1024 * 1024);
    assert!(last(&report, "Buffer bytes").is_some());
    assert_eq!(last(&report, "Draw calls"), None, "nothing was rendered");
}

#[test]
fn nothing_is_counted_while_the_profiler_does_not_record() {
    let _capture = profiler::tests::CAPTURE.lock();
    let assets = TestAssets::engine();
    let game = GameContext::new(assets.registries());
    record(&game, None);
    let request = profiler::request_capture();
    // Ends the frame that was not recorded, and starts one that is.
    profiler::new_frame();
    let frame = profiler::first_captured_frame();
    profiler::new_frame();
    drop(request);
    profiler::new_frame();
    let RangeReport::Ready { report, .. } = profiler::report_range(frame, 1) else {
        panic!("the frame was recorded");
    };
    assert_eq!(report.counters, []);
}
