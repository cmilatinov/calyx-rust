// The motion vectors behind `SceneInput::Velocity`, shared by the two passes that write them:
// `engine/shaders/postprocess/camera_motion.wgsl` and `engine/shaders/mesh/mesh_motion.wgsl`. Their
// space, sign and format are in `docs/design/rendering/gbuffer.md`.

// Matches `MotionView` in `crates/calyx_engine/src/render/motion_vectors.rs`. No matrix here holds
// a sub-pixel jitter of the projection, so a still scene never moves.
struct MotionView {
    // From this frame's clip space to the last frame's, for a point that stands still.
    previous_clip_from_clip: mat4x4f,
    clip_from_world: mat4x4f,
    previous_clip_from_world: mat4x4f,
    // The depth this frame's projection gives a point infinitely far away.
    infinite_depth: f32,
};

// The motion vector of a surface now at normalized device coordinates `ndc` that was at
// `previous_clip`: how far it moved, in UV.
fn motion_vector(ndc: vec2f, previous_clip: vec4f) -> vec2f {
    // A point behind the last camera was off the screen: a w just above zero puts it far outside
    // instead of mirroring it back in.
    let previous_ndc = previous_clip.xy / max(previous_clip.w, 1e-6);
    let motion = (ndc - previous_ndc) * vec2f(0.5, -0.5);
    // Past 1 the previous position is off the screen however far it is; the clamp keeps the
    // value inside a half float.
    return clamp(motion, vec2f(-2.0), vec2f(2.0));
}
