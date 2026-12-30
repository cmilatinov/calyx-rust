# Calyx Architecture

Calyx is a 3D game engine and editor written in Rust, built for a multiplayer
tank game. This is the module map: what each crate and module is for, the
seams that hold between them, and where each feature's design doc lives. The
detail is in the linked docs and the code's rustdoc.

## Layout rule

Modules are `foo.rs` plus an optional `foo/`, never `mod.rs`; tests always
live in `foo/tests.rs`, never inline and never in `*_tests.rs`.

Older modules still have `mod.rs` files, inline `mod tests` and `*_tests.rs`
files; new code follows the rule.

## Workspace crates

The crates live under `crates/`, each named with a `calyx_` prefix; the two
game projects, `sandbox` and `demos`, and the sandbox's authoring programs,
`sandbox_authoring`, sit at the repository root.

- **`calyx_core`** (library): the base of the engine: `reflect`, `math`,
  `utils`, `core`, `error`, `plugin` and `ext`. It
  builds and runs its tests without the engine: `cargo test -p calyx_core`.
  Code belongs in it when much of the engine uses it and it needs no other
  Calyx crate but `calyx_engine_derive`, and no egui, wgpu, Legion or physics
  engine outside tests.
- **`calyx_scene`** (library, depends on `calyx_core`): everything the
  renderer draws from and what else needs no renderer: assets, ECS components,
  scenes, physics, networking, audio, input and `test_support`, with the
  lower side of `render`: the render context, shaders, cameras, gizmos and the
  particle simulation. It never uses `calyx_render`.
- **`calyx_render`** (library, depends on `calyx_scene`): the scene renderer:
  the draw collection, the G-buffer, lighting, shadow and post-processing
  passes, and the editor's overlays. After an edit in it, its tests build
  without building the rest of the engine: `cargo test -p calyx_render`.
- **`calyx_engine`** (library, depends on `calyx_render` and `calyx_scene`):
  the engine as games and the editor use it. It holds `runtime`, with the
  standalone player, and `remote`, and exports the modules of the three crates
  below it under the paths they had there, such as `calyx_engine::math` and
  `calyx_engine::render`. Games and the macros use those paths. The exports are
  temporary. Each crate names itself `calyx_engine` (`extern crate self`), so
  the macros also work inside it. An item that is public only because another
  engine crate uses it is `#[doc(hidden)]` and not for games.
- **`calyx_engine_derive`** (proc-macro): `#[component]` (declares a
  component: its serde derives, reflection, type UUID, `Component` impl, hook
  registration and the hidden `ComponentStorage` impl), `#[derive(Reflect)]`,
  `#[derive(TypeUuid)]`, `#[derive(Resource)]`, `#[derive(PostProcessEffect)]`
  (bridges a component's `BlendEffect` to the reflected post-process effect
  trait), `#[reflect_trait]`, `impl_reflect_value!` and
  `impl_extern_type_uuid!`. The generated code names its engine-side
  dependencies (`legion`, `serde`, `serde_json`, `inventory` and the
  storage trait) through the hidden `calyx_engine::__private` module, so a
  crate that declares components needs none of them as a dependency.
- **`calyx_engine_feature_pins`** (library, no code): pins the features of
  engine's dependencies to what the editor resolves, so a project assembly
  links the same engine build; see
  [Project Assembly](../design/project/project-assembly.md).
- **`calyx_shader`** (library): the WGSL preprocessor, a pure source-to-source
  pass with no engine dependency (`//#include`, `//#param`, `//#binding`),
  returning a `SourceMap` and naming the file and line of every `ShaderError`.
  Its crate rustdoc documents the directive language; its tests run on the
  in-memory `MemoryLoader`.
- **`calyx_navigation`** (library, no engine dependency): navigation meshes.
  `NavMesh::generate` makes one from shapes with `rerecast`, a Rust port of
  Recast, and `NavMesh::find_path` finds a path with A* and a funnel. It knows
  nothing of scenes, colliders or assets, and no `glam` or `rerecast` type is
  in its interface. `calyx_scene`'s `navigation` module exports it.
- **`calyx_ui`** (library, no engine dependency): the runtime UI the HUD is
  built with: `Element` values (`element.rs`), a module per group of widgets,
  layout, lists that build only the rows in view (`list.rs`), splits (`split.rs`), drag and drop
  (`drag_drop.rs`), number and color fields (`number_field.rs`, `color_picker.rs`), comboboxes
  (`combobox.rs`, `option_list.rs`), styles, transitions (`transition.rs`), animations (`motion.rs`), themes (`theme.rs`), text,
  paint commands, `UiRuntime`, with a module per input concern under
  `runtime/`, the gamepad state it reads (`gamepad.rs`), and the `UiBackend`
  and `TextMeasurer` interfaces with a recording backend for tests. It knows
  nothing of egui, wgpu or a window. See
  [HUD / Runtime UI Architecture](../design/hud-ui/architecture.md#crates).
- **`calyx_ui_egui`** (library, depends on `calyx_ui` only): everything of the
  runtime UI that uses egui or wgpu: the egui backend (`backend.rs`), the fonts
  and text measuring (`backend/text.rs`), reading egui's pointer and keyboard,
  registering textures with egui's renderer (`textures.rs`), and `UiHost`
  (`host.rs`), which runs one UI without a scene. Its `ui_playground` and
  `hud_benchmark` examples show and time the library.
- **`calyx_editor`** (binary `editor`): the editor. The UI library draws its
  window; egui and eframe host it, paint it and draw the scene gizmo. Its
  modules are mapped below.
- **`calyx_remote_protocol`** (library): the newline-delimited JSON protocol
  between the remote control server (`calyx_engine::remote`) and its clients:
  request and response envelopes, every `Command`, and in `response` the data
  each command answers with. The engine links it, so it has no features: one
  that only some builds enable would split the engine build.
- **`calyx_ctl`** (binary): the command-line client of that protocol, which
  launches the editor or a project's player and drives it from scripts and
  agents; see
  [Agent Editor Loop](../process/agent-loop.md). `args.rs`
  declares the protocol's enums as command-line arguments, and each response
  is read as its command's type before it is printed. `profiler_compare.rs`
  compares two saved profiles without a host.
- **`calyx_project`** (library, no engine dependency): the project file,
  `project.toml` (`Project`: name, startup scene, executable name, maximum sky
  width, packaged assets, `RuntimeSettings` with the window, and inspector
  settings), the manifest of a packaged game (`package`), and new project
  scaffolding: `project.toml`, the `Cargo.toml`, project library and player
  binary from the templates in its `assets/`, and this repository's toolchain
  and Cargo configuration files.
  The engine and the editor both depend on it.
- **`calyx_unity_import`** (binary): imports a Unity Asset Store pack into a
  Calyx project; see [Unity Import](../design/tools/unity-import.md).
- **`calyx_model_gen`** (binary): generates the sandbox's low-poly clay models
  in headless Blender; see [Model Generator](../design/tools/model-gen.md).
- **`calyx_gen`** (binary): generates assets from words with models that run
  on the developer's PC, and approved props, people, textures, sound effects and music on
  Google Colab, for any project; see
  [Asset Generator](../design/tools/asset-gen.md).
- **`calyx_authoring`** (library): what `calyx_unity_import`,
  `calyx_model_gen` and `calyx_gen` share: version 5 ids, the headless Blender runner, which
  finds the newest installed Blender, the place of the Calyx Tools folder, the
  ordered JSON writer, and the asset type UUIDs, re-exported from the engine's
  `constants`. It adds no features
  to the engine's dependencies.
- **`calyx_icon_atlas`** (binary): packs SVG or PNG icons into one PNG atlas
  and JSON manifest; its `README.md` documents the options.
- **`sandbox`** (cdylib + rlib + binary `game`): the tank game project; see
  below.
- **`sandbox_authoring`** (examples only): the programs that write the
  sandbox's committed content: `knockout` (the scene, its ground, masks and
  the tank prefab). They are examples because they need the engine's
  `test-support` registries, which a binary's dependency would add to every
  `cargo build --workspace`.
