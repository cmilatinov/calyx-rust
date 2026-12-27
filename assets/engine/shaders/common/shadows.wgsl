//#include "engine/shaders/common/camera.wgsl"
//#include "engine/shaders/common/lights.wgsl"

// Shadow lookups for the lights in `light_storage`, as `ShadowRenderer` renders and uploads
// them. A lookup needs only the world position and normal of the shaded point, and reads the
// view depth that picks a cascade from `camera` of `engine/shaders/common/camera.wgsl`, the camera
// the cascades were fitted to. So any lighting pass that binds that camera in group 0, the
// forward PBR pass or a deferred one, includes this file unchanged.
//
// - The first shadowed directional light has `shadow_index` 0 and reads `SHADOW_CASCADE_COUNT`
//   cascades, one layer each of `shadow_cascades`, chosen by view depth.
// - A shadowed spot light has `shadow_index` 0 to `SHADOW_MAX_SPOTS - 1`, its tile of
//   `shadow_atlas`.
// - Every other light has `shadow_index` -1 and is never occluded.

const SHADOW_CASCADE_COUNT = 4u;
const SHADOW_MAX_SPOTS = 8u;

// Soft shadows (`soft_shadow`): the taps that look for casters, and those that filter.
const SOFT_BLOCKER_TAPS = 16u;
const SOFT_FILTER_TAPS = 32u;
// The widest a soft kernel gets, as a fraction of a cascade's or tile's width, and the
// narrowest, in texels, about the reach of the hard filter.
const SOFT_MAX_RADIUS = 0.1;
const SOFT_MIN_TEXELS = 1.5;
// How far apart, in texels, the points a receiver's plane is measured from lie.
const SOFT_PLANE_TEXELS = 16.0;

// One cascade of the directional light.
struct ShadowCascade {
    // World to the cascade's clip space; depth runs 0 at the light to 1 away from it.
    view_projection: mat4x4f,
    // View depth from the camera at which the cascade ends.
    split_far: f32,
    // World size of one shadow texel, which scales the normal offset.
    texel_size: f32,
    // The penumbra's radius, in the cascade's UV, per unit of depth between the caster and the
    // surface; 0 for hard shadows.
    penumbra_scale: f32,
    _pad: f32,
};

// The shadow of one spot light, in its atlas tile.
struct SpotShadow {
    // World to the light's clip space; depth runs 0 at the near plane to 1 at its range.
    view_projection: mat4x4f,
    // Atlas UV of the tile's top left corner.
    tile_offset: vec2f,
    // World size of one shadow texel per unit of distance from the light.
    texel_scale: f32,
    // The light's normal offset, in shadow texels.
    normal_bias: f32,
    // The penumbra's radius, in atlas UV, per unit of depth between the caster and the
    // surface; 0 for hard shadows.
    penumbra_scale: f32,
    // The light's radius in atlas UV, seen from one unit of distance.
    source_radius: f32,
    _pad: vec2f,
};

struct ShadowData {
    cascades: array<ShadowCascade, SHADOW_CASCADE_COUNT>,
    spots: array<SpotShadow, SHADOW_MAX_SPOTS>,
    // The fraction of each cascade's depth range, at its far end, over which it blends into the
    // next one.
    cascade_blend: f32,
    // The directional light's normal offset, in shadow texels.
    directional_normal_bias: f32,
    // The atlas UV size of one tile, and of one atlas texel.
    atlas_tile_size: f32,
    atlas_texel: f32,
    // The UV size of one cascade texel. The struct rounds up to 1120 bytes, its 16-byte alignment.
    cascade_texel: f32,
};

@group(2) @binding(1)
var<uniform> shadow_data: ShadowData;

@group(2) @binding(2)
var shadow_cascades: texture_depth_2d_array;

@group(2) @binding(3)
var shadow_atlas: texture_depth_2d;

// A `LessEqual` comparison sampler with linear filtering, so each tap is a hardware 2x2 PCF.
@group(2) @binding(4)
var shadow_sampler: sampler_comparison;

// Where `world_position` lands in the clip space of `view_projection`: XY as texture UV, Z as
// depth.
fn shadow_coords(view_projection: mat4x4f, world_position: vec3f) -> vec3f {
    let clip = view_projection * vec4f(world_position, 1.0);
    let ndc = clip.xyz / clip.w;
    return vec3f(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5, ndc.z);
}

