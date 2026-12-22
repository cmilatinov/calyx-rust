//#include "shaders/common/constants.wgsl"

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
