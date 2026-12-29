# Shaders

Engine shaders are WGSL assets under `assets/engine/shaders/`, preprocessed by
`calyx_shader` and reflected through naga. `render::Shader` is the asset;
`AssetShaderLoader` feeds the preprocessor from the asset roots.

Code: `crates/calyx_scene/src/render/shader.rs`, the asset, and its
modules in `render/shader/`:

- `reflection.rs`: the bind-group layout entries reflected from the naga
  module, and the entries each compute entry point uses. It takes only the
  module, so its tests parse WGSL and need no device.
- `pipelines.rs`: the render and compute pipelines each shader builds on
  first use and caches, and `ComputeKernel`.
- `bindings.rs`: bind groups built by variable name, the groups materials
  fill, and the check that refuses a reload its renderers cannot follow.
- `enums.rs`: the check of a shader's `//#enum`s against the engine's enums.
- `validation_scope.rs`: the wgpu error scope that turns a validation error
  into a returned error.

`crates/calyx_scene/src/render/shader_loader.rs` and `crates/calyx_shader/`
(its crate rustdoc documents the directive language) do the preprocessing.

## Loading

- `AssetShaderLoader` implements `calyx_shader::ShaderLoader` over the asset
  roots. A shader naga rejects reports the original file and line through the
  preprocessor's source map.
- An include names a file from an asset root
  (`//#include "engine/shaders/common/camera.wgsl"`) and a load names the asset
  without its extension (`"engine/shaders/mesh/pbr"`).
- Materials, scenes and prefabs reference a shader by the UUID in its `.meta`,
  so move a shader with its `.meta` and its references keep working.

## Enums

WGSL has no enums, so a `//#enum` line declares one, which the preprocessor
replaces by an alias of `u32` and a constant per variant:

```wgsl
//#enum BlendMode: blend_mode { Opaque, Alpha }
// alias BlendMode = u32;
// const BLEND_MODE_OPAQUE: BlendMode = 0u; const BLEND_MODE_ALPHA: BlendMode = 1u;
```

- naga keeps the alias as the type's name, so a material uniform field of the
  type is a `ShaderVariable` with that `type_name`, and the material inspector
  shows the variants of `Shader::enums` in a drop-down.
- `: blend_mode` names the engine enum the shader's stands for, and is left out
  for any other enum. `blend_mode`, the engine's `MaterialBlendMode`, is the
  only one so far.
- A shader fails to load, naming the file and line, when its enum names an
  engine enum or a variant the engine lacks, or when a material has two fields
  of the blend mode (`render/shader/enums.rs`).
- WGSL tools that do not run the preprocessor report the generated names as
  unknown.

## Arrays in functions

A function reads an array from its binding and never takes it as an argument, alone or
inside a struct. WGSL passes arguments by value, and the compilers of older AMD cards keep
the copy in registers. With the grass's sixteen benders, one of ten waves ran at a time on
an RX 570. A new card hides this, so `no_shader_passes_an_array_by_value` checks every
shader (`render/shader/tests.rs`).

## Compute

- `Shader::compute_pipeline(entry_point)` builds and caches one compute
  pipeline per entry point, laid out with only the bindings that entry point
  uses.
- A shader with several compute entry points keeps no whole-module layout, so
  its kernels together may declare more resources than one kernel may use.
- `assets/engine/shaders/common/curve.wgsl` and
  `assets/engine/shaders/common/gradient.wgsl` evaluate `Curve`s and `Gradient`s
  on the GPU as `Curve::evaluate` and `Gradient::evaluate` do, reading keys
  through their `curve_storage` and `gradient_storage` parameters, which
  `GpuCurveKeys` and `GpuGradientKeys` pack.

## Hot reload

A shader reloads when its file or an included file changes
(`Asset::accept_reload`).

- A reload that changes a shader's bind-group layout or enums gets a new
  `Shader::layout_generation`, and a cache keyed on it, or on the live layout,
  rebuilds its bind group before the next draw.
- A renderer that builds a group through `Shader::create_bind_group`, which
  binds resources by the variable names the shader declares, follows a
  renumbered, reordered, dropped or restored binding; a binding under a name
  it does not bind is refused, naming it.
- A material follows any change to the groups it fills (3 and later, recorded
  on the shader when a material is built on it) that it can reflect: a
  uniform, a 2D texture or a filtering sampler (`Material::follow_shader`).
- A pass that binds another shader's materials checks
  `Shader::shares_material_group` and skips them until the two match.
- Groups bound by fixed binding numbers keep refusing any binding change until
  the editor restarts.

## Layout

Every engine shader sits in a folder of `assets/engine/shaders/` for its
purpose; none sits at the top level.

- `common/`: include modules with no entry point that shaders of several
  folders share: camera, constants, inputs and lights uniforms, shadows, the
  PBR helpers and lighting, `curve.wgsl` and `gradient.wgsl`, the cubemap face
  directions, the panorama lookup (`equirectangular.wgsl`), the light probes
  (`light_probes.wgsl`, `probe_pictures.wgsl`), the blend mode enum
  (`blend_mode.wgsl`), the motion vector encoding (`motion_vectors.wgsl`), and
  the full-screen triangle (`fullscreen.wgsl`) with
  its `vs_main` (`fullscreen_pass.wgsl`).
- `mesh/`: scene geometry: `mesh.wgsl` (the mesh instance and skinning
  module), the PBR scene shader and its G-buffer pass, the grass, ground and
  water shaders, the shadow pass, the object-id pick pass, the silhouettes of
  outlined objects and the motion of moved meshes.
- `deferred/`: the G-buffer encoding, its debug view and the deferred lighting
  pass.
- `environment/`: skybox drawing and image-based lighting: the
  equirectangular-to-cubemap, irradiance, prefilter and BRDF kernels and the
  skybox.
- `global_illumination/`: the lighting of the probes' pictures and the kernels
  that fold them into the probes.
- `particles/`: the particle renderer and the particle simulation kernels.
- `postprocess/`: post-processing passes and the modules only they share
  (`bloom_filters.wgsl`, `dof_common.wgsl`, `ssao_common.wgsl`,
  `camera_planes.wgsl`), plus the multisampled depth resolve the chain runs
  first. SSAO's shaders and the camera's motion vectors sit here too, though
  `render/ssao.rs` and `render/motion_vectors.rs` run them outside the chain.
- `editor/`: editor overlays and tooling the game does not draw: gizmos and
  gizmo icons with their object-id and silhouette passes, the grid, the
  selection outline and the objects it is drawn around, the
  overlay composite, and the thumbnail generator's shaders.
- `utility/`: GPU helpers with no part in a frame's scene: the 2D and cube mip
  generators.

A new shader goes in the folder of the pass or feature it belongs to. An
include module goes next to the shaders that use it when they share one
folder, as `postprocess/bloom_filters.wgsl` does, and in `common/` once
shaders of two folders use it. `render::shader_loader`'s
`every_engine_shader_resolves_its_includes_and_preprocesses` test fails when a
shader sits at the top level or an include path is stale.