- **`demos`** (cdylib + rlib + binary `demos_game`): a project of standalone
  demo scenes showing what the engine renders; its `README.md` lists them.

## `calyx_engine` modules

`core`, `error`, `math`, `plugin`, `reflect` and most of `utils` are in
`calyx_core`, `runtime` and `remote` in `calyx_engine`, `render` in
`calyx_scene` and `calyx_render`, and every other module in `calyx_scene`.

- **`assets`**: the `Asset` trait, the `AssetRegistry`
  (`assets/asset_registry.rs`: lookups by name, path and id) with its
  `cache` (loading, caching, eviction and hot reload), `meta` (every `.meta`
  read and write, and `.meta` sync), `pack` (choosing a package's assets and
  writing its `.cxassets` file), `watcher` (the file watcher and path rooting)
  and `builtins` (the default textures, meshes and default scene, and the list
  of what engine code loads by name) submodules, the `AssetSource` it reads its
  files from
  (`assets/asset_source.rs`), `AssetHandle<T>` (`assets/asset_handle.rs`: a
  loaded asset's shared handle with its asset id), `AssetRef<T>` saved id
  references, and the asset types Mesh, Texture, Material, Animation,
  AnimationGraph, Skybox, PostProcessProfile and AudioClip.
  `assets/import` turns FBX, OBJ, glTF and GLB into an imported scene,
  `assets/import/lods.rs` makes its `_LOD<n>` meshes the levels of one mesh,
  and `assets/import/prefab.rs` turns that scene into a prefab with its
  sub-assets. See
  [Asset Files](../design/assets/asset-files.md) and
  [Model Import](../design/assets/model-import.md).
- **`audio`**: `AudioManager`, the resource game code plays a `Sound`
  through, and `AudioOutput`, which the host owns and which plays them with
  Kira on the system's audio device or on a silent one. See
  [Audio](../design/engine/audio.md).
- **`component`**: the `Component` trait, the lifecycle hook traits
  (`ComponentStart`, `ComponentUpdate`, `ComponentReset`, `ComponentHud`,
  `ComponentGizmos`), their two contexts (`ComponentEventContext` for the
  hooks that change the scene, `ComponentReadContext` for HUD and gizmos),
  `HookTarget<T>`, `ComponentTypeRegistry` (one prototype per reflected
  component type for type-erased construction, binding and serialization, and
  each type's lifecycle hooks as reflected functions, built from the
  `TypeRegistry`), and the built-in components: transform, cameras, meshes,
  lights, physics bodies, animation, inverse kinematics (`ik/`), particles, foliage,
  grass and the post-process volumes and effects. `post_process_volume/`
  holds the global and local volumes and `PostProcessSettings`, their
  resolution into one view's effects; `post_process/` holds the effects and
  how each blends (`blend.rs`). See
  [Components](../design/scene/components.md).
- **`constants`**: the asset type UUIDs a `.meta` names, as constants for the
  authoring tools; a test holds each to its type's `TypeUuid`.
- **`context`**: `GameContext` (`Registries`, `SceneManager`, `Resources`,
  the particle simulation and the audio output), whose `update_scene`,
  `prepare_scene` and `update_audio` run a frame, and `HostCommand`.
- **`core`**: `Shared<T>` (`Arc<RwLock<T>>`, no id), `ReadOnlyShared<T>`,
  `WeakShared<T>`, `Time`, `SwappableSnapshot<T>`, a shared value that
  readers take as an `Arc` snapshot and a writer replaces whole, and the
  `Resource` trait with `ResourceMap`, resources keyed by type.
- **`error`**: the `BoxedError` and `DynError` aliases.
- **`ext`**: extension traits for nalgebra types, and `lerp` impls.
- **`input`**: `Input` over egui's input state and the connected gamepads, and
  `ActionMap`, named actions and axes over key, pointer and gamepad bindings.
  An action takes gamepad buttons; an axis sums its two digital bindings with
  any sticks, each with a dead zone, and button pairs. A project ships its bindings as the
  `input.cxinput` asset (`PROJECT_ACTION_MAP_NAME`), which
  `GameContext::new` and `HeadlessSceneRunner::from_scene` follow, hot reloads
  included; the default map, and a project without one, binds nothing.
  `GamepadReader` (`input/gamepad_reader.rs`) reads every connected pad with
  `gilrs` and merges them, since they all control the one local player. The
  player and the editor each own one and hand its `GamepadState` to
  `InputState::set_gamepad` every frame (`GamepadState` and the other plain
  gamepad types come from `calyx_ui`), and a project's DLL only ever sees
  that state. Gamepad bindings act only while the game holds input focus, as
  keys do, and the host's window is focused. A mouse button that is held when
  the window loses the focus is released (`release_buttons_without_focus`). The
  HUD takes some of the inputs while it uses them
  ([Gamepad](../design/hud-ui/runtime.md#gamepad)). A pad that disconnects releases
  what it held. Game code needs no egui: `Input` returns movement as
  `nalgebra_glm::Vec2`, and the pointer position and the game view's
  rectangle as `UiPoint` and `UiRect`. The module re-exports `Key`,
  `PointerButton` and `Modifiers`, the egui types that bindings hold.
- **`logging`**: `Log` and `DefaultLogger` (timestamped log files and an
  in-memory history, which the editor's console reads with
  `log_entries_from`), and `warn_once`.
- **`math`**: `Transform`, `Color`, the 8-bit sRGB colour with premultiplied
  alpha that components and assets store, `Curve` and `Gradient` (keys over
  time, evaluated on the CPU and, through `render`, the GPU), `ScalarValue` (a
  constant, a random value or a curve), Bezier and Catmull-Rom helpers, and `ik`,
  inverse kinematics on bare joints
  ([Animation](../design/scene/animation.md#inverse-kinematics)). The
  runtime UI's `UiColor` is not premultiplied.
- **`net`**: Renet client/server multiplayer with the server as the only
  relay, per-peer network id ranges, transform sync and join snapshots.
  `Network` holds the `NetworkObjectIndex` (`object_index.rs`), which finds
  an object by network id and reads the scene's change journal before each
  lookup to stay current, and `Network::owns` tells whether the local peer
  owns an object. `Network`'s fields are private to `net`: other modules
  host, connect and query through its methods. `replication.rs` holds the
  handlers that apply replication messages to the scene, each taking a
  named context struct. `game_message.rs` is the seam for a game's own
  messages: types implementing `NetMessage`, sent with `Network::send` along
  each value's `Relay`, which the server enforces, and read with
  `Network::receive::<M>()`, with connection `NetEvent`s from
  `Network::take_events`. A session runs over UDP or through a Steam lobby:
  `client.rs` and `server.rs` each hold an enum over the two transports, and
  `steam.rs` holds the Steam ones. `link.rs` watches each connection for the
  log. See [Networking](../design/net/networking.md).
- **`navigation`**: `ComponentNavMeshSurface`, which generates a navigation
  mesh from the scene's colliders with `calyx_navigation`, the meshes a scene
  holds (`Scene::nav_mesh`), and `ComponentNavMeshAgent`, which walks on them.
  It uses no renderer code but the gizmos. See
  [Navigation](../design/engine/navigation.md).
- **`physics`**: Rapier3D at a fixed 1/60 s step, collision groups, ray and
  shape queries, and the frame's collision and contact-force events. The
  scene holds the `PhysicsContext` (`Scene::physics`); each frame the
  context reads the scene's rigid bodies and colliders through the scene's
  typed queries, then updates its Rapier world. A collider's shape is a
  primitive (sphere, capsule, cuboid or cone), or the convex hull or the
  triangles of a mesh asset. Primitives remain the default for gameplay; the
  mesh shapes are for geometry primitives fit poorly. See
  [Physics](../design/engine/physics.md). A query takes a `PhysicsQuery`
  (collision groups, an excluded game object, a filter by game object) and
  returns the game object it hit, so a game needs no `rapier3d` dependency.
- **`plugin`**: the host side of loading a project assembly:
  `PluginMain`, `register_plugin`, and what a plugin load hands across the
  boundary in the `TypeRegistry` (`PluginHandoff`): the host's logger in,
  and the engine build the assembly registered through (`PluginEngineBuild`)
  out. See [Project Assembly](../design/project/project-assembly.md).
- **`profiler`**: the frame profiler: puffin CPU scopes (`profile_scope!`,
  `profile_function!`), GPU timings per pass (`GpuScope`), and a
  `ProfileReport` over recent frames with the slowest of them and with counters of
  their draws, GPU memory and scene objects; the module
  rustdoc states its rules, and `calyx_ctl profiler read` shows it
  ([Agent Editor Loop](../process/agent-loop.md#profiling)).
- **`reflect`**: the `Reflect` trait, `TypeInfo`, `TypeRegistry` (keyed by
  type UUID, downcasting by `TypeId`) and trait metadata. See
  [Reflection](../design/engine/reflection.md).
- **`registries`**: `Registries`, one cheap-to-clone value holding the
  render context, the `AssetRegistry` and the published `TypeRegistries`
  pair (the `TypeRegistry` and the `ComponentTypeRegistry` built from it).
  Scenes, assets, renderers and the editor all take it. Readers load the pair
  as a snapshot and hold it as a `RegistryHandle`;
  `Registries::reload_types` builds and publishes a new pair in one call.
- **`remote`**: remote control of a running host by `calyx_ctl`, enabled only
  when `CALYX_REMOTE_PORT` is set. `server.rs` owns the localhost TCP
  connections and the discovery file, `runtime.rs` the responses and the
  replies that wait on later frames (`RemoteRuntime`), `input.rs` compiles
  input scripts into the events of the coming frames, `scene.rs` reads
  objects and components, and `capture.rs` paints the HUD into a screenshot and
  writes the PNG. The host, the editor or the player, runs the
  commands and says where each coordinate space is on screen. See
  [Agent Editor Loop](../process/agent-loop.md).
- **`render`**: the wgpu renderer. `RenderContext` (eframe or headless),
  `SceneRenderer` with its deferred G-buffer path, the `DrawCollection`, the
  `Shader` asset and `AssetShaderLoader`, lights, shadows, particles,
  foliage, the post-processing chain (`postprocess/`: the chain, its
  target pool and its passes, the ink outline among them) and the editor
  overlays (grid, gizmos and the selection outline, composited after the
  chain; `overlay/` holds the compositor and the selection outline).
  `shader.rs` is the `Shader` asset; `shader/` holds naga reflection
  (`reflection.rs`, which needs no device), the pipeline caches
  (`pipelines.rs`) and bind groups by name (`bindings.rs`). SSAO
  (`ssao.rs`) sits beside the deferred lighting pass that consumes it.
  `motion_vectors.rs` writes a view's motion vectors on the frames whose
  post-processing chain reads them, as TAA (`postprocess/taa.rs`) does.
  `draw_collection.rs` is the only render code that reads the scene, apart
  from the gizmo overlay, the particle simulation step and the water cache it
  fills, which finds the meshes that stand in the water: it gathers the
  draws, lights, sky lights, grass field, particle emitters, post-process
  volumes and global illumination volume as plain values, and
  `draw_collection/` holds the static batches and the light gathering.
  Collecting also submits GPU work while the volume's light is incomplete:
  `global_illumination.rs` draws the fixed objects into the next light probes.
  `light_probes.rs` holds the probes themselves (`ProbeGrid`,
  `ProbeRenderer`). It does not depend on the scene renderer, so a game with
  its own renderer can draw its world into them. `draw_collection.rs` reads
  terrain through `terrain_cache.rs`, which
  meshes each terrain, and water through `water_cache.rs`, which builds each
  water's draw. `scene_renderer.rs` is the frame graph, the passes one view
  records each frame, and `view_instances.rs` holds the view's instance
  lists by mesh with their instance and bone buffers. `lod.rs` picks the level
  of detail a view draws an object with. `mesh_cache.rs` holds
  `GpuMesh`, a mesh's vertex and index buffers, and the collection's
  `MeshCache` of them: the `Mesh` asset holds CPU geometry only.
  `material_cache.rs` holds the view's material uniform buffers and bind
  groups by material: the `Material` asset holds only CPU data.
  `gizmo_renderer.rs` builds the gizmos' wire circle and wire cube itself.
  The scene renderer, the draw collection and the particle renderer take the
  white and black textures and the cube from the registry's built-ins.
  `scene_renderer/` holds its render targets
  (`targets.rs`), the `ObjectPicker` that shares the collection's object ids,
  adds the gizmo-only ones and runs the picking readbacks (`picking.rs`) and sky selection (`environment.rs`).
  `render_target.rs` is `RenderTarget`, the type of every texture the
  renderer draws into or holds an intermediate image in (scene targets,
  G-buffer, SSAO, bloom, depth of field, the post-process pool, the overlay
  compositor) and of the editor thumbnails; it alone carries an egui handle,
  so the UI can show it. `Texture` stays the asset type.
  `readback.rs` copies a render target back to the CPU (`TextureReadback`) and
  holds the half-float and sRGB helpers; `error.rs` holds
  `SceneRendererError`, the error every renderer and pass returns when an
  asset it draws with does not load. See the rendering docs below.
  The module is in two crates. In `calyx_scene` are
  `render_context.rs`, `shader.rs`, `shader_loader.rs`, `buffer.rs`,
  `bind_group_cache.rs`, `pipeline_options.rs`, `render_utils.rs`,
  `camera.rs`, `gizmos.rs`, `particle_simulation.rs`, `gpu_curve.rs`,
  `gpu_gradient.rs` and the tests' `test_kernel.rs`, with the folders beside
  them. Every other file is in `calyx_render`, whose `render` module also
  exports those of `calyx_scene`.
- **`resource`**: `Resources`, the runtime resources a frame updates the
  scene with. The built-ins are plain fields (`time`, `audio`, `network`, `input`,
  `physics_configuration`, `host_commands`, `steam`, and
  `waits_for_background_work`, which hosts without a window set so that runs
  repeat exactly); the resources a project or the host adds go in `extensions`, a
  `ResourceMap`. The trait and the map come from `core`.
- **`runtime`**: runtime setup shared by the player and the editor: the GPU
  device both open, window icons, per-frame bookkeeping, `HostCommand`, and
  `run_player`. `profile_view.rs` has `ProfileView`, the graph, times, counters,
  slowest frames and scope tree that the editor's Profiler panel and the player show.
  `counters.rs` counts what a frame's scene holds for the profiler.
  `headless.rs` holds what a player and an editor without a
  window share: `CALYX_HEADLESS`, the GPU, the view size and the time step.
  Under `player/`, `startup.rs` loads the game off the window's thread,
  `scene_assets.rs` loads a scene's assets before its first frame, `game.rs`
  runs one frame of the game and its HUD, `player/headless.rs` runs those
  frames without a window, `overlay.rs` draws the profile over the game and takes
  the pointer there, `switches.rs` holds the render scale, shadow and effect switches
  in that view, `profile_log.rs` writes the profiles that `CALYX_PROFILE` asks for,
  and `remote.rs` holds the commands the player
  supports, with screenshots in
  `remote/capture.rs`. See
  [Standalone Player](../design/project/standalone-player.md).
- **`scene`**: `Scene` (a `SceneId`, the ECS world, physics, and the scene
  graph, object store, transform cache, change journal and disabled-component
  map it delegates to), `SceneManager` for load, save and simulation, and
  `SceneView` (a read-only view of objects and hierarchy). Game code reads
  components through the scene's typed reads: `query::<(A, B)>()` yields
  each object holding every listed component, with them (`query.rs` holds
  `SceneQuery`, the component types a query reads), `has::<T>(object)` tells
  whether an object holds `T`, and `read_component` maps one component.
  The sandbox and the demos do not depend on `legion`. `Scene`'s fields
  are private to the scene module, and `GameObject` is an opaque handle:
  other modules, render, physics and net included, go through its methods.
  Engine code that keys its own state by entity, such as the draw
  collection and physics, gets the entity from `GameObject::entity`, which is hidden from the docs, and
  follows the scene through its change journal. `lifecycle.rs`
  holds the passes that run component hooks: prepare, start, update, the
  reset hook of a newly bound component, and the HUD build (`lifecycle/hud.rs`);
  `hook_targets.rs` beside it picks the objects each hook visits. `prefab.rs`
  holds the prefab asset and its creation, validation and instantiation with
  id remapping, and `prefab/link.rs` links instances to their prefab and
  updates them. `game_object_ref/remap.rs` deserializes component data with
  every `GameObjectRef` in it remapped. See
  [Component Enabled State](../design/scene/component-enabled-state.md) and
  [Prefab Links](../design/scene/prefab-links.md).
- **`steam`**: `Steam`, the connection to the Steam client that the player
  starts when the `steam` feature is on, with the friends who are online, their
  join requests, and invites with and without Steam's dialog. `steam/lobby.rs`
  leaves a lobby when nothing uses it. See
  [Steam](../design/project/standalone-player.md#steam).
- **`terrain`**: heightmap terrain as one feature module: the `Heightfield`
  read from a heightmap image (`heightfield.rs`), `ComponentTerrain` and its
  ground sampling (`component.rs`). See
  [Terrain](../design/rendering/terrain.md).
- **`test_support`**: headless helpers for engine and integration tests,
  such as `HeadlessSceneRunner`. It builds only for the tests of `calyx_scene`
  and with the `test-support` feature, which the dev-dependencies of
  `calyx_render`, the engine, the editor, the sandbox and the demos enable. The
  feature also builds the items that only the tests of `calyx_render` use. A test that loads a project assembly builds
  it with that feature too, so the assembly links the test's engine build.
  `TestAssets` opens the tracked asset folders read-only, without copying them.
  A test that changes files under them, opens them other than through
  `TestAssets::registries`, or uses the editor's thumbnail cache, which is kept
  by asset path, calls `copied()` for a temporary copy of its own. So does one
  that reloads an engine shader or counts its pipelines, because registries
  over the tracked folders share the loaded engine shaders. A test that only
  adds a file uses `with_file()` or `added_path()`, which copy nothing. One
  that changes the files of a project, but not the engine's, gives its own
  folder to `registries_for_project()`. That folder is the first root, as in
  the editor, so the thumbnail cache is the test's own too.
- **`ui`**: exports the UI library, `calyx_ui`, and its egui backend,
  `calyx_ui_egui`. What needs a scene is in `scene/lifecycle/hud.rs`:
  `SceneHud`, the owner of the scene's `UiHost`, and the texture assets its
  images paint. See
  [HUD / Runtime UI Architecture](../design/hud-ui/architecture.md#crates).
- **`utils`**: `TypeUuid`, `lib_file_name` (a library's platform file name) and
  other small utilities from `calyx_core`, and `ContextSeed`. That one stays in
  `calyx_scene` because that crate implements serde's `DeserializeSeed` for it,
  which Rust allows only in the crate that defines the type.
- **`water`**: river water as one feature module: the faceted surface and
  bank meshes (`mesh.rs`), the waterlines meshes cut and the footprints foam
  rings (`waterline.rs`), and `ComponentWater` and its gizmos
  (`component.rs`). See [Water](../design/rendering/water.md).

### Rendering docs

- [G-Buffer](../design/rendering/gbuffer.md): the geometry pass and deferred lighting.
- [Draw Collection and Static Batches](../design/rendering/draw-collection.md)
- [Lights](../design/rendering/lights.md): the light buffer and falloff.
- [Shadow Mapping](../design/rendering/shadows.md)
- [Global Illumination](../design/rendering/global-illumination.md): bounced light and its probes.
- [PBR Materials](../design/rendering/pbr-materials.md)
- [Shaders](../design/rendering/shaders.md): loading, compute, hot reload and the shader folder layout.
- [Post-Processing Architecture](../design/post-processing/architecture.md)
- [Particles](../design/rendering/particles.md), [Terrain](../design/rendering/terrain.md),
  [Water](../design/rendering/water.md), [Grass](../design/rendering/grass.md),
  [Foliage](../design/rendering/foliage.md)

## `calyx_editor` modules

- **`entry.rs`**: starts the editor for `main.rs` and for a project's own
  editor binary: reads the project directory argument, then builds the window
  and runs `EditorApp`, or with `CALYX_HEADLESS` set runs `headless.rs`.
- **`lib.rs`**: `EditorApp`: the window, the panels, the gamepads and the
  window title around the `EditorAppState` it runs.
  Besides `EditorApp`, its one public item is `test_support`, what the
  integration tests in `tests/` use.
- **`app_state.rs`**: `EditorAppState`, the editor without its window: the
  session, the view state, remote control, and the inspector and
  asset-opener registries, thumbnails and pinned components the panels draw
  with. It opens a project on any `RenderContext`, a headless one included,
  and runs the parts of a frame that need no window and no panels, in this
  order: `begin_frame` (a finished build, remote commands, the views),
  `update_game` and `end_frame` (deletes, the scene document, asset reloads,
  deferred remote replies). `EditorApp` draws its panels and prompts between
  them.
- **`headless.rs`**: the host without a window. It runs the
  `EditorAppState` for remote commands and gives it a frame only while a
  command waits for one. Each frame advances time by the fixed step, unless
  the game is paused, and shows the game and its HUD over the whole view, so
  scripted input reaches them. Screenshots and `pick` render their view when
  the command arrives, without a frame. `EditorSession::headless` marks such an
  editor where behavior differs: no recovery files, deletes that wait for no
  frame, input that always goes to the game, and refusals in place of prompts
  and of anything that opens on the desktop.
- **`session.rs`**: `EditorSession`, the editor's domain state: the game,
  the background executor, the authoring scene's document, the selection,
  prefab mode, the project path, the scene open waiting on the unsaved-scene
  prompt, the panel a command asked to bring to the front, whether the Game
  tab holds the cursor, the objects deletes queued for the end of the frame,
  whether the editor is headless, and the `ProjectManager`, which answers
  whether the project assembly is loaded. Scene commands, prefab mode, asset opening and the prefab instance
  update are operations on it.
- **`commands.rs`**: the scene operations both panels and remote control
  run: create, delete, reparent, show and hide objects, and add, remove,
  enable and disable a component. Each is one undo step under the label it
  owns, also for several objects at once. A delete queues
  its objects in the session, not the scene, whose prepare in the game
  update would remove them unrecorded, and `flush_deletes` removes them at
  the end of the frame and records the step then. A headless editor's delete
  command flushes at once. A reparent keeps the
  world transform and refuses a parent inside the object's subtree, a
  zero-scale parent and one that would shear the object.
- **`actions.rs`**: `EditorAction`, a plain value for everything a menu item,
  a shortcut, the command search or a button can ask the editor to do. It
  holds their labels, shortcuts and `unavailable_reason`, the one place that
  says whether an action can run and why not. `COMMANDS` lists the ones the
  search shows. A screen or a panel asks with `EditorAppState::request`.
- **`window.rs`** and **`window/`**: `EditorWindow`, what the UI library
  draws in the window, and the one place that runs an `EditorAction`, after
  the panels are drawn. Shortcuts do not act while a text field has the keys,
  the game holds the cursor, or a dialog or popover is open.
  - `top_bar.rs`: the open scene or prefab with its menu, play and stop, the
    running tasks, the frame rate, the Layout menu, the command search and the
    settings.
  - `prompts.rs`: the recovery, unsaved-prefab and unsaved-scene questions.
  - `settings.rs`: the [settings dialog](../design/project/standalone-player.md#the-settings-dialog).
    It edits a copy of the `Project`, which `Project::save_settings` writes
    back.
- **`ui.rs`** and **`ui/`**: how the editor hosts the UI library. A `Screen`
  builds elements from the editor's state and changes the state after they
  are drawn.
  - `WindowHost` draws one screen over the whole window, which can hold
    others. The views of the scene and the game take their input from egui and
    paint the gizmo and the HUD between the panels and the dialogs, popovers
    and tooltips. The lines between the panels take the pointer from the edges
    of the views. While a dialog or popover is open, the views get no pointer
    and no keys.
  - `theme.rs` holds the editor's colors, sizes and text styles. No screen
    sets its own.
- **`options.rs`**: `OptionsFile`, what the editor remembers on this PC, such
  as whether the game is muted, in `options.json` in the user's data folder.
  Its `WindowPlace` keeps the window's place and size there too, and gives
  them to eframe, which opens the window from its own `app.ron`.
- **`file_dialog.rs`**: the native file dialogs. They run beside the editor,
  one at a time: `EditorAppState::ask_for_file` opens one, and the window uses
  the file in the frame after the user chose it. Tests replace
  `EditorAppState::pick_file`.
- **`packaging.rs`**: `Packaging`, which saves the settings and the open
  scene or prefab, runs the packager on the background executor and keeps its
  progress and result while the settings are closed. Its module `zip_folder`
  writes the zip.
- **`view_state.rs`**: `EditorViewState`, how the editor shows the
  session: the Scene and Game view renderers and their shared draws, the
  editor camera, the viewport's display options, the rects and responses
  panels report each frame, the layouts of the dock, and the window title.
- **`panel/`**: the `Panel` trait, `PanelId`, the panel that a tab of the
  dock shows, and `Panels`, a struct with one field per panel: Objects,
  Scene, Game, Animator, Inspector, Assets, Console and Profiler (frame, CPU
  and GPU time of recent frames and the scope breakdown over a window). A
  panel has a `Screen` of the UI library, whose elements are part of the
  dock's, and can put buttons at the right end of its tab strip. Code brings a
  panel to the front with `EditorSession::focus_panel`, which the dock applies
  before the panels draw. A closed panel opens again.
  - `viewport.rs` and `game.rs`: a toolbar and the image of the view.
    `Panel::view` names the image's element, and `Panel::show_view` runs after
    the elements are painted. An egui response over the image takes the input
    for the camera, picking, the gizmo and the game, so the pointer of a drag
    from another panel never reaches them. Every key that changes the gizmo has
    a button in the Scene toolbar, whose tooltip names the key.
  - `animator.rs`: the graph of an animator beside its parameters.
    `graph_view.rs` draws the states and transitions and finds the transition
    at a place. `parameters.rs` has the column of parameters.
  - `scene_hierarchy.rs`: `ObjectTree`, the tree of objects, which searches,
    selects one or several, creates, deletes, hides and drags them. `rows.rs`
    collects the rows that are open, or those a search finds.
  - `content_browser.rs`: `AssetBrowser`, the folder tree and the files of the
    open folder as tiles with thumbnails. `listing.rs` keeps the listed
    folders and the last search until a file changes.
  - `terminal.rs`: `Console`, the log filtered by level and text. It keeps
    its own 1,000 lines, and more while the user reads older ones.
  - `profiler.rs`: `Profiler`, the engine's `ProfileView` under the controls that
    switch recording and set how many frames count.
  - `inspector.rs`: `PanelInspector`, the components of the selected object, or
    the fields of the selected asset, animation state or transition. The head
    of an object edits its `ComponentID`, which has no section: a box that
    shows and hides the object, its name, and a button that copies its id.
    `add_component.rs` is the list of components to add.
- **`dock/`**: how the panels share the window. `dock.rs` has the
  `Dock`, a tree of splits with groups of tabs at its ends, and the rules
  every change keeps: a panel is in it at most once, no group is empty, no
  split holds one of the same direction, and the last panel stays open.
  `dock/view.rs` builds its elements and turns clicks and drags into changes.
  `dock/layouts.rs` has `Layouts`, the dock in use, the built-in layouts
  and those the user saved. The view state holds it, and `layouts.json` in the
  user's data folder keeps it between runs of any project. An editor writes
  its dock there when its layouts changed, and only its own saves, renames and
  deletes go into the list of saved layouts, so several open editors keep each
  other's. A layout loads without the panels it names that the editor
  does not have. `dock/menu.rs` is the Layout menu in the top bar.
- **`reflect_ui/`**: the reflection-driven UI the Inspector panel and the
  asset panels draw with. `InspectorRegistry` holds the type inspectors
  (bool, number, string, color, transform, vector, curve, scalar value,
  gradient, asset and game object references, collider, rigid body, UUID,
  blend mode, local volume shape, particle spawn shape) and the asset
  inspectors (Material, Shader, Prefab, Scene, AnimationGraph, ActionMap,
  AudioClip, Texture, PostProcessProfile);
  `instantiate_reflected` builds it and the `AssetOpenerRegistry` from the
  type registry. Type inspectors are part of a screen of the UI library: they
  show a value with the fields of `InspectorUi` and get an
  `InspectorContext`; see
  [Reflection](../design/engine/reflection.md#inspectors). Asset inspectors
  use the same fields and get an `AssetInspectorContext`, which carries the
  game, the inspector registry and the audio clip to play. Also here:
  the component inspector, the curve and gradient editors, the edit tracker
  and the pinned component order. The edit tracker, `InspectorEditTracker`,
  keeps a serialized baseline of each shown component and records a value
  edit as a diff against it, so idle frames serialize nothing.
- **`thumbnail/`**: the `ThumbnailService`, which renders asset thumbnails
  in the background and caches them on disk, and the `ThumbnailHandle`
  panels and inspectors request them through. Its worker also finds out which
  version of its source an asset has, which reads every file the asset
  references, so drawing a thumbnail reads no file.
- **`asset_open/`**: the one dispatch every asset open goes through
  (double-click, Enter, the context menu's Open, `calyx_ctl asset open`):
  `AssetOpener`s registered by asset type, each opening into the
  `EditorSession`, and what waits on the unsaved-scene prompt.
- **`remote/`**: the editor's remote control commands, answered through
  `calyx_engine::remote`; see [Agent Editor Loop](../process/agent-loop.md).
  `runtime.rs` holds `EditorRemote`: the engine's `RemoteRuntime`, the panel
  rects and the replies only editor commands wait on (window screenshots
  and packages). `handlers.rs` runs the frame hooks and routes each
  command to one domain module under `handlers/`, whose handlers are methods
  of `EditorAppState`: `simulation`, `scene`, `object`, `component`, `asset`,
  `capture`, `input` and `package`. Their scene edits go through
  `commands.rs`, except instantiating a prefab and creating a
  post-processing profile, which open a `SceneEdit` around the function the
  panels call. A delete's reply waits for the end-of-frame flush.
- **`scene_document.rs`**, **`scene_edit.rs`**, **`scene_history.rs`**,
  **`scene_file.rs`**, **`scene_autosave.rs`**: the authoring scene's
  document: undo history, dirty state, file identity, saving and recovery
  autosave, written through `SceneEdit` and the inspector's edit tracker.
- **`prefab_mode/`**: editing a `.cxprefab` as the authoring scene; see
  [Prefab Mode](../design/editor/prefab-mode.md).
- **`prefab_instances.rs`**: instantiating linked prefabs and the Update
  Prefab Instances action; see [Prefab Links](../design/scene/prefab-links.md).
- **`project_manager.rs`**: `ProjectManager`, owned by the session: holds
  the open `Project`, shared with the inspector's pinned components, starts
  the simulation, and loads the project DLL. Its modules do the
  assembly work: `build` runs cargo on the background executor and queues
  finished builds for the UI thread, `shadow_copy` copies each build to a
  folder of its own and removes stale copies, and `loader` loads a copy and
  registers its types. See
  [Project Assembly](../design/project/project-assembly.md).
- **`packager.rs`**: `package_project`, which builds a project's player and
  puts it in a folder with its packed assets, to run on another PC. Its
  modules are `player_build`, which finds the player binary and runs cargo, and
  `icon`, which writes the executable's icon resource. It is a plain
  function that the dialog and remote control call on the background
  executor; see
  [Making a package](../design/project/standalone-player.md#making-a-package).
- **`camera.rs`**: `EditorCamera` (orbit and fly) with its own `ActionMap`,
  and `CameraLike`, the per-frame update the viewport drives it through.
  The scene view never reads the project map, and the Game tab reads only the
  project map.
- **`selection.rs`**: the selection: one or several game objects, an asset, or
  a part of an animation graph. The first of several is the main one, which
  the inspector, the gizmo and the outline show. Deleting, hiding and dragging
  in the object tree act on all of them.
- **`background.rs`**: `Background`, the editor's thread-pool task executor,
  which runs assembly builds, recovery autosaves, material creation and
  packaging, and counts the running tasks for the top bar.
- **`icons.rs`**, **`task_id.rs`**: embedded icons, and the ids and messages
  of background tasks.

## Game projects

A project is a crate whose library builds as a `cdylib` with a `plugin_main`
entry point that registers its types and post-process passes, and as an
`rlib` for its standalone player binary.

- **`sandbox`**: the tank game: `arena`, `tank` (the tank controller, which
  composes `hull`, `turret` and `tank_camera`), `tank_input` (the input value
  the hull, turret and gun act on), `remote_input` (the host's check of its
  clients' inputs), `match_snapshot` (what it sends them of the match),
  `prediction` (a client's own tank ahead of the host), `combat_events` (the
  shots and hits the host tells of),
  `health`, `projectile`
  (rounds, damage and targets), `sentry`, `session` (hosting, joining and
  other players' tanks), `sandbox_message` (the kills the host sends its
  clients), `spawn`, `combat`, `combat_vfx` and `combat_sounds`,
  `match_rules`, `game_state`, `match_sounds` and `restart`, `vision` (what a side sees, its
  lines of sight, the fog of war effect with its pass, and the ground-plane
  helpers), `brush`, `spin` (things that turn on their own),
  `track_marks`, `drive_surface` (`ComponentDriveSurface`),
  `collision` (its collision groups and static obstacles),
  `player_volumes` (the file with the player's volumes) and the `hud`.
  `poise` is the knockout prototype, the only scene there is. The first
  arena was removed, so the menu, the lobby, the sessions and the first HUD
  run only in the tests' match scene (`sandbox/tests/match_scene/`) for now.
  `sandbox_authoring` holds the knockout scene's builder. See
  [Sandbox Gameplay](../design/sandbox/gameplay.md) and
  [Tank Game Visual Direction](../design/art/tank-game-direction.md).
- **`demos`**: demo scenes, with the terrain demo's rover and the walker
  of the inverse kinematics demo as its only code.

## Seams

The interfaces that hold between modules. Extend through them.

- **`Asset`** (`assets/asset.rs`): a type the registry loads by file
  extension, reloads in place and hands out as `AssetRef<T>`.
- **`AssetSource`** (`assets/asset_source.rs`): lists, resolves and opens the
  files of the asset roots, and gives the id and name of each asset. The
  registry holds one, and an `Asset` reads its file and any file it refers to
  through `AssetRegistry::source`. `FolderSource` reads folders on disk, and
  `ArchiveSource` (`assets/archive.rs`) a read-only `.cxassets` file.
  `AssetFiles` (`assets/asset_files.rs`) picks the roots and the source a
  registry opens over.
- **`ContextSeed`** (`utils/deserialize_context.rs`): a serde
  `DeserializeSeed` that carries a context through deserialization, so asset
  references resolve as a scene or asset loads. Component data does not go
  through it: components derive plain `Deserialize`, and prefab
  instantiation remaps their object ids with `scene::deserialize_remapped`.
- **`HookTarget<T>` and the hook traits** (`component/component.rs`): a hook
  reads and writes its own component through the scene, with no copy; see
  [Components](../design/scene/components.md#hooks).
- **`ShaderLoader`** (`calyx_shader`): resolves and reads a shader's files for
  the preprocessor; `AssetShaderLoader` reads the registry's
  `AssetSource` and `MemoryLoader` serves tests.
- **`DrawCollection`** (`render/draw_collection.rs`): what one scene draws in
  a frame, collected once and shared by every view of it.
- **`ComponentGrassField::benders`** (`component/grass.rs`): what game code
  hands the grass each frame, `GrassBender`s with a position, a bend radius
  and a fade radius. The engine only draws them; the game decides what bends
  and fades the grass (the sandbox's `brush`).
- **`PostProcessPass`** (`render/postprocess/pass.rs`): one full-screen pass
  of the chain: its stage, the scene inputs it reads, whether it runs, and
  how it prepares and records. Project code adds its own passes to every
  scene renderer's chain with
  `PostProcessPassRegistration::register_post_process_pass` from
  `plugin_main`; the sandbox adds fog of war this way.
- **`BlendEffect`** (`component/post_process/blend.rs`): how an effect component
  blends field by field when a local volume applies over the settings below,
  and its neutral value to fade in from. Project effects implement it too,
  as the sandbox's `ComponentFogOfWar` does.
- **`UiBackend`** and **`TextMeasurer`** (`calyx_ui`): the backend the runtime
  UI paints through, and what measures its text. `calyx_ui_egui` implements
  both with the same fonts.
- **`UiHost`** (`calyx_ui_egui`): runs and paints one UI for an owner that gives
  it the elements, the input and the textures of the images. `SceneHud` is one.
- **`HostCommand`** (`context/host_command.rs`): the one channel from game
  code to its host (`Quit` and `Fullscreen`). A hook pushes a command into the
  `HostCommands` resource (`Resources::host_commands`), and
  `GameContext::update_scene` returns the frame's commands, in order and once
  each. The editor's `update_game` and the player match on every command
  without a catch-all, so a new variant has to be handled by each host:
  `Quit` stops play in the editor and closes the player's window, and
  `Fullscreen` is for the player's window alone.
- **`Project`** (`calyx_project`): the one owner of the `project.toml`
  schema. Only `calyx_project` parses and writes the file; the player reads
  its startup scene and window through `Project::load`, and the editor's
  `ProjectManager` holds the one loaded `Project` that the inspector's pinned
  components read and edit and the settings dialog saves into. A new project setting is a field on `Project`,
  never a second parser. In the editor the launch path is stored once, on
  `EditorSession`; remote control and the autosave read it there.
- **`plugin_main` and `TypeRegistry::register_crate`**: the project boundary.
  A project's exported `plugin_main` calls `register_crate` with its crate
  name, which runs only that crate's `inventory` registrations. The host runs
  it through `plugin::register_plugin` inside `Registries::reload_types`, so
  the type and component registries change together. `plugin_main` also
  registers the project's post-process passes
  (`register_post_process_pass`), which reload with its types. The registry
  keeps them in `project_registrations` without knowing their type.
- **`SceneEdit`** (`calyx_editor/src/scene_edit.rs`): the editor's write
  transaction on the authoring scene. It captures the scene at its first
  write, commits everything written as one undo step, and records nothing
  while a simulation copy of the scene exists. An operation that panels and
  remote control share is a function in `commands.rs`, which opens the
  `SceneEdit` and names its undo step; neither caller edits the scene for
  it. The inspector's value edits are the one other recorded write: the
  edit tracker records them from its baselines, since a widget writes the
  component in place before anything could capture it. A write that skips
  the history on purpose, such as the animator panel's runtime parameter
  values or a rolled-back gizmo drag, goes through `write_untracked` in the
  same file.
- **`Panel`**, **`AssetOpener`**, **`TypeInspector`** and **`AssetInspector`**
  (`calyx_editor`): the editor's extension points for panels, opening an
  asset type, and inspecting a value or asset type.

## Conventions

- Shared ownership is `Shared<T>`, which carries no id. A loaded asset is held
  as `AssetHandle<T>`, a shared handle with its asset id. `*Ref` names only
  saved id references: `AssetRef<T>` and `GameObjectRef`.
- Components are Legion components with a reflected, type-erased side; the
  editor's inspectors are generated from `Reflect` and `TypeInfo`.
- Hot reload: the file watcher reloads assets in the `AssetRegistry`, and
  `calyx_shader` dependencies decide which shaders an included file reloads.
- Scenes are `.cxscene` files, JSON-serialized `SceneData`.

## Build notes

- Windows and Linux link with `-Cprefer-dynamic` (`.cargo/config.toml`), so the
  editor and the project DLL share one `std` and one `parking_lot_core`
  ([Statics](../design/project/project-assembly.md#statics)). A binary started
  without `cargo run` or `calyx_ctl launch` needs both libraries on the library
  search path.
- Windows links with `rust-lld.exe` for fast iteration; Linux passes
  `-Clink-arg=-Wl,--undefined-version` for shared library compatibility.
- Linux builds need the development files of libudev and ALSA (`libudev-dev`
  and `libasound2-dev` on Debian and Ubuntu) and `pkg-config`, which gamepad
  support and audio link with.
- The pinned nightly and the sccache workaround are in
  [Toolchain](../process/toolchain.md).
- The project DLL links its own engine copy, so engine features must resolve
  the same in the DLL's build as in the editor's; the pins, the statics that
  exist twice and the reload sequence are in
  [Project Assembly](../design/project/project-assembly.md).
- `[profile.dev.build-override]` keeps full debug info for build scripts and
  proc macros, so both builds compile engine's proc macros alike.
- The `release-with-debug` profile is for profiling.
- Under WSL, a test or editor process that created a wgpu instance can die
  with SIGSEGV as it exits, whether or not it loaded a project DLL. The crash
  is on a thread of NVIDIA's WSL D3D12 driver (`libnvwgf2umx.so`), which
  Mesa's default Gallium driver there, `d3d12`, runs on for the GLES backend.
  `GALLIUM_DRIVER=llvmpipe` avoids it. Native Linux and CI are not affected.
