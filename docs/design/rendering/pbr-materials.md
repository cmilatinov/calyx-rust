# PBR Materials

The material inputs of `engine/shaders/mesh/pbr` follow glTF's
metallic-roughness model. A `Material` binds values to the variables its shader
declares, and the deferred pass lights the result ([G-Buffer](gbuffer.md)), or
the forward pass for an alpha-blended material ([Blend mode](#blend-mode)).

Code: `assets/engine/shaders/mesh/pbr.wgsl`,
`crates/calyx_scene/src/assets/material.rs`,
`crates/calyx_render/src/render/material_cache.rs` (each view's uniform buffers
and bind groups for a material), `crates/calyx_scene/src/assets/texture.rs`,
`crates/calyx_scene/src/assets/import/tangents.rs`.

## Group 3

| Binding | Input |
| --- | --- |
| 0 | Base color texture, multiplied by `base_color_factor` |
| 2 | The `MaterialProperties` uniform |
| 3 | Metallic-roughness texture, whose B and G scale the `metallic` and `roughness` factors |
| 5 | Tangent-space normal texture (+Y up the image), scaled in X and Y by `normal_scale` |
| 7 | Emissive texture, multiplied by `emission_color * emission_strength` |
| 9 | Occlusion texture, whose R applies to the ambient light by `occlusion_strength`, on top of `ambient_occlusion` |

Each texture's sampler is bound right after it. An image file clamps outside the
texture coordinates 0 to 1 unless it is
[set to repeat](../assets/asset-files.md#repeating-textures). Point the occlusion and
metallic-roughness slots at the same image for glTF's packed
occlusion-roughness-metallic texture.

## Alpha cutoff

`alpha_cutoff` discards fragments whose base color alpha is below it (glTF
`MASK`) in the scene pass and in the shadow pass
([Shadow Mapping](shadows.md#the-shadow-pass)). The object-id pick, outline
and thumbnail passes draw the whole mesh.

## Blend mode

`blend_mode` is `Opaque`, the default, or `Alpha` (glTF `BLEND`).
An `Alpha` material blends its lit color, emission included, over the scene by
the alpha of the base color texture times `base_color_factor`. Only
materials on `engine/shaders/mesh/pbr` blend; other shaders ignore the mode. A
masked material is an opaque one with an `alpha_cutoff`; a blended one still
discards below its cutoff.

The mode is a field of the material uniform, of the enum `BlendMode` in
`assets/engine/shaders/common/blend_mode.wgsl`. That `//#enum` names the
engine's `MaterialBlendMode` (`blend_mode`), so `Material::blend_mode` finds the
field by its type, whatever it is called ([Enums](shaders.md#enums)).

A game makes and fades one through the material:

```rust
let mut material = Material::from_shader(registries, pbr_shader);
material.set_blend_mode(MaterialBlendMode::Alpha);
material.set_variable("base_color_factor", ShaderVariableValue::Color([r, g, b, a]));
let handle = registries.assets().create_or_update(name, material)?;
// Any later frame:
handle.write().set_variable("base_color_factor", ShaderVariableValue::Color([r, g, b, faded]));
```

Every object with the material shares its alpha, so objects that fade apart
need a material each (`Material::duplicate`). The mode may change at runtime
too.

- **Pass.** Blended meshes draw after the lighting, forward, transparent grass
  and skybox passes and before the particles, at the scene's sample count,
  through `fs_main` of `pbr.wgsl`: the same `pbr_lighting`, shadows received
  included, as the deferred path, without SSAO.
- **Depth.** They test the scene depth and never write it, so a nearer opaque
  surface hides them. Fog, depth of field and the editor's grid and gizmos
  treat a pixel they cover as the surface behind it.
- **Order.** Each view sorts them back to front per object, by the view depth
  of the object's origin; objects at one depth keep a fixed order. Triangles
  are not sorted, so meshes that intersect, or whose geometry lies far from
  their origin, can blend in the wrong order.
- **Back faces** are always culled, so a closed mesh does not show its far
  side through itself. Two front faces of one mesh that overlap on screen, such
  as a chimney before its roof, both blend. A flat mesh shows from its front
  side only.
- **Left out.** They are not in the G-buffer, so they get no ambient occlusion
  or ink outline, and the ink of the surfaces behind draws over them. They cast
  no shadow, whatever `cast_shadows` says, and join no static batch.
- **Picking** takes the whole mesh, a fully faded one included.

There is no order-independent transparency, refraction or transparent shadow.

## Saved materials

Uniform fields are only appended, so a saved material's offsets stay valid. A
`.cxmat` lacking a variable its shader declares gets the reflected default
when it loads: white textures and colors, the flat normal for a normal
texture, one for `normal_scale` and `occlusion_strength`, and zero otherwise,
which together render as the material did before the input existed. An enum is
saved as its number, so its variants are only appended too.

## Color space

Texture color space is chosen per material slot, not per image.

- An 8-bit image texture also gets a copy in the sRGB form of its format
  (`Texture::srgb_texture`), whose mips are filtered after decoding so a
  minified color image keeps its brightness.
- A slot whose shader variable names a color (base color, albedo, diffuse,
  emissive) binds that copy's view, so it decodes sRGB.
- Every other slot reads the stored texture, whose mips average the channels
  as stored.
- A solid `Color` source holds linear values in any slot.

## Tangents

Mesh vertices carry a tangent (`Vertex` location 8): `xyz` along increasing U,
`w` the handedness of the bitangent `cross(normal, tangent) * w`, which points
up the image.

- The glTF importer reads `TANGENT`.
- Any imported mesh without tangents gets them from
  `assets/import/tangents.rs`, a MikkTSpace-style generator (angle-weighted
  per-triangle frames projected onto each normal, with vertices split where UV
  handedness flips).
- The PBR vertex shader skins tangents with the same bone matrices as normals.
- A mesh built in code without tangents gets `Mesh::DEFAULT_TANGENT`.
