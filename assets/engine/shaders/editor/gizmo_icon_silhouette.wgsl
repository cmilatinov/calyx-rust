//#include "engine/shaders/common/inputs.wgsl"
//#include "engine/shaders/common/camera.wgsl"
//#include "engine/shaders/editor/outline_targets.wgsl"

// As `engine/shaders/mesh/object_silhouette.wgsl`, for the gizmo icons.

struct VertexOut {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) silhouette: vec2f,
};

@group(1) @binding(0)
var icon_texture: texture_2d<f32>;

@group(1) @binding(1)
var icon_sampler: sampler;

@vertex
fn vs_main(vertex: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.position = camera.projection * camera.view * vec4f(vertex.position, 1.0);
    out.uv = vertex.uv0;
    out.silhouette = silhouette_of(u32(vertex.uv3.x + 0.5));
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec2f {
    // The pixels `engine/shaders/editor/gizmo_icon_object_id.wgsl` draws.
    if textureSampleLevel(icon_texture, icon_sampler, in.uv, 0.0).a <= 0.001 {
        discard;
    }
    return in.silhouette;
}
