//#include "shaders/common/cubemap_face.wgsl"
//#include "shaders/common/equirectangular.wgsl"

@group(0) @binding(0)
var src: texture_2d<f32>;

@group(0) @binding(1)
var src_sampler: sampler;

@group(0) @binding(2)
var dst: texture_storage_2d_array<rgba16float, write>;

@compute
@workgroup_size(8, 8, 1)
fn compute_main(@builtin(global_invocation_id) gid: vec3u) {
    let dst_dimensions = textureDimensions(dst);
    if (gid.x >= dst_dimensions.x || gid.y >= dst_dimensions.y) {
        return;
    }

    let direction = cubemap_texel_direction(gid.xy, gid.z, dst_dimensions);
    let src_dimensions = textureDimensions(src);
    // The seam's far edge is exactly 1, one texel past the last column.
    let src_texel = min(
        vec2u(equirectangular_uv(direction) * vec2f(src_dimensions)),
        src_dimensions - 1u,
    );
    textureStore(dst, gid.xy, gid.z, textureLoad(src, src_texel, 0));
}
