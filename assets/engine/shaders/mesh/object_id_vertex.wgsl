//#include "engine/shaders/common/inputs.wgsl"
//#include "engine/shaders/common/camera.wgsl"
//#include "engine/shaders/mesh/mesh.wgsl"

// The vertex work of the passes that tell objects apart by their object id.

// The object id of a static batch's one instance: its vertices carry each
// merged object's own id in their fourth UV channel instead.
const BATCHED_OBJECT_ID = 0xffffffffu;

fn vertex_object_id(vertex: VertexIn, instance: Instance) -> u32 {
    return select(
        instance.object_id,
        u32(vertex.uv3.x + 0.5),
        instance.object_id == BATCHED_OBJECT_ID,
    );
}

fn vertex_clip_position(vertex: VertexIn, instance: Instance) -> vec4f {
    let local_position = skinned_local(vertex, instance, vec4f(vertex.position, 1.0));
    return camera.projection * camera.view * (instance.transform * local_position);
}
