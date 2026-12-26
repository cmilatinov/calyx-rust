# Model import fixtures

Test-only models loaded by the import snapshot tests through `TestAssets::models`.

## RiggedFigure

`glb/RiggedFigure.glb` is the Rigged Figure sample model from the
[Khronos glTF Sample Assets](https://github.com/KhronosGroup/glTF-Sample-Assets/tree/main/Models/RiggedFigure),
© 2017 Cesium, licensed under
[Creative Commons Attribution 4.0 International](https://creativecommons.org/licenses/by/4.0/legalcode).

`fbx/RiggedFigure.fbx` is the same model converted to FBX with Blender 4.0: imported from the GLB
with default settings, the scene frame range set to the animation's own range (frames 0 to 30 at
24 fps), and exported with leaf bones off and the animation baked. It carries the same
attribution and licence.

`fbx/RiggedFigureOffset.fbx` is the same conversion with every animation key moved 30 frames later,
the frame range set to frames 30 to 60, and the current frame moved by the same amount, so its
static pose matches. It checks that a clip whose playback range starts after frame 0 plays from
its first key.

## TwoObjects

`obj/TwoObjects.obj` is hand-written: a textured quad in object `Left`, and an untextured quad in
object `Right` whose two triangles use different materials. It checks that a mesh asset keeps
every object and material part of an OBJ file.

## TwoMaterials

`fbx/TwoMaterials.fbx` was made with Blender 4.0: the default cube, named `Cube`, with materials
`Red` and `Blue`, its top face using `Blue`, exported with default settings. It checks that a
prefab keeps every material part of one FBX node.

## TwoSkins

`gltf/TwoSkins.gltf` is a hand-built model written by a script: two meshes skinned by one
Hip, Spine and Arm joint tree, whose skins list the joints in different orders and counts (the
body's `[Hip, Spine]`, the arm's `[Arm, Spine, Hip]`), and a one-second clip that moves the hip
and turns the spine but has no channel for the arm. It checks that each skinned mesh follows its
own bones.

## Materials

`gltf/Materials.gltf` and `gltf/Materials_orm.png` are hand-built, written by a script: one node
`Panel` whose mesh has three quad primitives, using the material `Painted`, an unnamed `MASK`
material with `alphaCutoff` 0.3, and no material. `Painted` sets every metallic-roughness input:
a base color image embedded in a buffer view, an emissive image in a data URI, an external
occlusion-roughness-metallic image used by two slots, and a normal texture whose image
`Missing.png` does not exist. The masked material samples the buffer view image with a second
sampler (mirrored repeat, clamp, nearest), and a third material, `Unused`, is a `BLEND`
material with base color alpha 0.4 that no primitive uses. It checks the material and texture sub-assets, their ids across a reimport, the
per-primitive material in the prefab and an override surviving a reimport.

## Lods

`gltf/Lods.gltf` is hand-built, written by a script: nodes `Rock_LOD0` to `Rock_LOD3`, then `Sign`
and `Post_LOD0`, all quads and triangles in the XY plane. `Rock_LOD0` has two quads, in the
materials `Stone` and `Moss`. `Rock_LOD1` has a triangle in each, half the size on a node scaled
by 2. `Rock_LOD2` has only the `Stone` triangle, and `Rock_LOD3` one in `Billboard`, which the
first level does not use. It checks which meshes become levels of another.

`fbx/Lods.fbx` was made with a Blender 5.3 script and exported with default settings: a quad and a
triangle, each shared by several objects. The empty `Front`, turned and scaled, holds `Rock_LOD0`
and `Rock_LOD1`. The empty `Back`, turned and scaled another way, holds a copy of each named
`RockBack` and `RockBackLow`, and `FarRock` is the triangle on its own.

## Tank_002

`fbx/Tank_002.fbx` is the sandbox tank's source model, credited in
[Third-Party Sandbox Assets](../../../../../sandbox/THIRD_PARTY_ASSETS.md). Its left and right parts
share node names. It checks that such parts import as distinct objects.
