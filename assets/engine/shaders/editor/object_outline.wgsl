//#include "engine/shaders/common/fullscreen_pass.wgsl"

struct OutlineUniform {
    target_object_id: u32,
    outline_radius: u32,
    // The channel of the target in `silhouettes`.
    silhouette_channel: u32,
    _padding: u32,
    outline_color: vec4f,
};

@group(0) @binding(0)
var object_ids: texture_2d<u32>;

@group(0) @binding(1)
var<uniform> outline: OutlineUniform;

// The whole shapes of the hovered and of the selected object, whatever covers them.
@group(0) @binding(2)
var silhouettes: texture_2d<f32>;

// The width in pixels of an outline along the edge of the view. It is wider than the others, as a
// thin line there is lost against the panel's border.
const VIEW_EDGE_WIDTH = 4;

fn load_object_id(pixel: vec2i, size: vec2i) -> u32 {
    let clamped = clamp(pixel, vec2i(0, 0), size - vec2i(1, 1));
    return textureLoad(object_ids, clamped, 0).r;
}

fn has_neighbor(pixel: vec2i, size: vec2i, target_id: u32, radius: u32) -> bool {
    if (target_id == 0u) {
        return false;
    }

    let radius_i32 = i32(radius);
    for (var y = -radius_i32; y <= radius_i32; y += 1) {
        for (var x = -radius_i32; x <= radius_i32; x += 1) {
            if (x == 0 && y == 0) {
                continue;
            }
            if (load_object_id(pixel + vec2i(x, y), size) == target_id) {
                return true;
            }
        }
    }
    return false;
}

// Whether the target's whole shape, covered or not, holds `pixel`.
fn in_silhouette(pixel: vec2i) -> bool {
    let silhouette = textureLoad(silhouettes, pixel, 0);
    return silhouette[outline.silhouette_channel] > 0.5;
}

// Whether `pixel` lies within `VIEW_EDGE_WIDTH` of `edge`, the nearest pixel of one edge of the
// view, and the target reaches that edge there.
fn along_edge(pixel: vec2i, edge: vec2i) -> bool {
    let away = abs(edge - pixel);
    return max(away.x, away.y) < VIEW_EDGE_WIDTH && in_silhouette(edge);
}

fn along_view_edge(pixel: vec2i, size: vec2i) -> bool {
    let last = size - vec2i(1, 1);
    return along_edge(pixel, vec2i(0, pixel.y))
        || along_edge(pixel, vec2i(last.x, pixel.y))
        || along_edge(pixel, vec2i(pixel.x, 0))
        || along_edge(pixel, vec2i(pixel.x, last.y));
}

@fragment
fn fs_main(in: FullscreenVertexOut) -> @location(0) vec4f {
    let size = vec2i(textureDimensions(object_ids));
    let pixel = clamp(vec2i(in.position.xy), vec2i(0, 0), size - vec2i(1, 1));
    // Where the target goes on past the view, the view's edge closes its outline.
    if (load_object_id(pixel, size) == outline.target_object_id && along_view_edge(pixel, size)) {
        return outline.outline_color;
    }

    // The target itself, or an object in front of it, whose edge is not the target's.
    if (in_silhouette(pixel)) {
        return vec4f(0.0);
    }

    if (has_neighbor(pixel, size, outline.target_object_id, outline.outline_radius)) {
        return outline.outline_color;
    }

    return vec4f(0.0);
}
