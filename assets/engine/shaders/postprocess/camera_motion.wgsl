//#include "engine/shaders/common/fullscreen_pass.wgsl"
//#include "engine/shaders/common/motion_vectors.wgsl"
//#include "engine/shaders/postprocess/camera_planes.wgsl"

// The motion the camera's own movement gives every pixel, taken from the scene depth as if the
// scene stood still. `engine/shaders/mesh/mesh_motion.wgsl` then draws the meshes that moved over it.

@group(0) @binding(0)
var<uniform> motion: MotionView;

@group(0) @binding(1)
var depth_texture: texture_depth_2d;

// The depth `engine/shaders/environment/skybox.wgsl` writes. From there on a pixel shows the sky.
const SKY_DEPTH = 0.9999999;

@fragment
fn fs_main(in: FullscreenVertexOut) -> @location(0) vec2f {
    var depth = textureLoad(depth_texture, vec2i(in.position.xy), 0);
    if depth >= SKY_DEPTH {
        // The sky turns with the camera but is too far away to shift as it moves.
        depth = motion.infinite_depth;
    }
    let ndc = camera_ndc(in.uv);
    return motion_vector(ndc, motion.previous_clip_from_clip * vec4f(ndc, depth, 1.0));
}
