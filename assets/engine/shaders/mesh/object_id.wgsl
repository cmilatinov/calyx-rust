//#include "engine/shaders/mesh/object_id_vertex.wgsl"

struct VertexOut {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) object_id: u32,
};

@vertex
fn vs_main(vertex: VertexIn) -> VertexOut {
    let instance = mesh.instances[vertex.instance];
    var out: VertexOut;
    out.position = vertex_clip_position(vertex, instance);
    out.object_id = vertex_object_id(vertex, instance);
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) u32 {
    return in.object_id;
}