// The fraction of the 3x3 grid of 2x2 comparison taps around `uv` that sees past `depth`, one
// texel of `texel` UV apart: a 4x4 texel tent filter.
fn shadow_pcf_cascade(layer: u32, uv: vec2f, depth: f32, texel: f32) -> f32 {
    var lit = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let offset = vec2f(f32(x), f32(y)) * texel;
            lit += textureSampleCompareLevel(
                shadow_cascades, shadow_sampler, uv + offset, layer, depth
            );
        }
    }
    return lit / 9.0;
}

// As `shadow_pcf_cascade`, in the atlas, with every tap kept inside the tile whose UV bounds
// are `tile_min` to `tile_max`, so a lookup never reads a neighbouring light's tile.
fn shadow_pcf_atlas(uv: vec2f, depth: f32, tile_min: vec2f, tile_max: vec2f) -> f32 {
    let texel = shadow_data.atlas_texel;
    var lit = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let tap = clamp(uv + vec2f(f32(x), f32(y)) * texel, tile_min, tile_max);
            lit += textureSampleCompareLevel(shadow_atlas, shadow_sampler, tap, depth);
        }
    }
    return lit / 9.0;
}

// The part of a shadow map one light's lookups read: a cascade, or a tile of the atlas.
struct ShadowMap {
    // The cascade, or -1 for the atlas.
    layer: i32,
    // The UV bounds every tap is kept inside.
    uv_min: vec2f,
    uv_max: vec2f,
    // The UV size of one texel.
    texel: f32,
};

// The surface a soft lookup shades, in its shadow map: where it lies, and the plane through it.
struct ShadowReceiver {
    uv: vec2f,
    depth: f32,
    // The change in the plane's depth per unit of UV.
    slope: vec2f,
};

// The depth of `receiver`'s plane at `uv`, at most `rise` nearer to the light than the receiver. A
// wide kernel compares against it, so a surface tilted towards the light does not shadow itself.
// The plane of a surface nearly edge on to the light rises past every caster within a texel, but
// the light behind that part of the plane is below the surface's horizon, so `rise` leaves it out.
fn receiver_depth(receiver: ShadowReceiver, uv: vec2f, rise: f32) -> f32 {
    let plane = receiver.depth + dot(receiver.slope, uv - receiver.uv);
    return clamp(plane, receiver.depth - rise, 1.0);
}

// The depth slope, per unit of UV, of the plane through the points `coords`, `x` and `y`, each
// UV and depth. A plane seen edge on has no slope to speak of and gets 0.
fn plane_slope(coords: vec3f, x: vec3f, y: vec3f) -> vec2f {
    let a = x - coords;
    let b = y - coords;
    let area = a.x * b.y - a.y * b.x;
    if abs(area) < 1e-12 {
        return vec2f(0.0);
    }
    return vec2f(a.z * b.y - b.z * a.y, b.z * a.x - a.z * b.x) / area;
}

// Two unit vectors that span the plane `normal` faces out of.
fn plane_axes(normal: vec3f) -> mat2x3f {
    let up = select(vec3f(0.0, 1.0, 0.0), vec3f(1.0, 0.0, 0.0), abs(normal.y) > 0.9);
    let x = normalize(cross(up, normal));
    return mat2x3f(x, cross(normal, x));
}

// The depth `map` holds in the texel `uv` falls in.
fn shadow_map_depth(map: ShadowMap, uv: vec2f) -> f32 {
    let texel = vec2i(uv / map.texel);
    if map.layer < 0 {
        return textureLoad(shadow_atlas, texel, 0);
    }
    return textureLoad(shadow_cascades, texel, map.layer, 0);
}

// The fraction of the 2x2 texels around `uv` that see past `depth`.
fn shadow_map_lit(map: ShadowMap, uv: vec2f, depth: f32) -> f32 {
    if map.layer < 0 {
        return textureSampleCompareLevel(shadow_atlas, shadow_sampler, uv, depth);
    }
    return textureSampleCompareLevel(shadow_cascades, shadow_sampler, uv, map.layer, depth);
}

// A turn, in radians, that differs between neighbouring pixels (interleaved gradient noise), so
// the taps of a soft kernel dither instead of banding.
fn pixel_turn(world_position: vec3f) -> f32 {
    let clip = camera.projection * camera.view * vec4f(world_position, 1.0);
    let pixel = floor((clip.xy / clip.w * vec2f(0.5, -0.5) + 0.5) * camera.viewport_size);
    return 6.2831853 * fract(52.9829189 * fract(dot(pixel, vec2f(0.06711056, 0.00583715))));
}

