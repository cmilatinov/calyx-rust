# Model Import

A model file imports as a prefab with mesh, animation, material and texture
sub-assets. `assets/import` turns a file into a library-independent imported
scene (meshes, node tree, baked animations), using ufbx for FBX and OBJ and
the gltf crate for glTF and GLB. Collada (`.dae`) is not supported.

Code: `crates/calyx_scene/src/assets/import/` (`gltf.rs`, `ufbx.rs`,
`tangents.rs`, `lods.rs`, and `prefab.rs`, the prefab importer),
`Material::from_imported` and `Texture::from_imported`.

## What a model becomes

- A `.cxprefab` is authored; an FBX, glTF or GLB model imports into mesh and
  animation sub-assets, and glTF and GLB also into material and texture
  sub-assets.
- Every sub-asset of a model shares one namespace (meshes, then animations,
  materials and textures, each made unique with a `_<n>` suffix), and its id
  is the hash of `<model>/<name>`, so it stays the same across reimports
  while the file's names do.
- Imported meshes without tangents get them from `assets/import/tangents.rs`;
  see [PBR materials](../rendering/pbr-materials.md#tangents).

## Axes

glTF is right-handed and Calyx is left-handed. The glTF import reads the points
unchanged and only turns the faces around, so a glTF or GLB file from elsewhere
comes in mirrored: lettering on it reads backwards. To correct one, mirror it on
one axis in Blender before the export, apply the transform and recalculate the
normals to the outside. [`calyx_gen`](../tools/asset-gen.md#how-the-mesh-is-made)
does that for its own files.

## Levels of detail

Nodes with meshes whose names differ only in the number of an `_LOD<n>` suffix,
such as `Rock_LOD0`, `Rock_LOD1` and `Rock_LOD2`, import as the levels of one
mesh. In Blender the object's name counts and not its mesh data's. How a view
picks a level is in
[Draw Collection](../rendering/draw-collection.md#levels-of-detail).

- The lowest number is the most detailed level. Its mesh keeps its name and so
  its sub-asset id, usually `<model>/Rock_LOD0`. A mesh is named after the first
  node that shows it, which can be another one. `Mesh::lods` holds the other
  levels, in the order of their numbers, which may have gaps. They are no
  sub-assets, and their nodes make no objects unless they have children.
- Nodes can share mesh data. Every node that shows the detailed mesh draws its
  levels, so a copy of a level beside a copy of the detailed mesh is dropped
  too. A node that shows a level's mesh anywhere else, such as a cheap rock in
  the background, keeps it as a mesh of its own.
- Several nodes can have one name, such as `Rock_LOD0` under different parents. A
  simpler level belongs to the detailed node under its own parent or above it.
  When there are several, or none, it belongs to the one in exactly its place.
- When the file is unclear, all meshes of the name stay apart, as they would
  without the suffix, with a warning. That is so when the rule above does not
  leave one detailed node, when another copy of the detailed mesh or another
  detailed node of the name is nearer to the level, when two nodes are the same
  level of one node, or when only some of the nodes have a mesh. Nodes that
  share a detailed mesh but not its levels stay apart too.
- Blender names copies `Rock_LOD0.001`, which is no `_LOD<n>` name. A linked
  copy (Alt+D) still gets its levels, since it shares the detailed mesh. A full
  copy (Shift+D) imports without levels and without a warning, so rename its
  objects, for example to `Rock2_LOD0` and `Rock2_LOD1`.
- An FBX mesh that several nodes share, with a geometry transform such as a
  3ds Max pivot offset gives, imports without levels. It sits on an unnamed
  helper node under each of them, so no node with an `_LOD<n>` name has it.
- Everything except the scene renderer, such as thumbnail framing, reads only
  the most detailed level.
- A mesh with several materials is one mesh per material. Each takes the parts
  of the simpler levels with its material. It draws nothing at a level that has
  none, so a level can drop a small part. FBX materials are not imported, so
  the parts of an FBX match by their order: a level of an FBX can drop only its
  last materials, or the parts after the dropped one pair wrongly.
- A level draws with the materials of the most detailed one. A level that uses
  another material is left out with a warning.
- A level stays where the file places it relative to the most detailed one, so
  export the levels in one place and not side by side. Under another parent, a
  level has to be in the detailed one's place.
- A name without a second level, a skinned mesh, and an OBJ, whose objects all
  merge into one mesh, import without levels.

## glTF materials

- Each glTF material becomes a material sub-asset on `engine/shaders/mesh/pbr`,
  named after it or `material_<index>`, with base color factor and texture,
  metallic and roughness factors and texture, normal texture and scale,
  emissive factor (as `emission_color` with `emission_strength` 1) and
  texture, and occlusion texture and strength; `ambient_occlusion` is 1.
- `MASK` sets `alpha_cutoff`, and `OPAQUE` and `BLEND` leave it at 0. `BLEND`
  sets the material's [blend mode](../rendering/pbr-materials.md#blend-mode).
- Each pair of an image and a sampler becomes a texture sub-asset, named after
  the image, its file name or `image_<index>`, so an image several slots use
  uploads once with both its stored and sRGB views. The sampler's wrap modes
  and filters are kept, and a sampler without a mip filter samples only the
  full-size image.
- An image read from a buffer view, a data URI or an external file that is
  missing or does not decode is logged, and its slots keep their default.
- Each mesh component of the prefab takes its primitive's material, or
  `engine/materials/default` for a primitive with none. A material set by hand
  on an instance is a [prefab-link](../scene/prefab-links.md) override and
  survives a reimport.

## Not imported

FBX materials, `doubleSided`, vertex colors, texture
coordinate sets other than `TEXCOORD_0`, the `KHR_materials_*`,
`KHR_texture_transform` and `KHR_texture_basisu` extensions, cameras, lights
and morph targets. Imported materials have no editable on-disk copy.

## Testing

Import snapshot tests compare each model against references captured from the
former assimp importer, and the GLB fixture's animation against the FBX
fixture's; see `crates/calyx_scene/tests/fixtures/`.
