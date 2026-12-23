//#include "engine/shaders/common/fullscreen_pass.wgsl"

// Copies a texture with its color channels multiplied by its alpha, texel for
// texel: the premultiplied form egui blends. Bind the stored (not sRGB) view
// of the source and render into a view that is not sRGB either, so the
// channels are multiplied as stored, sRGB-encoded, the way egui premultiplies
// its own colors.

@group(0) @binding(0)
var in_texture: texture_2d<f32>;

@fragment
fn fs_main(in: FullscreenVertexOut) -> @location(0) vec4f {
    let texel = textureLoad(in_texture, vec2i(in.position.xy), 0);
    return vec4f(texel.rgb * texel.a, texel.a);
}
