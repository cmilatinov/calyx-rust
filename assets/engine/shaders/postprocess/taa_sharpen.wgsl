//#include "engine/shaders/common/fullscreen_pass.wgsl"

// The second TAA pass: shows the blended image, sharpened. The image itself stays as the first
// pass left it, so the sharpening never builds up from frame to frame.

// Matches `TaaUniform` in `crates/calyx_render/src/render/postprocess/taa.rs`.
struct TaaUniform {
    current_weight: f32,
    sharpness: f32,
};

@group(0) @binding(0)
var<uniform> taa: TaaUniform;

@group(0) @binding(1)
var image: texture_2d<f32>;

@fragment
fn fs_main(in: FullscreenVertexOut) -> @location(0) vec4f {
    let pixel = vec2i(in.position.xy);
    let last_pixel = vec2i(textureDimensions(image)) - 1;
    let color = textureLoad(image, pixel, 0);
    let left = textureLoad(image, max(pixel - vec2i(1, 0), vec2i(0)), 0).rgb;
    let right = textureLoad(image, min(pixel + vec2i(1, 0), last_pixel), 0).rgb;
    let above = textureLoad(image, max(pixel - vec2i(0, 1), vec2i(0)), 0).rgb;
    let below = textureLoad(image, min(pixel + vec2i(0, 1), last_pixel), 0).rgb;
    let sharpened = color.rgb + (color.rgb - (left + right + above + below) * 0.25) * taa.sharpness;
    // Within the colors around it, so an edge gets no halo.
    let lowest = min(color.rgb, min(min(left, right), min(above, below)));
    let highest = max(color.rgb, max(max(left, right), max(above, below)));
    return vec4f(clamp(sharpened, lowest, highest), color.a);
}
