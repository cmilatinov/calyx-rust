# Project Assembly

A game project compiles to a dynamic library, the project assembly, that the
editor builds, loads and reloads. Its `plugin_main` registers the project's
types. The assembly statically links its own copy of `calyx_engine`, and that
one fact drives the rules below: engine types must match across the boundary,
and every engine `static` exists twice.

Cargo names the library file after the crate, so the editor looks for it by
`Project::assembly_lib_name`: the `[lib]` name in the project's `Cargo.toml`,
or else its package name, with hyphens turned into underscores. A project
named `lobster-tank` builds `lobster_tank.dll`, not `lobster-tank.dll`.

Code: `crates/calyx_editor/src/project_manager.rs` (`ProjectManager`) and
its modules `build.rs` (the cargo command and the build queue),
`shadow_copy.rs` and `loader.rs` (`LoadedAssembly`, type registration),
`crates/calyx_engine/src/registries.rs` (`Registries::reload_types`),
`crates/calyx_core/src/plugin.rs` (`register_plugin`, `PluginHandoff`),
`crates/calyx_core/src/reflect/type_registry.rs`
(`TypeRegistry::register_crate`, `next_pass`),
`crates/calyx_engine/src/scene/scene_manager.rs` (`suspend_scenes`,
`resume_scenes`), `crates/calyx_engine_feature_pins/`,
`crates/calyx_editor/src/entry.rs` (`run`, `run_from_args`) and
`crates/calyx_ctl/src/launch.rs` (which editor `launch` runs).

## One engine build on both sides

- Engine types cross the DLL boundary keyed by `TypeId`: Legion's component
  storages, reflection, resource and trait-metadata downcasts all compare
  `TypeId`s. A type crosses with its ordinary Rust layout, since both sides
  share the engine build.
- The DLL is built in a separate `cargo build --lib`, so engine's
  dependencies must resolve to the same features there as in the editor
  build, or the DLL gets another engine build with other `TypeId`s. The same
  holds for the crates whose types `calyx_engine` exports, `calyx_core`,
  `calyx_ui` and `calyx_ui_egui`.
