//#include "engine/shaders/mesh/object_id_vertex.wgsl"
//#include "engine/shaders/editor/outline_targets.wgsl"

// The whole shape of the hovered and of the selected object, whatever covers it: the pass has no
// depth.

struct VertexOut {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) silhouette: vec2f,
};

@vertex
fn vs_main(vertex: VertexIn) -> VertexOut {
    let instance = mesh.instances[vertex.instance];
    var out: VertexOut;
    out.silhouette = silhouette_of(vertex_object_id(vertex, instance));
    if (all(out.silhouette == vec2f(0.0))) {
        // Outside the view, so the triangles of the other objects cover no pixel.
        out.position = vec4f(2.0, 2.0, 0.0, 1.0);
    } else {
        out.position = vertex_clip_position(vertex, instance);
    }
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec2f {
    return in.silhouette;
}
