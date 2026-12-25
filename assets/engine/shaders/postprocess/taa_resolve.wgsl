//#include "engine/shaders/common/fullscreen_pass.wgsl"

// The first TAA pass: blends the current frame, drawn through a jittered projection, into the
// image of the frames before it. It works on display-linear color, after every other
// post-processing pass. `docs/design/post-processing/architecture.md` says why.

// Matches `TaaUniform` in `crates/calyx_render/src/render/postprocess/taa.rs`.
struct TaaUniform {
    // The current frame's share of the image; 1 without a history.
    current_weight: f32,
    sharpness: f32,
};

@group(0) @binding(0)
var<uniform> taa: TaaUniform;

@group(0) @binding(1)
var current_image: texture_2d<f32>;

// The image the last frame blended into, before sharpening.
@group(0) @binding(2)
var last_image: texture_2d<f32>;

@group(0) @binding(3)
var depth_texture: texture_depth_2d;

// How far each pixel's surface moved since the last frame, in UV.
@group(0) @binding(4)
var velocity_texture: texture_2d<f32>;

@group(0) @binding(5)
var linear_sampler: sampler;

// `last_image` at `uv` through a Catmull-Rom filter, which keeps the image sharp where a bilinear
// one would blur it a little more every frame. Five bilinear taps cover its 16 texels but for the
// corners, whose weights are tiny. In the middle of a texel it is that texel.
fn sample_last(uv: vec2f, size: vec2f) -> vec4f {
    let position = uv * size;
    let center = floor(position - 0.5) + 0.5;
    let f = position - center;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let uv0 = (center - 1.0) / size;
    let uv12 = (center + w2 / w12) / size;
    let uv3 = (center + 2.0) / size;
    var sum = textureSampleLevel(last_image, linear_sampler, uv12, 0.0) * w12.x * w12.y;
    sum += textureSampleLevel(last_image, linear_sampler, vec2f(uv12.x, uv0.y), 0.0) * w12.x * w0.y;
    sum += textureSampleLevel(last_image, linear_sampler, vec2f(uv0.x, uv12.y), 0.0) * w0.x * w12.y;
    sum += textureSampleLevel(last_image, linear_sampler, vec2f(uv3.x, uv12.y), 0.0) * w3.x * w12.y;
    sum += textureSampleLevel(last_image, linear_sampler, vec2f(uv12.x, uv3.y), 0.0) * w12.x * w3.y;
    return sum / (w12.x * w12.y + w12.x * (w0.y + w3.y) + (w0.x + w3.x) * w12.y);
}

@fragment
fn fs_main(in: FullscreenVertexOut) -> @location(0) vec4f {
    let pixel = vec2i(in.position.xy);
    let current = textureLoad(current_image, pixel, 0);
    if taa.current_weight >= 1.0 {
        return current;
    }

    // The range of color around the pixel.
    let last_pixel = vec2i(textureDimensions(current_image)) - 1;
    var lowest = current;
    var highest = current;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let neighbour = clamp(pixel + vec2i(x, y), vec2i(0), last_pixel);
            let color = textureLoad(current_image, neighbour, 0);
            lowest = min(lowest, color);
            highest = max(highest, color);
        }
    }

    // An edge moves with the surface in front, also in the pixels just outside it that show the
    // one behind or the ink line around the one in front. So a pixel takes the vector of the
    // closest pixel within two that is clearly in front of its own surface. Any other pixel keeps
    // its own: on a turning object the vector next to it is a little off in the same direction
    // every frame, and that adds up.
    //
    // 1 - depth is linear across a plane at any angle, so on the pixel's own surface a neighbour
    // and the one opposite average to the pixel.
    var nearness: array<f32, 25>;
    for (var i = 0; i < 25; i++) {
        let neighbour = clamp(pixel + vec2i(i % 5, i / 5) - 2, vec2i(0), last_pixel);
        nearness[i] = 1.0 - textureLoad(depth_texture, neighbour, 0);
    }
    var moving_pixel = pixel;
    var closest = 9;
    for (var i = 0; i < 25; i++) {
        let offset = vec2i(i % 5, i / 5) - 2;
        let distance = offset.x * offset.x + offset.y * offset.y;
        let own_surface = 2.0 * nearness[12] - nearness[24 - i];
        if nearness[i] - own_surface > nearness[12] * 0.01 && nearness[i] > nearness[12]
            && distance < closest {
            closest = distance;
            moving_pixel = clamp(pixel + offset, vec2i(0), last_pixel);
        }
    }

    let last_uv = in.uv - textureLoad(velocity_texture, moving_pixel, 0).xy;
    if any(last_uv < vec2f(0.0)) || any(last_uv > vec2f(1.0)) {
        // It was off the screen.
        return current;
    }
    // A color no neighbour has belongs to something that is no longer here.
    let last = clamp(
        sample_last(last_uv, vec2f(textureDimensions(last_image))),
        lowest,
        highest,
    );
    return mix(last, current, taa.current_weight);
}
