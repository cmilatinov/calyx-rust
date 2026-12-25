//! Reflection runs on a parsed module alone, so these tests need no device.

use super::*;

fn parse(source: &str) -> naga::Module {
    naga::front::wgsl::parse_str(source).expect("the test shader parses")
}

const DRAW: &str = r#"
@group(0) @binding(0) var<uniform> tint: vec4f;
@group(1) @binding(0) var color: texture_2d<f32>;
@group(1) @binding(1) var color_sampler: sampler;
@group(1) @binding(2) var depth: texture_depth_2d;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(f32(index), 0.0, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4f {
    return tint * textureSample(color, color_sampler, vec2f(0.5));
}
"#;

const KERNELS: &str = r#"
@group(0) @binding(0) var<storage, read_write> output: array<f32>;
@group(0) @binding(1) var<storage, read> first_input: array<f32>;
@group(0) @binding(2) var<storage, read> second_input: array<f32>;
@group(1) @binding(0) var<uniform> scale: f32;

@compute @workgroup_size(1)
fn first(@builtin(global_invocation_id) gid: vec3u) {
    output[gid.x] = first_input[gid.x];
}

@compute @workgroup_size(1)
fn second(@builtin(global_invocation_id) gid: vec3u) {
    output[gid.x] = second_input[gid.x] * scale;
}
"#;

fn bindings(entries: &BindGroupEntries) -> Vec<(u32, u32)> {
    entries
        .iter()
        .flat_map(|(group, entries)| entries.iter().map(|entry| (*group, entry.binding)))
        .collect()
}

#[test]
fn a_draw_shader_reflects_each_binding_for_the_vertex_and_fragment_stages() {
    let module = parse(DRAW);
    assert!(shader_type(&module) == ShaderType::VertexFragment);

    let entries = bind_group_entries(&module);
    assert_eq!(bindings(&entries), [(0, 0), (1, 0), (1, 1), (1, 2)]);
    for entry in entries.values().flatten() {
        assert_eq!(entry.visibility, wgpu::ShaderStages::VERTEX_FRAGMENT);
        assert_eq!(entry.count, None);
    }
    let kinds: Vec<_> = entries.values().flatten().map(|entry| entry.ty).collect();
    assert_eq!(
        kinds,
        [
            wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Depth,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
        ]
    );
}

#[test]
fn each_of_several_kernels_binds_only_what_it_uses() {
    let module = parse(KERNELS);
    assert!(shader_type(&module) == ShaderType::Compute);

    let entries = bind_group_entries(&module);
    for entry in entries.values().flatten() {
        assert_eq!(entry.visibility, wgpu::ShaderStages::COMPUTE);
    }
    let kernels = compute_entry_points(&module, &entries);
    assert_eq!(kernels.len(), 2);
    assert_eq!(bindings(&kernels["first"]), [(0, 0), (0, 1)]);
    assert_eq!(bindings(&kernels["second"]), [(0, 0), (0, 2), (1, 0)]);
}

#[test]
fn a_single_kernel_binds_every_resource_the_shader_declares() {
    let module = parse(
        r#"
@group(0) @binding(0) var<storage, read_write> output: array<f32>;
@group(0) @binding(1) var<storage, read> unused: array<f32>;

@compute @workgroup_size(1)
fn main(@builtin(global_invocation_id) gid: vec3u) {
    output[gid.x] = 1.0;
}
"#,
    );
    let entries = bind_group_entries(&module);
    let kernels = compute_entry_points(&module, &entries);
    assert_eq!(bindings(&kernels["main"]), [(0, 0), (0, 1)]);
}

#[test]
fn a_uniform_buffer_that_holds_an_array_is_one_binding() {
    let module = parse(
        r#"
@group(0) @binding(0) var<uniform> instances: array<vec4f, 30>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return instances[index];
}
"#,
    );
    let entries = bind_group_entries(&module);
    assert_eq!(entries[&0][0].count, None);
}