// The direction of tap `index` of a spiral that starts at `turn`: the golden angle apart.
fn spiral_direction(index: u32, turn: f32) -> vec2f {
    let angle = f32(index) * 2.3999632 + turn;
    return vec2f(cos(angle), sin(angle));
}

// The mean depth between `receiver` and the casters within `search_radius`, and the depth to the
// nearest of them. Both are 0 with no caster found. A caster counts when the cone from
// the receiver to the light, `penumbra_scale` wide per unit of depth, holds it, so a tall
// caster's top does not soften the shadow at its foot.
fn caster_gaps(
    map: ShadowMap, receiver: ShadowReceiver, penumbra_scale: f32, search_radius: f32, turn: f32
) -> vec2f {
    var casters = 0.0;
    var gap_sum = 0.0;
    var nearest = 1.0;
    for (var i = 0u; i < SOFT_BLOCKER_TAPS; i++) {
        // The radius grows with the square, so the taps crowd towards the center: the first lands
        // on the receiver's own texel, and a point the hard filter darkens finds its caster.
        let fraction = (f32(i) + 0.5) / f32(SOFT_BLOCKER_TAPS);
        let radius = search_radius * fraction * fraction;
        let tap = clamp(receiver.uv + spiral_direction(i, turn) * radius, map.uv_min, map.uv_max);
        let texel_center = (floor(tap / map.texel) + 0.5) * map.texel;
        let caster = shadow_map_depth(map, tap);
        let gap = receiver.depth - caster;
        // The light's cone is `radius` wide this far above the receiver.
        let rise = radius / penumbra_scale;
        if gap > 0.0
            && caster < receiver_depth(receiver, texel_center, rise)
            && radius <= gap * penumbra_scale + SOFT_MIN_TEXELS * map.texel
        {
            casters += 1.0;
            gap_sum += gap;
            nearest = min(nearest, gap);
        }
    }
    if casters == 0.0 {
        return vec2f(0.0);
    }
    return vec2f(gap_sum / casters, nearest);
}

// How lit `receiver` is by a light with a size: 1 fully lit, 0 fully in shadow. This is PCSS:
// find the casters, then filter over the penumbra they cast. With no caster found the hard
// kernel decides, so a contact the search missed keeps its shadow.
fn soft_shadow(
    map: ShadowMap, receiver: ShadowReceiver, penumbra_scale: f32, search_radius: f32, turn: f32
) -> f32 {
    let min_radius = SOFT_MIN_TEXELS * map.texel;
    let max_radius = SOFT_MAX_RADIUS * (map.uv_max.x - map.uv_min.x);
    let gaps = caster_gaps(
        map, receiver, penumbra_scale, clamp(search_radius, min_radius, max_radius), turn
    );
    let radius = clamp(gaps.x * penumbra_scale, min_radius, max_radius);
    let taps = select(SOFT_FILTER_TAPS, SOFT_FILTER_TAPS / 4u, gaps.x == 0.0);
    // Halfway to the nearest caster, which tells it apart from the surface.
    let rise = 0.5 * gaps.y;
    var lit = 0.0;
    for (var i = 0u; i < taps; i++) {
        let offset = spiral_direction(i, turn) * radius * sqrt((f32(i) + 0.5) / f32(taps));
        let tap = clamp(receiver.uv + offset, map.uv_min, map.uv_max);
        lit += shadow_map_lit(map, tap, receiver_depth(receiver, tap, rise));
    }
    return lit / f32(taps);
}

// The plane through `position` facing `normal`, as the shadow map of `view_projection` sees it.
// `reach` is a small world distance along the plane, a few texels.
fn shadow_receiver(
    view_projection: mat4x4f, position: vec3f, normal: vec3f, reach: f32
) -> ShadowReceiver {
    let axes = plane_axes(normal) * reach;
    let coords = shadow_coords(view_projection, position);
    let x = shadow_coords(view_projection, position + axes[0]);
    let y = shadow_coords(view_projection, position + axes[1]);
    return ShadowReceiver(coords.xy, coords.z, plane_slope(coords, x, y));
}

