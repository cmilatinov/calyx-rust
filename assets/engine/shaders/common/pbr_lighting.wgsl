//#include "engine/shaders/common/constants.wgsl"
//#include "engine/shaders/common/camera.wgsl"
//#include "engine/shaders/common/lights.wgsl"
//#include "engine/shaders/common/shadows.wgsl"
//#include "engine/shaders/common/pbr_utils.wgsl"
//#include "engine/shaders/common/light_probes.wgsl"

// The PBR lighting of one shaded point, shared by the forward PBR pass,
// `engine/shaders/mesh/pbr.wgsl`, and the deferred lighting pass,
// `engine/shaders/deferred/lighting_common.wgsl`, so both shade a surface with the same direct,
// shadow, sky and ambient terms over the same bindings:
// - group 0: the scene camera (binding 0, `engine/shaders/common/camera.wgsl`), then the sky
//   light's irradiance, prefiltered environment and BRDF maps and the environment uniform (bindings
//   1 to 7, below);
// - group 2: the lights (binding 0, `engine/shaders/common/lights.wgsl`) and the shadow maps
//   (bindings 1 to 4, `engine/shaders/common/shadows.wgsl`), then the light probes (bindings 5 to
//   8, below).
// Each pass binds the same bind groups for both groups.

struct EnvironmentProperties {
    sky_light: vec4f,
    ambient_light: vec4f,
};

@group(0) @binding(1)
var irradiance_texture: texture_cube<f32>;

@group(0) @binding(2)
var irradiance_sampler: sampler;

@group(0) @binding(3)
var prefilter_texture: texture_cube<f32>;

@group(0) @binding(4)
var prefilter_sampler: sampler;

@group(0) @binding(5)
var brdf_texture: texture_2d<f32>;

@group(0) @binding(6)
var brdf_sampler: sampler;

@group(0) @binding(7)
var<uniform> environment: EnvironmentProperties;

// The probes that hold the light bounced off the scene's fixed surfaces and how much of the sky
// those leave open. Their box is empty in a scene without a global illumination volume.
@group(2) @binding(5)
var<uniform> probe_grid: ProbeGrid;

@group(2) @binding(6)
var probe_light_texture: texture_2d<f32>;

@group(2) @binding(7)
var probe_distance_texture: texture_2d<f32>;

@group(2) @binding(8)
var probe_sampler: sampler;

// What the lighting needs of a shaded point. Directions are world space and unit length.
struct PbrShadingPoint {
    world_position: vec3f,
    // Linear base color.
    albedo: vec3f,
    // The shading normal, which the lighting uses.
    normal: vec3f,
    // The geometric normal, which shadow lookups offset along.
    geometric_normal: vec3f,
    metallic: f32,
    roughness: f32,
    // Multiplies the ambient and image-based light only.
    occlusion: f32,
    // Linear HDR radiance added on top.
    emission: vec3f,
};

// The linear HDR radiance leaving `point` towards the camera: every light's direct term, dimmed
// by its shadow, then the sky light, the bounced light and the flat ambient term, dimmed by the
// occlusion, then the emission. Every texture is sampled at an explicit level, so a pass may call it in
// non-uniform control flow; the irradiance and BRDF maps have a single level.
fn pbr_lighting(point: PbrShadingPoint) -> vec3f {
    let albedo = point.albedo;
    let n = point.normal;
    let metallic = point.metallic;
    let roughness = point.roughness;
    let view_position = vec3f(
        camera.inverse_view[3][0],
        camera.inverse_view[3][1],
        camera.inverse_view[3][2]
    );
    let v = normalize(view_position - point.world_position);
    let f0 = mix(vec3f(0.04), albedo, metallic);

    var color = vec3f(0.0);

    // The lights are grouped by kind (see `LightStorage`): one loop per kind over its range.
    let directional_end = light_storage.directional_count;
    let point_end = directional_end + light_storage.point_count;
    let spot_end = point_end + light_storage.spot_count;

    // Shadows dim each light's direct term only, never the ambient and image-based light. They
    // are looked up with the geometric normal, which the normal offset follows.
    let geometric_normal = point.geometric_normal;

    // A light that adds nothing here costs only its distance and cone.
    for (var i = 0u; i < directional_end; i++) {
        let light = light_storage.lights[i];
        let incidence = directional_radiance(light);
        if lights_surface(incidence, n) {
            let shadow = directional_shadow(light, point.world_position, geometric_normal);
            color += shadow *
                pbr(n, v, incidence.l, albedo, incidence.radiance, metallic, roughness);
        }
    }

    for (var i = directional_end; i < point_end; i++) {
        let incidence = point_radiance(light_storage.lights[i], point.world_position);
        if lights_surface(incidence, n) {
            color += pbr(n, v, incidence.l, albedo, incidence.radiance, metallic, roughness);
        }
    }

    for (var i = point_end; i < spot_end; i++) {
        let light = light_storage.lights[i];
        let incidence = spot_radiance(light, point.world_position);
        if lights_surface(incidence, n) {
            let shadow = spot_shadow(light, point.world_position, geometric_normal);
            color += shadow *
                pbr(n, v, incidence.l, albedo, incidence.radiance, metallic, roughness);
        }
    }

    // Ambient light
    let ks = f(f0, v, n, roughness);
    let kd = (1.0 - ks) * (1.0 - metallic);

    let r = reflect(-v, n);
    let probes = probe_light(
        probe_grid,
        probe_light_texture,
        probe_distance_texture,
        probe_sampler,
        point.world_position,
        n,
        v,
        r,
    );
    let irradiance = environment.sky_light.x * probes.sky *
        textureSampleLevel(irradiance_texture, irradiance_sampler, n, 0.0).rgb;
    let diffuse = kd * (irradiance + probes.light) * albedo;

    let prefiltered_color =
        environment.sky_light.x * probes.mirrored_sky *
        textureSampleLevel(
            prefilter_texture,
            prefilter_sampler,
            r,
            roughness * f32(textureNumLevels(prefilter_texture) - 1u)
        ).rgb;
    let brdf = textureSampleLevel(
        brdf_texture,
        brdf_sampler,
        vec2f(
            max(dot(n, v), 0.0),
            roughness
        ),
        0.0
    ).rg;
    let specular = prefiltered_color * (ks * brdf.x + brdf.y);

    let ambient = diffuse + specular;
    let direct_ambient = kd * environment.ambient_light.rgb * albedo;
    color += point.occlusion * (ambient + direct_ambient);
    color += point.emission;
    return color;
}
