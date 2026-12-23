//#include "engine/shaders/common/constants.wgsl"

// Where an equirectangular panorama shows the unit `direction`, as a texture coordinate. The
// centre column faces +X and longitude grows to the right, towards -Z, so the panorama reads the
// same way round from inside the sphere as in its file: the engine's axes are left-handed, with
// -Z to the right of a viewer facing +X. See docs/design/rendering/skies.md.
fn equirectangular_uv(direction: vec3f) -> vec2f {
    let longitude = atan2(-direction.z, direction.x);
    // asin(direction.y) would lose its precision near the poles.
    let latitude = atan2(direction.y, length(direction.xz));
    return vec2f(0.5 + longitude / (2.0 * PI), 0.5 - latitude / PI);
}

// The panorama's colour in the unit `direction`, averaged over about `angle` radians: a pixel's
// or a cube map texel's share of the view. `panorama_sampler` repeats horizontally.
//
// The mip level follows from the angle, not from the texture coordinate's derivatives, which
// jump at the seam and blow up at the poles. Every row covers the same angle, and the texels
// that crowd along a row near a pole show nearly the same direction, so the row spacing sets
// the level.
fn sample_equirectangular(
    panorama: texture_2d<f32>,
    panorama_sampler: sampler,
    direction: vec3f,
    angle: f32,
) -> vec4f {
    let row_angle = PI / f32(textureDimensions(panorama).y);
    let level = max(log2(angle / row_angle), 0.0);
    return textureSampleLevel(panorama, panorama_sampler, equirectangular_uv(direction), level);
}
