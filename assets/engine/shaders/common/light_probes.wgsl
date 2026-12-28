// A grid of light probes, as `render::ProbeGrid` holds it: how its tiles are laid out and how a
// surface reads the light. It declares no bindings, so any renderer can include it and pass its own.
//
// Each probe has a tile in two textures, both indexed by direction through `probe_tile_uv`:
// - the light texture holds the light arriving from the half space around the direction, weighted
//   by the cosine, as the mean radiance: `albedo * light` is what a matte surface reflects;
// - the distance texture holds the mean distance to the nearest surface in R, the mean of its
//   square in G, and in B 1 for a probe in the open, 0 for one inside an object or not drawn yet.
// A tile has a border of one texel that continues it across the octahedron's edges, so linear
// filtering never reads a neighbouring probe.

// Side of a tile without its border.
const PROBE_LIGHT_TEXELS: f32 = 6.0;
const PROBE_DISTANCE_TEXELS: f32 = 14.0;

// How far off its surface, in probe spacings, a point reads the probes: along the normal, and
// towards the viewer. It keeps a wall from hiding the probes in front of it.
const PROBE_NORMAL_OFFSET: f32 = 0.075;
const PROBE_VIEW_OFFSET: f32 = 0.025;

struct ProbeGrid {
    // The first probe's position.
    origin: vec3f,
    // Multiplies the light. 0 turns the grid off.
    strength: f32,
    spacing: vec3f,
    // Tiles in a row of the textures.
    columns: u32,
    counts: vec3u,
    _padding0: u32,
    // The box the grid lights.
    box_min: vec3f,
    _padding1: u32,
    box_max: vec3f,
    _padding2: u32,
};

fn probe_position(grid: ProbeGrid, probe: u32) -> vec3f {
    let cell = vec3u(
        probe % grid.counts.x,
        (probe / grid.counts.x) % grid.counts.y,
        probe / (grid.counts.x * grid.counts.y),
    );
    return grid.origin + vec3f(cell) * grid.spacing;
}

fn probe_index(grid: ProbeGrid, cell: vec3u) -> u32 {
    return cell.x + grid.counts.x * (cell.y + grid.counts.y * cell.z);
}

fn probe_sign(v: vec2f) -> vec2f {
    return select(vec2f(-1.0), vec2f(1.0), v >= vec2f(0.0));
}

// The octahedral place of the unit vector `direction`, in [-1, 1].
fn probe_encode(direction: vec3f) -> vec2f {
    let p = direction.xz / (abs(direction.x) + abs(direction.y) + abs(direction.z));
    if direction.y < 0.0 {
        return (1.0 - abs(p.yx)) * probe_sign(p);
    }
    return p;
}

// The unit vector at the octahedral place `encoded`. A place up to one square outside [-1, 1]
// gives the direction across the octahedron's edge there.
fn probe_decode(encoded: vec2f) -> vec3f {
    var e = encoded;
    if abs(e.x) > 1.0 {
        e = vec2f(sign(e.x) * (2.0 - abs(e.x)), -e.y);
    }
    if abs(e.y) > 1.0 {
        e = vec2f(-e.x, sign(e.y) * (2.0 - abs(e.y)));
    }
    let y = 1.0 - abs(e.x) - abs(e.y);
    if y < 0.0 {
        e = (1.0 - abs(e.yx)) * probe_sign(e);
    }
    return normalize(vec3f(e.x, y, e.y));
}

// The direction of texel `texel` of a tile, border included, whose side without it is `texels`.
fn probe_texel_direction(texel: vec2u, texels: f32) -> vec3f {
    return probe_decode((vec2f(texel) - 0.5) / texels * 2.0 - 1.0);
}

// Where `direction` is in the tile of `probe`, in a texture of `size` texels.
fn probe_tile_uv(
    grid: ProbeGrid, probe: u32, direction: vec3f, texels: f32, size: vec2u
) -> vec2f {
    let tile = vec2f(vec2u(probe % grid.columns, probe / grid.columns));
    let texel = (probe_encode(direction) * 0.5 + 0.5) * texels + 1.0;
    return (tile * (texels + 2.0) + texel) / vec2f(size);
}

// How likely a point `distance` away from a probe is in its sight, from the mean `moments.x` and
// mean square `moments.y` of the distances the probe sees that way (Chebyshev's inequality).
fn probe_visibility(moments: vec2f, distance: f32) -> f32 {
    if distance <= moments.x {
        return 1.0;
    }
    let variance = max(moments.y - moments.x * moments.x, 0.02);
    let past = distance - moments.x;
    let visible = variance / (variance + past * past);
    return visible * visible * visible;
}

// The light on a surface at `position` that faces `normal`, seen from the direction `to_viewer`,
// all in world space: the mean radiance a matte surface multiplies by its albedo, times the grid's
// strength. 0 outside the grid's box. A probe that does not see the point, because a wall is in
// between, adds nothing as long as another does.
fn probe_light(
    grid: ProbeGrid,
    light_texture: texture_2d<f32>,
    distance_texture: texture_2d<f32>,
    probe_sampler: sampler,
    position: vec3f,
    normal: vec3f,
    to_viewer: vec3f,
) -> vec3f {
    if grid.strength <= 0.0 {
        return vec3f(0.0);
    }
    let reach = min(grid.spacing.x, min(grid.spacing.y, grid.spacing.z));
    let off_surface = position + normal * PROBE_NORMAL_OFFSET * reach;
    if any(off_surface < grid.box_min) || any(off_surface > grid.box_max) {
        return vec3f(0.0);
    }
    let from_point = off_surface + to_viewer * PROBE_VIEW_OFFSET * reach;
    let last = vec3f(grid.counts - 1u);
    let place = clamp((from_point - grid.origin) / grid.spacing, vec3f(0.0), last);
    let base = min(floor(place), max(last - 1.0, vec3f(0.0)));
    let fraction = place - base;
    let light_size = textureDimensions(light_texture);
    let distance_size = textureDimensions(distance_texture);

    var light = vec3f(0.0);
    var total = 0.0;
    for (var corner = 0u; corner < 8u; corner++) {
        let step = vec3u(corner, corner >> 1u, corner >> 2u) & vec3u(1u);
        let sides = mix(1.0 - fraction, fraction, vec3f(step));
        var weight = sides.x * sides.y * sides.z;
        // Also skips the cells past the last probe of an axis, whose fraction is 0.
        if weight < 0.001 {
            continue;
        }
        let cell = vec3u(base) + step;
        let probe = probe_index(grid, cell);
        let to_point = from_point - (grid.origin + vec3f(cell) * grid.spacing);
        let distance = length(to_point);
        let direction = to_point / max(distance, 0.001);
        let moments = textureSampleLevel(
            distance_texture,
            probe_sampler,
            probe_tile_uv(grid, probe, direction, PROBE_DISTANCE_TEXELS, distance_size),
            0.0,
        );
        if moments.z < 0.5 {
            continue;
        }
        // Probes behind the surface count little, without a hard edge where they start to.
        let facing = dot(-direction, normal) * 0.5 + 0.5;
        weight *= facing * facing + 0.1;
        weight *= max(probe_visibility(moments.xy, distance), 0.0005);
        light += weight * textureSampleLevel(
            light_texture,
            probe_sampler,
            probe_tile_uv(grid, probe, normal, PROBE_LIGHT_TEXELS, light_size),
            0.0,
        ).rgb;
        total += weight;
    }
    if total <= 0.0 {
        return vec3f(0.0);
    }
    return light / total * grid.strength;
}
