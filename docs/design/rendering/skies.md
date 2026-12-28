# Skies

A `Skybox` asset (`.hdr`, `.exr`) is an equirectangular panorama. A sky light
(`ComponentSkyLight`) draws it behind the scene and lights the scene with it.

Code: `crates/calyx_scene/src/assets/skybox.rs`,
`crates/calyx_render/src/render/skybox_renderer.rs`,
`assets/engine/shaders/environment/`,
`assets/engine/shaders/common/equirectangular.wgsl` and
`assets/engine/shaders/common/cubemap_face.wgsl`.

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

## Sharpness

The background samples the panorama itself, with linear filtering across its
seam and between its mips, so a sky is as sharp as its panorama allows and no
face size caps it. `sample_equirectangular` picks the mip from the angle a
pixel covers:

- A panorama coarser than the view is magnified smoothly. One finer than the
  view is averaged down instead of shimmering.
- The panorama that matches a view pixel for pixel is about
  `pi * view height / tan(vertical field of view / 2)` texels wide. At
  1920 x 1080 with a 52 degree vertical field of view that is about 7000, so
  an 8192 x 4096 panorama is full detail there and a 4096 x 2048 one is
  stretched about 1.7 times.
- The device allows textures up to 8192 texels a side.
- A project can set a
  [maximum sky size](../project/standalone-player.md#maximum-sky-size), to which
  packaging shrinks larger panoramas.

## GPU memory

| Texture | Size and format | Memory |
| --- | --- | --- |
| Panorama, 8192 x 4096 | `Rgba32Float`, all mips | 683 MiB |
| Panorama, 4096 x 2048 | `Rgba32Float`, all mips | 171 MiB |
| Panorama, 2048 x 1024 | `Rgba32Float`, all mips | 43 MiB |
| Lighting cube map | 6 x 1024 x 1024 `Rgba16Float`, 5 mips | 64 MiB |
| Prefiltered map | 6 x 256 x 256 `Rgba16Float`, 5 mips | 4 MiB |
| BRDF table | 512 x 512 `Rg32Float` | 2 MiB |
| Irradiance map | 6 x 32 x 32 `Rgba16Float` | 48 KiB |

So a sky takes about 70 MiB plus its panorama, `width * height * 16` bytes and
a third more for the mips. All of it stays while the asset is loaded. Doubling
a panorama's width takes four times its memory, so pick the size from the
sharpness rule above.

## When a sky loads

A large panorama takes far longer than a frame to decode, so a view asks for
its sky in the background and draws the scene without it until it is in. The
editor's views do this, so opening a scene does not block the editor.

The standalone player shows a scene only once its sky and other assets have
[loaded](../project/standalone-player.md#loading-a-scene). Its first frame
computes the lighting maps below before it draws with them, so the light does
not change after that frame.

## Lighting maps

The first frame that uses a sky computes, on the GPU:

1. a cube map of the panorama with 1024-texel faces, filtered from the
   panorama's mip that matches the angle a texel covers. Only the lighting maps
   read it,
2. an irradiance cube map from it, which lights diffuse surfaces by their
   normal,
3. a prefiltered cube map from it, with a mip per roughness, which lights
   specular surfaces by their reflection vector.

Every pass that writes a cube map takes its texel's direction from
`cubemap_texel_direction` in `cubemap_face.wgsl`, which follows the layer
order, row direction and column direction the GPU samples cube maps with. A
pass that built the direction itself could flip its map against the others.

`render/scene_renderer/tests/sky.rs` pins all of this: a panorama marked left,
right, up and down is drawn the way round it was made; a mirror and a rough
surface facing each axis take the colour the background shows there; single
texels are filtered linearly at the centre column, the seam and a pole; and an
8k panorama averages out where the view or a lighting map is coarser.

## Lighting an interior

A sky's light has no shadows, so it lights the floor of a closed room as
strongly as open ground and tints it with the sky's color.

To light the room by what comes through its openings, add a Global Illumination
Volume whose box fits the room. In the box a surface gets only the share of the
sky light that the room's fixed objects let through. A closed room gets none,
and its metals do not reflect the sky. Outside the box the sky lights as
before. [Global Illumination](global-illumination.md) says which objects block
the sky. Then light the room with glowing surfaces, point or spot lights, or
with an ambient light for an even base, which the volume does not change.

Without a volume, lower the sky light's `intensity`, for example to 0.15. It
multiplies the diffuse and specular light on every surface and nothing else, so
the sky seen through a window keeps its brightness. It is one value for the
whole scene, so the ground outside the window gets less sky light too.
