# Lights

The draw collection gathers every enabled light of the scene each frame, and
`LightManager` packs them into one storage buffer that every lit pass reads
through `assets/engine/shaders/common/lights.wgsl`. Shadows are in
[Shadow Mapping](shadows.md).

Code: `crates/calyx_render/src/render/light_manager.rs`,
`crates/calyx_render/src/render/draw_collection/lights.rs` (gathering),
`assets/engine/shaders/common/lights.wgsl`.

## Light buffer

`LightManager` packs every enabled directional, point and spot light into
`LightStorage` at group 2 binding 0: a 16-byte header of per-kind counts, then
one 64-byte `Light` per light, grouped by kind (directional, then point, then
spot).

- The range a light sits in is its kind, so the PBR shader runs one loop per
  kind and a light carries no kind field.
- `lights_surface` in `lights.wgsl` tells whether a light adds anything to a
  point: it is in range, inside the cone, not at zero intensity, and on the side
  the surface faces. The loops skip the shadow lookup and the BRDF of any other
  light, so a light costs next to nothing where it does not reach. Every pixel
  still visits every light.
- Each kind reads only its own fields.
- `shadow_index` indexes the light's shadow.
- A disabled light is never gathered; the lights carry no `active` field of
  their own (see [Component Enabled State](../scene/component-enabled-state.md)).

The same bind group holds the shadows (bindings 1 to 4) and the probes of the
scene's bounced light (bindings 5 to 8, see
[Global Illumination](global-illumination.md)).

## Falloff

`light_distance_attenuation` in `lights.wgsl`, shared by point and spot lights
and by every lit pass that includes the file, is

```
saturate(1 - (d/r)^4)^2 / (d^2 + 1)
```

for a point `d` world units from the light and the light's range `r`
(`ComponentPointLight::radius`, `ComponentSpotLight::range`).

- It is inverse-square with a `+1` that keeps it finite at the light, windowed
  so it reaches exactly 0 at `r` and stays 0 beyond.
- `intensity` is therefore the light's radiance at distance 0 before the
  color: a surface 1 unit away receives half of it and one 3 units away a
  tenth, while well inside the range. The window only dims the outer part of
  the range.
- A spot light multiplies the falloff by its cone factor.
- Directional light `intensity` is the radiance everywhere.