- `calyx_core` holds the type registry, reflection and the plugin handoff.
  `calyx_engine` exports it under the paths games use, which is temporary; the
  [architecture overview](../../architecture/overview.md#workspace-crates) says
  what belongs in it. Two different builds of `calyx_engine` can link the same
  build of `calyx_core`, for example when only one has the `steam` feature. So
  a `TypeId` from `calyx_core` cannot show whether an assembly links the
  editor's engine. `calyx_engine` therefore submits the `TypeId` of one of its
  own types to `inventory` as an `EngineBuildId`. `register_crate` records the
  one linked into the assembly, and `register_plugin` compares it with the
  editor's.
- `crates/calyx_engine_feature_pins` pins the editor's features, and under
  `[build-dependencies]` the host-side features a `cargo test --workspace`
  adds, since the editor's tests load the sandbox assembly too. Its
  `Cargo.toml` explains each pin.
- A test build also enables engine's `test-support` feature, which changes
  engine's metadata hash. The editor's tests therefore build the sandbox
  assembly with `--features calyx_engine/test-support`, so it links the tests'
  engine build. The editor itself never enables that feature.
- A project that turns on engine's `steam` feature does so for its assembly
  and its editor package. [Steam](standalone-player.md#steam) has the
  manifests.
- The workspace's `[profile.dev.build-override]` keeps full debug info for
  build scripts and proc macros, so the two builds compile engine's proc
  macros the same way.
- The workspace's `[profile.dev.package.*]` tables optimize a few
  dependencies. Profiles belong to a workspace, so a project outside this one
  builds them without optimization, in both its editor and its assembly. It
  can copy the tables to get the faster physics.
- `crates/calyx_editor/tests/project_assembly_features.rs` fails when the
  features drift, for the editor's own build and for the test build, and the
  editor logs an error when it loads an assembly built against another
  engine.
- `crates/calyx_editor/tests/project_assembly_type_ids.rs` loads the sandbox
  assembly and downcasts its trait metadata and engine-typed fields in the
  editor, and builds the post-process pass it registers. It also builds the
  demos assembly with other engine features, so that it shares the test
  program's `calyx_core` but not its engine, and checks that it is reported.

## A project outside the workspace

Cargo's metadata hash for a path package includes the package's source path:
relative to the workspace root when the package is inside that root, and in
full when it is outside. A project outside this workspace, such as
`cmilatinov/catan` with `calyx_engine = { path = "../calyx-rust/crates/calyx_engine" }`,
is its own workspace root, and engine sits outside it. So the project's
assembly build hashes engine by its full path, while the editor built here
hashes it relative to this workspace. The two get different `-C metadata` and
different `TypeId`s even with the same checkout, toolchain, lockfile,
features and profile. The editor then logs that the assembly was built
against another engine (`PluginEngineBuild::Other`) and skips every project
component ("missing ReflectDefault metadata").

Such a project therefore runs the editor from its own workspace, so the editor
and the assembly are built in one workspace and share one engine artifact.
The project adds a workspace member package that depends on `calyx_editor`
and has exactly one binary:

```toml
# Cargo.toml
[workspace]
members = ["editor"]
```

```toml
# editor/Cargo.toml
[package]
name = "catan-editor"
version = "0.1.0"
edition = "2021"

[dependencies]
calyx_editor = { path = "../../calyx-rust/crates/calyx_editor" }
```

```rust
// editor/src/main.rs
fn main() -> std::process::ExitCode {
    calyx_editor::run_from_args()
}
```

`calyx_editor::run_from_args` reads the project directory from the first
argument; `calyx_editor::run(project_path)` opens a given one. The workspace's
own `calyx_editor` binary calls the same function.

The editor must be a real member. A `calyx_editor` dev-dependency on the
project's package does not work: Cargo's feature resolver panics on it.

`calyx_ctl launch --project <dir>` picks the editor with `cargo metadata` in
the project (`crates/calyx_ctl/src/launch.rs`):

- a project without a `Cargo.toml`, or whose workspace root is this
  workspace (`sandbox`, `demos`), runs `cargo run -p calyx_editor` here;
- any other project builds its editor package with `cargo build -p <package>`
  in the project's workspace root, adding the
  `profile.dev.build-override.debug=true` override the assembly build adds in
  the dev profile, then starts the binary from the project's target directory
  with this checkout as its working directory, so its logs and relative
  `scene load` paths behave as for the workspace editor. It puts the toolchain's library directory on the library
  search path, as `cargo run` would, since the binary links `std`
  dynamically, and the folder with Steam's DLL when the project has
  [Steam support](standalone-player.md#steam);
- a project with its own workspace and no editor package is refused with
  these instructions.

The editor builds the assembly into the target directory its own executable
sits in, so a project-built editor builds the assembly into the project's
target directory. Both builds then resolve engine in the same workspace with
the same features, which the feature pins keep equal.
`crates/calyx_editor/tests/project_editor_engine_build.rs` writes an external
project with an editor member, builds the editor binary and the assembly
there, and checks that both link the same `calyx_engine` artifact. The
project's editor binary carries no Windows icon resource; the window still
sets its icon at runtime.

## Engine assets

The engine's own assets (shaders, built-in materials, meshes, textures and
skyboxes) are in `assets/engine/` of calyx-rust, so their names start with
`engine/`, as in `engine/shaders/mesh/pbr`.

An asset registry has two roots: the project's `assets/` and the `assets/`
folder of calyx-rust. In a [package](standalone-player.md#package-folder) both
are parts of one `.cxassets` file. Elsewhere the editor and the standalone
player find the engine's root with
`calyx_engine::assets::engine_assets_directory`
(`crates/calyx_engine/src/assets/engine_assets.rs`), in this order:

1. `CALYX_ENGINE_ASSETS`, when set and not empty;
2. `assets/` of the checkout `calyx_engine` was compiled from, recorded at
   build time from its `CARGO_MANIFEST_DIR`: this checkout for a path
   dependency, or Cargo's checkout of the repository for a git dependency;
3. `assets/` in the working directory, for a binary whose build checkout is
   gone.

So a project's editor runs from any directory, for example
`cargo run -p catan-editor -- .` in the project. An editor that finds no engine
assets fails to start with `engine assets not found at <path>`.

## Statics

The DLL's own copy of `calyx_engine` and its dependencies also means its own
copy of every `static` and `thread_local!` in them. Code that reaches one from
the DLL sees the DLL's copy, not the editor's. The ones that matter:

- **Legion's entity counter** (`NEXT_ENTITY`): the DLL's starts over and would
  hand out entities the editor already did, so a `Scene` keeps a pointer to
  the allocator of the engine build that created it and spawns every object,
  from either side, with it.
- **The `log` logger**: `TypeRegistry::register_crate` installs the logger
  the editor recorded in the registry's `PluginHandoff` when
  `plugin::register_plugin` began the load, so DLL log records reach the
  editor's log.
- **The published type registries**: `Registries` reads them from a
  `SwappableSnapshot`, which keeps its state in itself and not in statics, so
  the DLL's code and the editor's read and replace the same pair.

**`parking_lot_core`'s queue of sleeping threads** (`HASHTABLE`) must exist only
once. `wgpu` locks the GPU device, which both sides use, with `parking_lot`. A
thread that sleeps in one copy of the queue is not woken when the other side
unlocks, and it sleeps forever. So `[patch.crates-io]` in the workspace's
`Cargo.toml` takes `parking_lot_core` from the branch `vendor/parking_lot_core`,
which adds `crate-type = ["rlib", "dylib"]` to an unchanged 0.9.12. With
`-Cprefer-dynamic` both sides then load one `parking_lot_core` library, as they
do `std`. A package is built without `-Cprefer-dynamic` and links it statically.

- Patches belong to a workspace. A project outside this one needs the same
  `[patch.crates-io]` lines and `-Cprefer-dynamic`; `cargo.template` has the lines.
- When `parking_lot` moves to a newer `parking_lot_core`, Cargo warns that the
  patch is unused. Add a commit with the new version to the branch, and name it
  in `Cargo.toml` and `cargo.template`.
- `crates/calyx_editor/tests/project_assembly_locks.rs` has threads of both sides
  use one device at the same time.
- On Linux the flags have no `-Cprefer-dynamic`, so each side still has its own copy
  and a thread can sleep forever (#928).
- Legion uses `parking_lot_core` 0.8.6, which still exists twice. No thread was
  seen to sleep forever there.

Safe as they are:

- the scene id counter (`SceneId`): the DLL's copy starts over, but the only
  scenes the particle simulation binds, the editor's play copy and the
  player's scene, are built by the editor or player's own engine build;
- Legion's `ID_CLONE_MAPPINGS` (only `World::clone_from`, which the engine
  never calls), `COMPONENT_VERSION` (only Legion's `maybe_changed` filter,
  unused; the scene's change set tracks writes) and `WORLD_ID_COUNTER` (keys
  Legion query caches, and the engine builds a fresh query per use);
- `warn_once` keys (a warning can show once per copy);
- `inventory` registrations (each copy collects its own, which is how
  `register_crate` finds only the DLL's types).

### Cached assets

The asset registry outlives the DLL, and so do the assets in it that project
code created with `AssetRegistry::create` or `create_or_update`. The cache keeps
each as an `AssetHandle<dyn Asset>`, whose function table belongs to the build
that erased its type. `AssetRegistry::cache_handle` therefore erases the type
with a function that the editor or player set when it registered the asset type.
The GPU objects inside a texture or mesh come from the host's device and have
the host's function tables.

An asset type that the host did not register has no such function, so project
code must not cache one.

An asset must not keep a `&'static str` that project code passes in either. A
string literal is part of the DLL and goes with it. A shader therefore keys its
pipelines on a `PipelineOptions` that owns the name of its entry point.

### Thread-locals

An engine `thread_local!` that project code can reach must not need drop. A
thread-local whose type needs drop registers a destructor the first time a
thread uses it. When the DLL's copy makes that first use, the destructor is
the DLL's code, and it goes into the destructor list of the shared `std`,
which outlives the DLL. The editor unloads the DLL on a reload and when it
drops `EditorApp` at shutdown. A thread that ends after that runs the
destructor in unmapped code and the process dies with `0xC0000005` in
`sandbox.dll_unloaded`. The editor's main thread always ends after the
shutdown unload.

A thread-local is safe when its value is a `Copy` type in a `Cell` with a
`const` initializer, because then it registers no destructor. Per-thread state
that owns memory goes in a `static` keyed by `ThreadId` instead:
`AssetLoadRecord` keeps its records in `LOAD_RECORDS`, a
`Mutex<HashMap<ThreadId, Vec<Uuid>>>`, for this reason.
`crates/calyx_editor/tests/project_assembly_type_ids.rs` loads an asset
through the sandbox assembly on a thread, unloads the assembly, then ends the
thread.

Thread-locals in the DLL's copy of third-party crates have the same problem,
and the engine cannot change them. Among those that need drop are
`parking_lot_core` 0.8.6's `THREAD_DATA` (used when a contended lock parks),
`crossbeam-epoch`'s `HANDLE`, `puffin`'s `THREAD_PROFILER` (used while
profiling scopes are on) and `tracing-core`'s `CURRENT_STATE`. Project code
on the main thread that reaches one of them still crashes the editor at exit.

## Reload

Reloading the project DLL after a rebuild unloads the previous one, and
everything its code backs must go first: Legion storages of project
components (their drop, clone and serialize code is the DLL's), the
`allocate_entity` pointer of a scene the DLL created, the DLL's type
registrations and the component binders made from them, and the
post-process passes each scene renderer built from the DLL's registered
factories, which the editor drops with
`SceneRenderer::clear_post_process_settings` and the next render builds
again.

So `ProjectManager` loads the new DLL, then, while the old one is still
loaded, has `SceneManager::suspend_scenes` snapshot and empty every scene it
reaches and calls `Registries::reload_types`. That builds a type registry of
the editor's own types (so types the new build removed are gone), registers
the new DLL's types into it through `plugin::register_plugin`, builds the
component registry from it and publishes the pair at once; it returns once
no reader holds the old pair, which it then drops, while the old DLL is still
loaded. `ProjectManager` then unloads the old DLL and rebuilds each scene
from its snapshot with `SceneManager::resume_scenes`. A reload:

- keeps the authoring scene with its unsaved edits, its file and dirty state,
  the selection, and the undo and redo history, which are all serialized;
- keeps each cached scene asset and the scene manager's default scene, even
  one the cache has evicted, rebuilt in place behind the same reference;
  prefabs are serialized data and stay as they are;
- rebuilds each cached post-process profile in place the same way, since its
  entries may be effects of the DLL;
- stops a running or paused simulation and drops its scene, as Stop does;
  Play starts a fresh one;
- commits pending inspector edits before the reload and takes the inspector's
  baselines again after it;
- drops components whose type the new build removed, or that no longer
  deserialize, from the rebuilt scenes, so saving afterwards writes the scene
  without them (`scene/dropped_components.rs` reports them in one warning);
- does not cover resources or asset types project code adds to the editor;
  the sandbox adds none.

## Loading on Linux

The editor loads the project DLL with `libloading`, which hands `dlopen` and
`dlsym` NUL-terminated strings (`sharedlib`, used before, passed unterminated
ones on Linux, so no assembly ever loaded there). Every load is of a fresh
shadow copy under its own folder, so on Linux `dlopen` returns a new handle
for each build, and dropping the previous one `dlclose`s and unmaps it: after
a reload only the new copy is mapped. Linux runs `calyx_editor`'s assembly
reload test like Windows does.
