# Asset Files

An asset root holds files the `AssetRegistry` loads as assets, each beside a
`.meta` that owns its id. The registry watches the roots with `notify` and
reloads an asset when its file changes; `calyx_shader` dependencies decide
which shaders an included file reloads.

Code: `crates/calyx_engine/src/assets/asset_registry.rs`; `.meta` reads,
writes and sync are in `asset_registry/meta.rs` and the watcher in
`asset_registry/watcher.rs`.

## Where files are read from

The registry and every asset type read through one `AssetSource`
(`assets/asset_source.rs`), which `AssetRegistry::source` returns.
`FolderSource`, the files on disk, is the only one.

- An `Asset::from_file` never opens its path itself. It reads that file, and
  any file it refers to, such as a glTF's buffers and images or a shader's
  includes, through the source. A texture keeps the source to read its
  heightmap later.
- The source also lists an asset root's files and gives the ids a `.meta`
  holds.
- For a source whose `is_read_only` is true, the registry writes no `.meta` and
  keeps no hot-reload dependencies.
- The watcher, `.meta` writes and `.meta` sync work on folders directly, and so
  do `Asset::to_file` and the tools that write assets.

## File types

| Extension | Asset |
| --- | --- |
| `.wgsl` | Shaders (`render::Shader`) |
| `.png`, `.jpg`, `.jpeg`, `.webp` | Textures |
| `.obj` | Meshes |
| `.fbx`, `.gltf`, `.glb` | Models, imported as prefabs; see [Model Import](model-import.md) |
| `.cxprefab` | Prefabs |
| `.cxscene` | Scenes (JSON-serialized `SceneData`) |
| `.hdr`, `.exr` | Skyboxes |
| `.cxanimclip` | Animation clips |
| `.cxanim` | Animation graphs |
| `.cxmat` | Materials |
| `.cxpostfx` | Post-processing profiles, shared between post-process volumes |
| `.cxinput` | Action maps; a project's bindings are `input.cxinput` |
| `.meta` | Asset metadata (UUID, name, type) |

`project.toml` is the project configuration, read and written only through
`calyx_project::Project`; it is not an asset.

## `.meta` files

- Only a file whose extension is a registered asset type gets one; other files
  in an asset root are listed in the content browser but are not assets.
- A `.meta` on disk owns its asset's id: the editor never rewrites the id of
  one that exists.
- A file that appears while the editor runs waits half a second for its
  `.meta` before the editor generates one.
- A `.meta` another tool writes or changes later re-keys the asset under its
  id, with the old id resolving to the new one until the editor closes.

So tools can write an asset and its `.meta` in either order with the editor
open. Materials, scenes and prefabs reference an asset by the UUID in its
`.meta`, so a file moved with its `.meta` keeps its references.
