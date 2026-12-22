// The faces of a cube map in the layer order and orientation WebGPU samples them with, for
// passes that write one. A texel written for the direction `cubemap_texel_direction` gives is
// the texel `textureSample` reads back along that direction.

struct CubemapFace {
    // The axis through the face's centre.
    forward: vec3f,
    // The direction towards the face's first row.
    up: vec3f,
    // The direction towards the face's last column.
    right: vec3f,
}

const CUBEMAP_FACES: array<CubemapFace, 6> = array(
    CubemapFace(
        vec3(1.0, 0.0, 0.0),
        vec3(0.0, 1.0, 0.0),
        vec3(0.0, 0.0, -1.0),
    ),
    CubemapFace(
        vec3(-1.0, 0.0, 0.0),
        vec3(0.0, 1.0, 0.0),
        vec3(0.0, 0.0, 1.0),
    ),
    CubemapFace(
        vec3(0.0, 1.0, 0.0),
        vec3(0.0, 0.0, -1.0),
        vec3(1.0, 0.0, 0.0),
    ),
    CubemapFace(
        vec3(0.0, -1.0, 0.0),
        vec3(0.0, 0.0, 1.0),
        vec3(1.0, 0.0, 0.0),
    ),
    CubemapFace(
        vec3(0.0, 0.0, 1.0),
        vec3(0.0, 1.0, 0.0),
        vec3(1.0, 0.0, 0.0),
    ),
    CubemapFace(
        vec3(0.0, 0.0, -1.0),
        vec3(0.0, 1.0, 0.0),
        vec3(-1.0, 0.0, 0.0),
    ),
);

// The world direction through the centre of `texel` on layer `layer` of a cube map with faces
// of `size` texels.
fn cubemap_texel_direction(texel: vec2u, layer: u32, size: vec2u) -> vec3f {
    let face = CUBEMAP_FACES[layer];
    let offset = (vec2f(texel) + 0.5) / vec2f(size) * 2.0 - 1.0;
    // Rows count down from the top of the face.
    return normalize(face.forward + face.right * offset.x - face.up * offset.y);
}
