# G-Buffer

A geometry pass draws the scene's opaque PBR meshes (alpha-blended ones are
left to a [forward pass](pbr-materials.md#blend-mode)) into a G-buffer owned by
`SceneRenderer`, and a debug view shows one of its targets in place of the lit
image. The deferred lighting pass shades every opaque PBR mesh from this
G-buffer; the pass order is in
[Post-Processing Architecture](../post-processing/architecture.md#deferred-shading).

Code: `crates/calyx_render/src/render/gbuffer.rs` (`GBufferTargets`,
`GBufferRenderer`, `GBufferView`), `assets/engine/shaders/mesh/gbuffer.wgsl`
(the geometry pass), `assets/engine/shaders/deferred/gbuffer_encoding.wgsl` (the
normal encoding) and `assets/engine/shaders/deferred/gbuffer_view.wgsl` (the
debug view).

## Layout

Four color targets, single-sample at the scene's size, plus depth.

| Target | Format | R | G | B | A |
| --- | --- | --- | --- | --- | --- |
| `albedo` | `Rgba8UnormSrgb` | base color R | base color G | base color B | 1 where a surface was drawn, 0 elsewhere |
| `normals` | `Rgba16Float` | shading normal, octahedral X | shading normal, octahedral Y | geometric normal, octahedral X | geometric normal, octahedral Y |
| `material` | `Rgba8Unorm` | metallic | roughness | ambient occlusion | outline style / 255 |
| `emissive` | `Rgba16Float` | emission R | emission G | emission B | unused (1) |
| depth | `Depth32Float` | the scene's depth at one sample (see MSAA) | | | |

Every target clears to 0 each frame, so a pixel no PBR mesh covers (sky,
particles, meshes drawn with another shader) holds albedo alpha 0.

Which material input fills each channel, as
`engine/shaders/mesh/pbr_surface.wgsl` reads it for both the forward and the
geometry pass:

- **Albedo**: the base color texture (sRGB view) times `base_color_factor`,
  linear in the shader. The sRGB format stores it with more precision in the
  darks; a pass that samples or loads the target gets linear values back.
  Base color alpha is not stored: a fragment below `alpha_cutoff` is
  discarded, and every fragment kept is opaque.
- **Shading normal**: the vertex normal bent by the normal texture in the
  tangent frame of the vertex tangent, with X and Y scaled by `normal_scale`.
- **Geometric normal**: the interpolated vertex normal. The lighting pass
  offsets shadow lookups along it (see [Shadow Mapping](shadows.md)), so it
  is stored beside the shading normal.
- **Metallic**: `metallic` times the metallic-roughness texture's B.
- **Roughness**: `roughness` times the metallic-roughness texture's G.
- **Ambient occlusion**: `ambient_occlusion * (1 + occlusion_strength *
  (occlusion texture R - 1))`. The lighting pass applies it to the ambient
  and image-based light only.
- **Emission**: `emission_color * emission_strength * emissive texture`
  (sRGB view), linear HDR radiance.
- **Outline style**: the material's `outline_style` (`u32`, 0 by default, so
  every material saved before it existed loads with no outline), stored as
  `style / 255`, at most 255. The Outline post-processing effect reads it
  back as `round(a * 255)`: 0 draws no ink, `N` draws the effect's style
  `N - 1` (see Outlines in the post-processing architecture). The lighting
  pass and the debug view read only the material's RGB, so the alpha changes
  neither the shading nor the Material view.

Both normals are in view space, `camera.view` applied to the world-space
normal (the camera looks down +Z of its view space). A world normal is
`inverse_view` applied to it, which the shadow lookups need.

### Normal encoding

A normal is stored as its octahedral encoding (`gbuffer_encode_normal` and
`gbuffer_decode_normal` in `engine/shaders/deferred/gbuffer_encoding.wgsl`): the
unit vector divided by `|x| + |y| + |z|`, which lands it on the octahedron, with
the lower half (z < 0) folded over the upper half. That leaves two values in
`[-1, 1]`. In a 16-bit float channel the round trip stays within about 0.1
degree, well inside a shadow texel for the normal-offset bias, and two
encodings fit in one `Rgba16Float` texel: the shading and the geometric
normal cost one target.

### Emission

Emission has its own float target, which the deferred lighting pass adds
into its output, and the debug view can show on its own.

## The geometry pass

`GBufferRenderer::render` runs first in `SceneRenderer::render_scene_base`,
after the shadow pass, on the same command encoder and draw list as the
forward pass.

- It draws every batch of the shared `DrawList` whose shader is
  `engine/shaders/mesh/pbr`, and every water batch, whose shader is
  `engine/shaders/mesh/water`, with `engine/shaders/mesh/water_gbuffer.wgsl` in
  place of `gbuffer.wgsl` (see [Water](water.md)), and every
  blended ground batch, whose shader is `engine/shaders/mesh/ground`, with
  `engine/shaders/mesh/ground_gbuffer.wgsl` (see
  [Terrain](terrain.md#ground-shader)), and every grass batch, whose shader is
  `engine/shaders/mesh/grass`, with `engine/shaders/mesh/grass_gbuffer.wgsl`:
  the PBR material, its vertices drooped, swayed and bent by the scene's
  `ComponentGrassField`, which it reads as group 3 (`grass_field.wgsl`), leaving
  out the grass within a bender's fade radius; `engine/shaders/mesh/grass.wgsl`
  draws that grass after the lighting and forward passes, alpha blended and lit
  through `pbr_lighting`, with the field at group 0 binding 8 (see
  `MeshRenderer::render_grass`). A draw with any other shader takes the forward
  pass after lighting. The draw list is built once from the enabled meshes, so
  both passes skip the same disabled meshes, and with the renderer's
  `mesh_cull_mode`.
- Its vertex stage is `engine/shaders/mesh/pbr_vertex.wgsl`, the one `pbr.wgsl`
  uses, so skinned meshes, the rest pose included, write the same skinned
  positions, normals and tangents (`skinned_local` of
  `engine/shaders/mesh/mesh.wgsl`). The clip position is `@invariant`, so both
  pipelines compute the same depth.
- Group 0 is the scene camera, group 1 the mesh's instances and bones, and
  group 2 the material's own bind group, built for group 3 of `pbr.wgsl`, as
  the masked shadow pass binds it. The water pass binds a water material's
  group 3, built for `water.wgsl`, the same way, and writes each facet's
  flat normal as both normals, its colour, its roughness and outline style,
  and its glints as emission. The ground pass binds a ground material's
  group 3, built for `ground.wgsl`, and writes the blended colour, the
  interpolated normal as both normals, the roughness and the outline style,
  with no emission. It reads the material through the same
  `pbr_surface` that `pbr.wgsl` declares, and discards the fragments below
  the material's `alpha_cutoff`.
- It owns the depth: it clears it and tests `Less` in the draw order, so of
  fragments that tie in depth, such as two coplanar meshes, it keeps the
  first drawn. At one sample that depth is the scene depth; above one it is
  its own, which the lighting pass copies into the scene depth.

## MSAA

The G-buffer is single-sample and is never resolved: averaging normals or
material values across samples gives values no surface has, and a
multisampled G-buffer multiplies its memory by the sample count.

- PBR surfaces shade at one sample. Views replace MSAA with the FXAA or
  TAA pass of the post-processing chain (Anti-Aliasing component on the
  volume). The editor scene view, the Game tab and thumbnails render at one
  sample. Above one sample the lighting pass writes each pixel into all of
  its samples, so PBR edges are not multisampled; forward draws, the skybox
  and particles still are.
- **Above one sample** (tests render at four) the scene depth is
  multisampled and cannot be attached beside single-sample targets. The
  geometry pass then clears and writes its own single-sample `Depth32Float`
  depth, allocated with the targets, and the lighting pass writes that depth
  into the scene depth. Meshes drawn with other shaders are drawn after the
  geometry pass, so they never occlude a surface in the G-buffer; the debug
  view shows the PBR surface behind them.
- **Post-processing** reads the `normals`, `albedo` and `material` targets as
  they are, as `SceneInput::Normals`, `SceneInput::Albedo` and
  `SceneInput::Material`, at every sample count: there is no resolve to do. A pass that needs the depth of these surfaces alone
  reads `SceneInput::GBufferDepth`: above one sample the geometry pass's own
  depth, at one sample a copy of the scene depth taken right after the
  geometry pass, made only on frames whose chain reads it. See
  [Shared Inputs](../post-processing/architecture.md#shared-inputs).

## Motion vectors

The motion vectors say where each pixel's surface was in the view's last
frame. They are not a G-buffer target: the four targets already take the 32
bytes per sample that wgpu's default limits allow, and most frames have no
use for them. `MotionVectorRenderer`
(`crates/calyx_render/src/render/motion_vectors.rs`) writes them into a
target of its own after the particles, on the finished scene depth, and only
when a post-processing pass reads `SceneInput::Velocity` (see
[Shared Inputs](../post-processing/architecture.md#shared-inputs)). On any
other frame it holds no texture and records no pass.

- **Format**: `Rg16Float`, single-sample at the scene's size.
- **Space and sign**: UV, 0 to 1 with y down. `velocity = uv - previous_uv`,
  so a surface that moved right and down has a positive vector, and it was at
  `uv - velocity`. A component is clamped to 2: past 1 the surface was off
  the screen, as one that was behind the last camera also reads.
- **The camera's motion**: a full-screen pass
  (`engine/shaders/postprocess/camera_motion.wgsl`) takes each pixel's depth
  back through the last frame's view-projection as if the scene stood still.
  That covers every surface in the depth, static batches, terrain and foliage
  among them. The sky, and any pixel nothing was drawn at, counts as
  infinitely far away: it moves when the camera turns, not when it travels.
- **Moved meshes**: `engine/shaders/mesh/mesh_motion.wgsl` then draws the
  meshes whose transform or bone palette changed, from both poses. It tests
  `Equal` against the scene depth, so it writes only where the mesh is what
  the scene shows, and an alpha cutout needs no material. A forward shader
  has to place its vertices as `pbr_vertex.wgsl` does to pass that test. An
  object that leaves its static batch is compared with where the batch had it.
- **The last frame** belongs to the renderer, so two views of one scene do
  not disturb each other. An object is found in it by its id and its mesh, and
  one that is not there has just appeared and has only the camera's motion.
- **Jitter**: the vectors come from `SceneView::camera`'s projection, not the
  camera uniform's. TAA's sub-pixel jitter
  ([Temporal Anti-Aliasing](../post-processing/architecture.md#temporal-anti-aliasing))
  is in the uniform alone and leaves the camera's projection as it is.
  The meshes then still match the depth, and a still scene still reads zero:
  the vector lines up pixel with pixel, and the history is sampled at
  `uv - velocity` with no jitter to take off.

These have only the camera's motion:

- vertices a shader moves: grass sway and bending, and water waves, along
  with the whole of a grass or water object that moves;
- foliage whose owner moves, since its copies share one object and mesh;
- particles that write the scene depth;
- above one sample, moving meshes drawn with a forward shader, whose depth
  differs from sample to sample.

Alpha-blended meshes and the particles that write no depth have none of their
own: the pixel keeps the vector of the surface behind them.

## Debug view

`SceneView::gbuffer_view` selects a `GBufferView` (albedo,
normals, material or emissive) or `None` for the lit image.

- With a view selected, `finalize_scene` draws that target into the scene
  texture in place of the post-processing chain, and the editor overlays
  composite over it as usual. Albedo and emission are colors and show as
  such, emission through Reinhard (`x / (1 + x)`). Normals (each axis mapped
  from `[-1, 1]` to `[0, 1]`) and the material are data, written so the
  displayed byte is the stored value: 0.5 shows as 128. A pixel with albedo
  alpha 0 shows black.
- The view shows the G-buffer the frame already drew and shaded from; it
  adds no pass. The targets are created on the first frame and resized with
  the other scene textures.
- The editor's scene view has a view mode menu in its action bar (Lit,
  Albedo, Normals, Material, Emissive). `calyx_ctl view <lit|albedo|normals|material|emissive>`
  sets it remotely (`set_scene_view`).

## Deferred lighting

The lighting pass (`engine/shaders/deferred/lighting_common.wgsl`) rebuilds the
world position from the depth with `inverse_projection` and `inverse_view`,
decodes both normals and brings them to world space with `inverse_view`. It
shades with the shading normal through `pbr_lighting`
(`engine/shaders/common/pbr_lighting.wgsl`), which offsets shadow lookups along
the geometric normal and applies
ambient occlusion to the ambient and image-based terms only: the material's
occlusion times SSAO's, which runs between the geometry and the lighting pass
on this G-buffer's depth and geometric normals (see
[Ambient Occlusion](../post-processing/architecture.md#ambient-occlusion)).
It discards pixels whose albedo alpha is 0: the forward pass or the skybox
owns them.

## Testing

Headless tests in `crates/calyx_render/src/render/scene_renderer/tests.rs`:

- A plane turned 30 degrees writes its albedo, both normals, metallic,
  roughness, occlusion and emission at one and four samples, and nothing
  where it is not drawn.
- A normal map tilts the shading normal by the expected angle and leaves the
  geometric normal.
- A box discarded by its alpha cutoff leaves the box behind it in the
  G-buffer.
- Of two coplanar boxes, the G-buffer holds the one the lit image shows, at
  one and four samples.
- A skinned mesh in its rest pose writes its posed normal.
- Every frame draws the G-buffer, a view shows that same G-buffer, and the
  targets resize with the scene.
- The lit pixels match known radiances; see
  [Post-Processing Architecture](../post-processing/architecture.md#testing).
- Each debug view shows its target's expected bytes in the scene texture, and
  black where nothing is drawn.
- The motion vectors (`scene_renderer/tests/motion.rs`) match the projected
  motion of a known surface point for a moved and a turned camera, a moved
  object and a moved bone, at one and four samples. They are exactly zero for a
  still scene, on the first frame, after a resize, in another scene, on an
  object's first frame and once things stop; an occluder keeps its own; two
  views sharing a collection do not disturb each other; and a chain that does
  not read them holds no texture and shows the same image.
