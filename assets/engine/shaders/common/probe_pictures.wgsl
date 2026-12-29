//#include "engine/shaders/common/light_probes.wgsl"

// The pictures a batch of probes takes of the scene, as `render::ProbePictures` lays them out: one
// row per probe, six square pictures wide, one for each side of a cube around it.

// The distance a pixel without a surface holds.
const PROBE_SKY_DISTANCE: f32 = 60000.0;

// Whether a pixel that holds `distance` shows the sky.
fn is_sky(distance: f32) -> bool {
    return distance >= PROBE_SKY_DISTANCE;
}

struct ProbeBatch {
    // The first probe of the batch, by its place in the order the grid is measured in. That is the
    // probe's own number unless the caller chose the probes.
    first: u32,
    // Side of a picture in pixels.
    size: u32,
    near: f32,
    far: f32,
};

// The axes of a picture in the world: rightwards, upwards and into it.
fn picture_axes(face: u32) -> mat3x3f {
    let side = select(-1.0, 1.0, face % 2u == 0u);
    var forward = vec3f(0.0);
    forward[face / 2u] = side;
    let up = select(vec3f(0.0, 1.0, 0.0), vec3f(0.0, 0.0, 1.0), face / 2u == 1u);
    return mat3x3f(cross(up, forward), up, forward);
}

// Where the pixel `pixel` of a picture is on its plane, one unit from the probe, in [-1, 1].
fn picture_plane(pixel: vec2u, size: u32) -> vec2f {
    let at = (vec2f(pixel) + 0.5) / f32(size) * 2.0 - 1.0;
    return vec2f(at.x, -at.y);
}