// How lit `world_position` is in cascade `layer`, after moving it `normal_bias` of the
// cascade's texels along `normal`. A point outside the cascade is lit.
fn cascade_lit(layer: u32, world_position: vec3f, normal: vec3f) -> f32 {
    let cascade = shadow_data.cascades[layer];
    let offset_position =
        world_position + normal * shadow_data.directional_normal_bias * cascade.texel_size;
    let coords = shadow_coords(cascade.view_projection, offset_position);
    if any(coords.xy < vec2f(0.0)) || any(coords.xy > vec2f(1.0)) || coords.z > 1.0 {
        return 1.0;
    }
    let texel = shadow_data.cascade_texel;
    if cascade.penumbra_scale > 0.0 {
        let map = ShadowMap(i32(layer), vec2f(0.5 * texel), vec2f(1.0 - 0.5 * texel), texel);
        let receiver = shadow_receiver(
            cascade.view_projection, offset_position, normal, SOFT_PLANE_TEXELS * cascade.texel_size
        );
        // The widest penumbra a caster can cast here: one at the map's near plane.
        let search_radius = cascade.penumbra_scale * coords.z;
        return soft_shadow(
            map, receiver, cascade.penumbra_scale, search_radius, pixel_turn(world_position)
        );
    }
    return shadow_pcf_cascade(layer, coords.xy, coords.z, texel);
}

// How lit `world_position` is by the shadowed directional light: 1 fully lit, 0 fully in
// shadow. The cascade is the first whose far split is past the point's view depth; over the
// last `cascade_blend` of its range the result blends into the next cascade, and the last
// cascade fades out to lit so the shadow ends without a seam.
fn directional_shadow(light: Light, world_position: vec3f, normal: vec3f) -> f32 {
    if light.shadow_index < 0 {
        return 1.0;
    }
    // The camera looks down +Z of its view space, so view depth is the view-space Z.
    let depth = (camera.view * vec4f(world_position, 1.0)).z;
    var near = 0.0;
    for (var i = 0u; i < SHADOW_CASCADE_COUNT; i++) {
        let far = shadow_data.cascades[i].split_far;
        if depth <= far {
            let lit = cascade_lit(i, world_position, normal);
            let blend_start = far - (far - near) * shadow_data.cascade_blend;
            if depth <= blend_start {
                return lit;
            }
            var next = 1.0;
            if i + 1u < SHADOW_CASCADE_COUNT {
                next = cascade_lit(i + 1u, world_position, normal);
            }
            return mix(lit, next, smoothstep(blend_start, far, depth));
        }
        near = far;
    }
    return 1.0;
}

// How lit `world_position` is by spot light `light`: 1 fully lit, 0 fully in shadow. The
// normal offset grows with distance from the light, as its texels do.
fn spot_shadow(light: Light, world_position: vec3f, normal: vec3f) -> f32 {
    if light.shadow_index < 0 {
        return 1.0;
    }
    let shadow = shadow_data.spots[u32(light.shadow_index)];
    let distance = max(dot(world_position - light.position, light.direction), 0.0);
    let offset_position =
        world_position + normal * shadow.normal_bias * shadow.texel_scale * distance;
    let coords = shadow_coords(shadow.view_projection, offset_position);
    if any(coords.xy < vec2f(0.0)) || any(coords.xy > vec2f(1.0)) || coords.z > 1.0 {
        return 1.0;
    }
    let tile_size = shadow_data.atlas_tile_size;
    let half_texel = vec2f(0.5 * shadow_data.atlas_texel);
    let tile_min = shadow.tile_offset + half_texel;
    let tile_max = shadow.tile_offset + vec2f(tile_size) - half_texel;
    let uv = shadow.tile_offset + coords.xy * tile_size;
    if shadow.penumbra_scale > 0.0 {
        let map = ShadowMap(-1, tile_min, tile_max, shadow_data.atlas_texel);
        var receiver = shadow_receiver(
            shadow.view_projection,
            offset_position,
            normal,
            SOFT_PLANE_TEXELS * shadow.texel_scale * distance
        );
        receiver.uv = uv;
        receiver.slope /= tile_size;
        // The penumbra of a caster halfway to the light.
        let search_radius = shadow.source_radius / max(distance, 1e-3);
        return soft_shadow(
            map, receiver, shadow.penumbra_scale, search_radius, pixel_turn(world_position)
        );
    }
    return shadow_pcf_atlas(uv, coords.z, tile_min, tile_max);
}
