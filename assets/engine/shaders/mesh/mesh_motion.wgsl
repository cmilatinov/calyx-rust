//#include "engine/shaders/common/inputs.wgsl"
//#include "engine/shaders/common/camera.wgsl"
//#include "engine/shaders/common/motion_vectors.wgsl"
//#include "engine/shaders/mesh/mesh.wgsl"

// The motion vectors of the meshes that moved since the last frame, by their transform or their
// bones, drawn over the camera's motion (`engine/shaders/postprocess/camera_motion.wgsl`).
//
// It draws against the finished scene depth with an `Equal` test, so it writes only the pixels
// where the mesh is what the scene shows: not where something covers it or a cutout discarded it.
// That needs the very depth the scene pass wrote, so the position is `@invariant` and computed as
// `engine/shaders/mesh/pbr_vertex.wgsl` computes it.

@group(0) @binding(1)
var<uniform> motion: MotionView;

// Matches `MovedInstance` in `crates/calyx_render/src/render/motion_vectors.rs`.
struct MovedInstance {
    // The instance in `mesh.instances`.
    instance: u32,
    // Where the instance's last bone palette starts in `previous_bones`; negative without bones.
    previous_palette: i32,
    padding: vec2u,
    previous_transform: mat4x4f,
};

@group(2) @binding(0)
var<storage, read> moved_instances: array<MovedInstance>;

@group(2) @binding(1)
var<storage, read> previous_bones: array<BoneTransform>;

struct MotionVertexOut {
    @builtin(position) @invariant position: vec4f,
    // The clip positions now and in the last frame, both without jitter.
    @location(0) clip: vec4f,
    @location(1) previous_clip: vec4f,
};

// `vertex` posed by the last frame's bones, as `skinned_local` poses it by this frame's.
fn previous_local(vertex: VertexIn, moved: MovedInstance) -> vec4f {
    let local = vec4f(vertex.position, 1.0);
    if moved.previous_palette < 0 {
        return local;
    }
    var skinned: vec4f;
    for (var i = 0u; i < MAX_BONE_INFLUENCE; i++) {
        let bone_index = vertex.bone_indices[i];
        if bone_index < 0 {
            continue;
        }
        let bone = u32(moved.previous_palette) + u32(bone_index);
        if bone >= arrayLength(&previous_bones) {
            continue;
        }
        skinned += (previous_bones[bone].transform * local) * vertex.bone_weights[i];
    }
    return skinned;
}

@vertex
fn vs_main(vertex: VertexIn) -> MotionVertexOut {
    let moved = moved_instances[vertex.instance];
    let instance = mesh.instances[moved.instance];
    let local_position = skinned_local(vertex, instance, vec4f(vertex.position, 1.0));
    let world_position = (instance.transform * local_position).xyz;
    let previous_position = (moved.previous_transform * previous_local(vertex, moved)).xyz;
    var out: MotionVertexOut;
    out.position =
        camera.projection *
        camera.view *
        vec4f(world_position, 1.0);
    out.clip = motion.clip_from_world * vec4f(world_position, 1.0);
    out.previous_clip = motion.previous_clip_from_world * vec4f(previous_position, 1.0);
    return out;
}

@fragment
fn fs_main(in: MotionVertexOut) -> @location(0) vec2f {
    return motion_vector(in.clip.xy / in.clip.w, in.previous_clip);
}
