//#include "engine/shaders/common/cubemap_face.wgsl"
//#include "engine/shaders/common/equirectangular.wgsl"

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
    // The angle a texel covers at the centre of a face, where a texel covers the most.
    let texel_angle = 2.0 / f32(dst_dimensions.x);
    let color = sample_equirectangular(src, src_sampler, direction, texel_angle);
    textureStore(dst, gid.xy, gid.z, color);
}
