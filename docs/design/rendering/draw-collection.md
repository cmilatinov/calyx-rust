# Draw Collection and Static Batches

What a scene draws does not depend on the camera, so a `DrawCollection`
collects the meshes, foliage, terrain, water and skinned meshes of one scene
once a frame, with their resolved assets and object ids, and every view of
that scene draws from it. Each view keeps its own instance lists
(`view_instances.rs`) and its own material uniform buffers and bind groups
(`material_cache.rs`). Static mesh objects are merged into
static batches inside the collection.

Code: `crates/calyx_render/src/render/draw_collection.rs`, with the static
batches and the light gathering in
`crates/calyx_render/src/render/draw_collection/`,
the `terrain_cache.rs` and `water_cache.rs` beside it,
`crates/calyx_render/src/render/scene_renderer.rs` (the frame graph), with
its targets, picking and sky selection in
`crates/calyx_render/src/render/scene_renderer/`.

## Scene renderer

`SceneRenderer` draws mesh, skybox, grid, gizmos and particles. Opaque PBR
meshes shade only through the deferred path: a geometry pass into the
G-buffer, then a full-screen lighting pass through
`assets/engine/shaders/common/pbr_lighting.wgsl`. Draws with any other shader
take a forward pass after it, against its depth; see [G-Buffer](gbuffer.md).
Alpha-blended PBR draws are collected apart, in `blended_draws`, which only the
blended and object id passes read; each view sorts them back to front (see
[Blend mode](pbr-materials.md#blend-mode)).

### Renderer settings and view settings

A setting belongs to the renderer when it is fixed for the renderer's life,
and to the view when a frame may change it.

| Type | Given to | Holds |
| --- | --- | --- |
| `SceneRendererOptions` | `SceneRenderer::new` | the editor grid, the mesh cull mode, the MSAA sample count, shadows, the object id pass and the profiler name |
| `SceneView` | every `render_scene_base` and `render_scene_with` | the render `Camera` with its clear color, its transform, the view's own environment, the gizmo options, the G-buffer view, whether the view is `continuous`, and the shadows and post-process effects it leaves out |

`SceneView::new` shows the lit scene under its own sky without gizmos, and a
caller sets the other fields it needs. A view drawn every frame, without
editor overlays, sets `continuous`, or TAA shows as FXAA in it
([Temporal Anti-Aliasing](../post-processing/architecture.md#temporal-anti-aliasing)). The Scene view, the Game panel, the
player, the thumbnails and the remote captures each build one for every
render, so nothing carries over from the frame before. `finalize_scene`
finishes the view rendered last.

## The only scene reader

`DrawCollection::collect` is the one place render code reads the scene.
Besides the draws it gathers these as plain values:

- the enabled directional, point and spot lights and the summed ambient
  light, which `LightManager::build_data` packs;
- the enabled sky lights, from which each view selects its sky;
- the first enabled grass field, as a `GrassFieldUniform` at time 0, which
  each view sets to its own clock;
- the enabled particle systems, with their emitters' world transforms, which
  the particle renderer draws from the simulation;
- the first enabled global illumination volume, whose probes the collection
  measures (see [Global Illumination](global-illumination.md));
- the post-process volumes (`PostProcessVolumes`), which each view resolves
  into its `PostProcessSettings` at its own camera.

The water's glint light is the brightest of the collected directional lights.
Two readers are left outside it. The gizmo overlay walks the scene to call the
component gizmo hooks and the physics debug renderer, because gizmos depend
on the view's camera and selection. `ParticleSimulation` reads the emitters
when the game loop steps it, which is a simulation step, not a frame.

The collected volumes hold boxed effects, whose types a project assembly may
define. The editor calls `DrawCollection::clear_post_process_volumes` with
`SceneRenderer::clear_post_process_settings` before it replaces the assembly.

## Sharing a collection

- `collect` is for a scene that runs and `collect_while_editing` for one that is
  being edited. They differ only in
  [when they measure the bounced light](global-illumination.md#when-it-is-measured).
- `SceneRenderer::render_scene_with` draws a shared collection. The editor
  collects once a frame for its Scene and Game views.
- `render_scene_base` collects into the renderer's own collection.
- A collection of another scene is not drawn: the renderer collects its own
  instead.
- A view borrows the collection for the frame and copies none of its fields.
  It locks the collection's assets together with its own sky's
  (`AssetRenderState::lock_with`). Its `ObjectPicker` shares the
  collection's object ids through an `Arc` and numbers the objects only its
  gizmos draw after them.
- Each view keeps only its own additions: its sky, its gizmos, its
  post-process settings, the level of detail of each draw and the batching of
  the draws into its instance lists.
- A view's instance lists are its `ViewInstances`
  (`render/view_instances.rs`): one list per mesh, with the instance and
  bone storage buffers and the group 1 bind group the passes draw it with.
  Two views that draw the same mesh keep their own instances. A view drops
  a mesh's buffers after a frame that drew none of its instances.
- The collection holds each skinned mesh's bone palettes for the frame
  (`DrawCollection::bone_palettes`), one set of `num_bones` transforms per
  instance, and each view uploads them into its bone buffer. The mesh asset
  holds neither instances nor palettes.

## Mesh buffers

The `Mesh` asset holds CPU geometry only. Vertex and index buffers are
`GpuMesh` values (`render/mesh_cache.rs`), and every mesh draws through one:

- The collection's `MeshCache` holds the buffers of the asset meshes it
  draws, by asset id. It builds a mesh's buffers on its first draw, and again
  when its vertex or index arrays are replaced, as a hot reload does. It
  drops a mesh's buffers after a frame that did not draw it. Views draw from
  the cache through the locked assets (`LockedAssetRenderState::mesh`).
- The static batches, water and terrain build a CPU `Mesh`, upload it as a
  `BuiltMesh` (a `GpuMesh` under an id of its own) and keep only that. The
  collection adds each one drawn in a frame to the cache under its id.
- The skybox renderer uploads the built-in cube once, and the gizmo renderer
  its wire circle and wire cube. Its line, point and icon meshes are recorded
  on the CPU every frame and uploaded again only when they changed.

## Levels of detail

A mesh can have simpler levels (`Mesh::lods`, which
[model import](../assets/model-import.md#levels-of-detail) fills). The
collection only marks the draws that have them. Each view picks the level of
each one before it batches its draws (`render/lod.rs`), so the Scene and Game
views can draw one object at different levels.

- **Size.** The level follows the share of the view's height that a sphere
  around the object covers, from its distance, its scale and the projection. The
  most detailed level draws from a quarter of the height up, the next from an
  eighth, and each further one from half the share of the one before. The last
  level draws at any smaller size. The parts of one mesh, one per material, share a sphere
  and change level together.
- **Every pass draws one level.** The level is part of the view's `DrawBatch`,
  which the shadow maps, G-buffer, forward, blended, object id, silhouette and
  motion vector passes all draw from. A shadow, a pick and the selection outline
  therefore match what the view shows. The size does not depend on where the
  camera looks, so a shadow keeps its level when its caster leaves the view.
- **Buffers.** The levels lie one after another in the mesh's vertex and index
  buffers, and a batch draws one level's range. Objects of one mesh at one level
  make one batch.
- **The switch is hard.** Nothing fades between two levels.
- **What keeps one level.** Foliage and skinned meshes always draw the most
  detailed level, and terrain, water and static batches have one.
- **What it costs.** A mesh with levels does not merge into static batches,
  so its objects are collected, measured and uploaded one by one every frame,
  and the view frustum does not cull them. Where the simpler levels save few
  triangles, as for a small mesh or a scene seen from close up, the same mesh
  without levels draws faster.

## Static batches

The collection keeps the scene's static mesh objects merged into one
world-space mesh per material, shadow casting and 32 m chunk of the XZ plane,
so the arena draws about a hundred batches instead of over a thousand
instances.

- **Who batches.** A mesh object batches when it is visible, its mesh is
  enabled and not `shadow_only`, its material uses `engine/shaders/mesh/pbr`
  and is not alpha blended,
  its mesh has one level of detail, no bones and no fourth UV channel, and
  neither it nor an ancestor has a non-fixed rigid body. The rest draw as instances.
- **Following the scene.** The collection follows the scene's
  `ChangeJournal` (every component write, reparent and departure in order,
  read from a cursor) instead of walking every object each frame. An object
  whose transform, visibility, mesh component or enabled state changes how it
  draws, that gets a non-fixed rigid body on itself or an ancestor, or that is
  deleted, leaves its batch, which merges again without it,
  and draws on its own from then on. A registry change re-resolves the
  members' assets and merges again a batch whose geometry was reloaded.
- **Object ids.** Each merged vertex carries its object's id in `uv3.x` for
  the object id and silhouette passes (the batch's instance has `object_id`
  `u32::MAX`), so
  picking and the selection outline see each object. Object ids therefore
  stay fixed while the collection draws the same scene.
- **Culling.** The camera passes skip a batch whose box lies outside the view
  frustum; shadow maps draw them all, culled per cascade as
  [Shadow Mapping](shadows.md#the-shadow-pass) describes.
- The player's renderer turns the object id pass off
  (`SceneRendererOptions::object_ids`).
