//#include "engine/shaders/common/probe_pictures.wgsl"

// Folds each probe's six pictures into its two tiles (`engine/shaders/common/light_probes.wgsl`).
// One dispatch folds a whole batch, a probe per workgroup in Z.
//
// A picture holds linear radiance in RGB and the distance to the surface in A, negative where the
// probe sees the back of it.

@group(0) @binding(0)
var<uniform> grid: ProbeGrid;

@group(0) @binding(1)
var<uniform> batch: ProbeBatch;

@group(0) @binding(2)
var pictures: texture_2d<f32>;

@group(0) @binding(3)
var light_tiles: texture_storage_2d<rgba16float, write>;

@group(0) @binding(4)
var distance_tiles: texture_storage_2d<rgba16float, write>;

// The probes in the order they are measured.
@group(0) @binding(5)
var<storage, read> order: array<u32>;

// Above this share of the view, a probe that sees the backs of surfaces is inside an object.
const MOST_BACKS: f32 = 0.25;

struct PicturePixel {
    direction: vec3f,
    // Relative to the other pixels.
    solid_angle: f32,
    radiance: vec3f,
    distance: f32,
};

fn picture_pixel(index: u32, row: u32) -> PicturePixel {
    let face_pixels = batch.size * batch.size;
    let face = index / face_pixels;
    let pixel = vec2u(index % batch.size, (index % face_pixels) / batch.size);
    let plane = picture_plane(pixel, batch.size);
    let ray = picture_axes(face) * vec3f(plane, 1.0);
    let inverse_length = inverseSqrt(dot(ray, ray));
    let texel = textureLoad(pictures, pixel + vec2u(face, row) * batch.size, 0);
    return PicturePixel(
        ray * inverse_length,
        inverse_length * inverse_length * inverse_length,
        texel.rgb,
        texel.a,
    );
}

fn tile_texel(probe: u32, texel: vec2u, texels: f32) -> vec2u {
    let tile = vec2u(probe % grid.columns, probe / grid.columns);
    return tile * (u32(texels) + 2u) + texel;
}

@compute @workgroup_size(8, 8, 1)
fn fold_light(@builtin(global_invocation_id) id: vec3u) {
    let normal = probe_texel_direction(id.xy, PROBE_LIGHT_TEXELS);
    var light = vec4f(0.0);
    var total = 0.0;
    for (var i = 0u; i < 6u * batch.size * batch.size; i++) {
        let pixel = picture_pixel(i, id.z);
        let weight = max(dot(normal, pixel.direction), 0.0) * pixel.solid_angle;
        light += vec4f(pixel.radiance, select(0.0, 1.0, is_sky(pixel.distance))) * weight;
        total += weight;
    }
    let texel = tile_texel(order[batch.first + id.z], id.xy, PROBE_LIGHT_TEXELS);
    textureStore(light_tiles, texel, light / total);
}

@compute @workgroup_size(16, 16, 1)
fn fold_distance(@builtin(global_invocation_id) id: vec3u) {
    let direction = probe_texel_direction(id.xy, PROBE_DISTANCE_TEXELS);
    // No point asks about surfaces further than the far corner of a cell.
    let furthest = 1.5 * length(grid.spacing);
    var moments = vec2f(0.0);
    var sky = 0.0;
    var total = 0.0;
    var backs = 0.0;
    var sphere = 0.0;
    for (var i = 0u; i < 6u * batch.size * batch.size; i++) {
        let pixel = picture_pixel(i, id.z);
        sphere += pixel.solid_angle;
        backs += select(0.0, pixel.solid_angle, pixel.distance < 0.0);
        let along = max(dot(direction, pixel.direction), 0.0);
        let weight = pow(along, 50.0) * pixel.solid_angle;
        let distance = min(abs(pixel.distance), furthest);
        moments += vec2f(distance, distance * distance) * weight;
        sky += select(0.0, weight, is_sky(pixel.distance));
        total += weight;
    }
    let open = select(0.0, 1.0, backs <= MOST_BACKS * sphere);
    let texel = tile_texel(order[batch.first + id.z], id.xy, PROBE_DISTANCE_TEXELS);
    textureStore(distance_tiles, texel, vec4f(moments / total, open, sky / total));
}
