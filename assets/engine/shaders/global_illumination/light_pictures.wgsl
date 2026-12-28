//#include "engine/shaders/common/fullscreen_pass.wgsl"
//#include "engine/shaders/common/camera.wgsl"
//#include "engine/shaders/common/constants.wgsl"
//#include "engine/shaders/common/lights.wgsl"
//#include "engine/shaders/common/shadows.wgsl"
//#include "engine/shaders/common/probe_pictures.wgsl"
//#include "engine/shaders/deferred/gbuffer_encoding.wgsl"

// Shades the G-buffer of a batch of probe pictures: what each surface glows with and what it
// reflects of the scene's lights, as a matte surface, since a probe has no one direction to see a
// highlight from.
//
// Group 0 is the camera the shadow maps are fitted to, which looks at the whole volume, not the
// one a picture was drawn with. Group 2 is the lights and their shadows.

@group(1) @binding(0)
var albedo_texture: texture_2d<f32>;

@group(1) @binding(1)
var normals_texture: texture_2d<f32>;

@group(1) @binding(2)
var emissive_texture: texture_2d<f32>;

@group(1) @binding(3)
var depth_texture: texture_depth_2d;

@group(1) @binding(4)
var<uniform> grid: ProbeGrid;

@group(1) @binding(5)
var<uniform> batch: ProbeBatch;

// The light of every light that reaches a surface at `position` facing `normal`.
fn light_on(position: vec3f, normal: vec3f) -> vec3f {
    let directional_end = light_storage.directional_count;
    let point_end = directional_end + light_storage.point_count;
    let spot_end = point_end + light_storage.spot_count;
    var light = vec3f(0.0);
    for (var i = 0u; i < directional_end; i++) {
        let source = light_storage.lights[i];
        let incidence = directional_radiance(source);
        if lights_surface(incidence, normal) {
            light += incidence.radiance * dot(normal, incidence.l) *
                directional_shadow(source, position, normal);
        }
    }
    for (var i = directional_end; i < point_end; i++) {
        let incidence = point_radiance(light_storage.lights[i], position);
        if lights_surface(incidence, normal) {
            light += incidence.radiance * dot(normal, incidence.l);
        }
    }
    for (var i = point_end; i < spot_end; i++) {
        let source = light_storage.lights[i];
        let incidence = spot_radiance(source, position);
        if lights_surface(incidence, normal) {
            light += incidence.radiance * dot(normal, incidence.l) *
                spot_shadow(source, position, normal);
        }
    }
    return light;
}

@fragment
fn fs_main(in: FullscreenVertexOut) -> @location(0) vec4f {
    let texel = vec2u(in.position.xy);
    let albedo = textureLoad(albedo_texture, texel, 0);
    if albedo.a == 0.0 {
        return vec4f(0.0, 0.0, 0.0, PROBE_SKY_DISTANCE);
    }
    let picture = texel / batch.size;
    let axes = picture_axes(picture.x);
    let ray = axes * vec3f(picture_plane(texel % batch.size, batch.size), 1.0);
    let depth = textureLoad(depth_texture, texel, 0);
    let forward = batch.near * batch.far / (batch.far - depth * (batch.far - batch.near));
    let position = probe_position(grid, batch.first + picture.y) + ray * forward;
    let distance = length(ray) * forward;
    let normal = axes * gbuffer_decode_normal(textureLoad(normals_texture, texel, 0).ba);
    if dot(normal, ray) > 0.0 {
        // The back of a surface: the probe may be inside it.
        return vec4f(0.0, 0.0, 0.0, -distance);
    }
    let emission = textureLoad(emissive_texture, texel, 0).rgb;
    let radiance = emission + albedo.rgb / PI * light_on(position, normal);
    return vec4f(radiance, distance);
}
