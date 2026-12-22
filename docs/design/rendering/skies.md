# Skies

A `Skybox` asset (`.hdr`, `.exr`) is an equirectangular panorama. A sky light
(`ComponentSkyLight`) draws it behind the scene and lights the scene with it.

Code: `crates/calyx_engine/src/assets/skybox.rs`,
`crates/calyx_engine/src/render/skybox_renderer.rs`,
`assets/shaders/environment/`, `assets/shaders/common/equirectangular.wgsl`
and `assets/shaders/common/cubemap_face.wgsl`.

## Orientation

The engine's axes are left-handed: +Y is up, and a viewer facing +Z has +X on
the right.

- The panorama's centre column faces **+X**.
- Longitude grows to the right in the image, from +X **towards -Z**. A quarter
  of the image right of the centre column faces -Z, a quarter left of it
  faces +Z, and the left and right edges meet at -X.
- The top row faces +Y and the bottom row -Y.

Seen from inside the sphere, the sky therefore reads the same way round as the
image file. The pixel at `u`, `v`, counted 0 to 1 from the top left, shows

```
longitude = (u - 0.5) * 2 pi
latitude  = (0.5 - v) * pi
direction = (cos latitude * cos longitude, sin latitude, -cos latitude * sin longitude)
```

A sky light does not turn its sky. A game that needs a feature in another
direction shifts the image's columns before it ships the panorama: moving them
right by a quarter of the width moves what faced +X to face -Z.

`equirectangular_uv` in `equirectangular.wgsl` is the one place that holds this
mapping. The background, the lighting maps and the editor's skybox thumbnail,
which looks towards +Z, all go through it.

## Lighting maps

The first frame that uses a sky computes, on the GPU:

1. a cube map of the panorama,
2. an irradiance cube map from it, which lights diffuse surfaces by their
   normal,
3. a prefiltered cube map from it, with a mip per roughness, which lights
   specular surfaces by their reflection vector.

Every pass that writes a cube map takes its texel's direction from
`cubemap_texel_direction` in `cubemap_face.wgsl`, which follows the layer
order, row direction and column direction the GPU samples cube maps with. A
pass that built the direction itself could flip its map against the others.

`render/scene_renderer/tests/sky.rs` pins both halves: a panorama marked left,
right, up and down is drawn the way round it was made, and a mirror and a
rough surface facing each axis take the colour the background shows there.
