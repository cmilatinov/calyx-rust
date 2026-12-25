use super::*;
use crate::assets::Asset;
use crate::test_support::TestAssets;

#[test]
fn object_id_shader_builds_pipeline_with_skinning_path() {
    let assets = TestAssets::engine().copied();
    let context = assets.registries();
    let read_only_context = context;
    let shader = Shader::from_file(
        &read_only_context,
        &assets
            .engine_root()
            .join("engine/shaders/mesh/object_id.wgsl"),
    )
    .expect("object id shader should load")
    .asset;
    let options = PipelineOptions::builder()
        .samples(1)
        .fragment_targets(vec![Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::R32Uint,
            blend: None,
            write_mask: wgpu::ColorWrites::RED,
        })])
        .build();

    let pipeline = shader.pipeline(&options);

    assert_eq!(shader.pipeline(&options), pipeline);
    assert_eq!(shader.pipeline_count(), 1);
}
