//#include "engine/shaders/common/camera.wgsl"
//#include "engine/shaders/common/equirectangular.wgsl"

struct VertexIn {
    @location(0) position: vec3f,
};

struct VertexOut {
    @builtin(position) position: vec4f,
    @location(0) uvw: vec3f,
};

struct FragmentOut {
    @builtin(frag_depth) depth: f32,
    @location(0) color: vec4f,
};

@group(1) @binding(0)
var panorama: texture_2d<f32>;

@group(1) @binding(1)
var panorama_sampler: sampler;

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    let transform = mat4x4f(
        vec4f(1.0, 0.0, 0.0, 0.0),
        vec4f(0.0, 1.0, 0.0, 0.0),
        vec4f(0.0, 0.0, 1.0, 0.0),
        vec4f(camera.inverse_view[3].xyz, 1.0),
    );
    var out: VertexOut;
    out.position = camera.projection * camera.view * transform * vec4f(in.position, 1.0);
    out.uvw = in.position;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> FragmentOut {
    var out: FragmentOut;
    let direction = normalize(in.uvw);
    let pixel_angle = max(length(dpdx(direction)), length(dpdy(direction)));
    let color = sample_equirectangular(panorama, panorama_sampler, direction, pixel_angle).rgb;
    // Linear HDR radiance: the post-processing chain tone maps it.
    out.color = vec4f(color, 1.0);
    out.depth = 0.9999999;
    return out;
}