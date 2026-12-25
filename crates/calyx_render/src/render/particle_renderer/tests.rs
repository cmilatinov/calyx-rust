use super::*;
use crate::component::{
    ComponentParticleSystem, ParticleColorOverLifetime, ParticleEmission, ParticleForces,
    ParticleSizeOverLifetime, ParticleSpawnShape, ParticleVelocity,
};
use crate::context::{GameContext, UpdatedScene};
use crate::input::Input;
use crate::math::{Color, Curve, Gradient, GradientKey, ScalarValue, Transform};
use crate::render::{Camera, ReadbackPoll, SceneRenderer, SceneRendererOptions, SceneView};
use crate::scene::Scene;
use crate::test_support::{spawn_particle_system, still_particle_burst, TestAssets};
use egui_wgpu::wgpu::TextureFormat;
use nalgebra::UnitQuaternion;
use nalgebra_glm::vec3;
use uuid::Uuid;

mod billboards;
mod preview;
mod simulated;

/// A camera at `position` looking down the negative z axis.
fn camera_at(position: Vec3) -> (Camera, Transform) {
    let camera = Camera::new(1.0, 60f32.to_radians(), 0.1, 200.0);
    let transform = Transform::from_components(
        position,
        UnitQuaternion::face_towards(&vec3(0.0, 0.0, -1.0), &vec3(0.0, 1.0, 0.0)),
        vec3(1.0, 1.0, 1.0),
    );
    (camera, transform)
}

fn renderer(context: &Registries) -> SceneRenderer {
    SceneRenderer::new(
        context,
        SceneRendererOptions {
            samples: 1,
            ..Default::default()
        },
        (32, 32),
    )
    .expect("scene renderer should load its assets")
}

/// Reads `renderer`'s scene texture back from the GPU.
fn read_scene_texture(
    renderer: &SceneRenderer,
    render_context: &RenderContext,
) -> image::RgbaImage {
    let mut readback = renderer
        .submit_scene_texture_readback()
        .expect("scene texture has a size");
    loop {
        let _ = render_context
            .device()
            .poll(egui_wgpu::wgpu::Maintain::Wait);
        match readback.try_finish(render_context) {
            ReadbackPoll::Pending => continue,
            ReadbackPoll::Ready(image) => break image,
            ReadbackPoll::Failed(error) => panic!("scene readback failed: {error}"),
        }
    }
}

#[test]
fn particle_renderer_builds_a_pipeline_per_blend_mode() {
    let assets = TestAssets::engine().copied();
    let context = assets.registries();
    let read_only_context = context;
    let renderer =
        ParticleRenderer::new(&read_only_context).expect("particle renderer should load");

    let alpha = renderer.pipeline(
        ParticleBlendMode::Alpha,
        1,
        TextureFormat::Rgba16Float,
        TextureFormat::Depth32Float,
    );
    let additive = renderer.pipeline(
        ParticleBlendMode::Additive,
        1,
        TextureFormat::Rgba16Float,
        TextureFormat::Depth32Float,
    );
    let multisampled = renderer.pipeline(
        ParticleBlendMode::Alpha,
        4,
        TextureFormat::Rgba16Float,
        TextureFormat::Depth32Float,
    );

    assert_ne!(alpha, additive);
    assert_ne!(alpha, multisampled);
    assert_eq!(
        alpha,
        renderer.pipeline(
            ParticleBlendMode::Alpha,
            1,
            TextureFormat::Rgba16Float,
            TextureFormat::Depth32Float,
        )
    );
    assert_eq!(renderer.shader.read().pipeline_count(), 3);
}

#[test]
fn particle_renderer_uses_the_reloaded_shader_pipeline() {
    let assets = TestAssets::engine().copied();
    let context = assets.registries();
    let read_only_context = context;
    let renderer =
        ParticleRenderer::new(&read_only_context).expect("particle renderer should load");
    let before = renderer.pipeline(
        ParticleBlendMode::Alpha,
        1,
        TextureFormat::Rgba16Float,
        TextureFormat::Depth32Float,
    );

    let registry = read_only_context.assets();
    let id = registry
        .asset_id("engine/shaders/particles/particles")
        .expect("particle shader should have metadata");
    let reloaded = registry
        .reload_by_id::<Shader>(id)
        .expect("particle shader should reload");
    assert_eq!(reloaded.ptr_id(), renderer.shader.ptr_id());

    let after = renderer.pipeline(
        ParticleBlendMode::Alpha,
        1,
        TextureFormat::Rgba16Float,
        TextureFormat::Depth32Float,
    );
    assert_ne!(before, after);
    assert_eq!(
        after,
        reloaded
            .read()
            .pipeline(&ParticleRenderer::pipeline_options(
                ParticleBlendMode::Alpha,
                1,
                TextureFormat::Rgba16Float,
                TextureFormat::Depth32Float,
            ))
    );
    assert_eq!(reloaded.read().pipeline_count(), 1);
}
