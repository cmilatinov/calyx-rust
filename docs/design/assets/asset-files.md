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
`FolderSource` reads the files on disk, and `ArchiveSource`
(`assets/archive.rs`) those in a [`.cxassets` file](#cxassets-files).

- An `Asset::from_file` never opens its path itself. It reads that file, and
  any file it refers to, such as a glTF's buffers and images or a shader's
  includes, through the source. A texture keeps the source to read its
  heightmap later.
- The source also lists an asset root's files and gives the ids a `.meta`
  holds.
- For a source whose `is_read_only` is true, the registry writes no `.meta`,
  keeps no hot-reload dependencies, and refuses `persist` and `register_file`
  of a new file.
- The watcher, `.meta` writes and `.meta` sync work on folders directly, and so
  do `Asset::to_file` and the tools that write assets.

## `.cxassets` files

A `.cxassets` file holds the assets of a project and the engine for a packaged
game. `AssetRegistry::write_archive` writes one from an open registry
(`asset_registry/pack.rs`), and `AssetRegistry::from_archive` opens a read-only
registry over one, with no `.meta` writes and no watcher. Assets created in
memory work in it as in any other.

The file has three parts. Numbers are little-endian.

| Part | Holds |
| --- | --- |
| Header, 20 bytes | `CXASSETS`, the format number (`u32`), and the packed size of the index (`u64`) |
| Index | A JSON list with one entry per file, as one zstd frame |
| Contents | Each file's content as a zstd frame of its own, in the index's order with nothing between them |

An index entry has these fields:

| Field | Holds |
| --- | --- |
| `root` | `Project` or `Engine`, the asset folder the file came from |
| `path` | The path below that folder, with `/` |
| `meta` | What the asset's `.meta` holds: the ids, names and types of it and its sub-assets. `null` for a file that is no asset |
| `uses` | The places in the index of the files loading it reads: a shader's includes, a glTF's external buffers and images |
| `packed_size`, `size` | The size of its content in the file, and unpacked |

- Every file of a registered asset type is packed as it is, and so is any
  other file one of them uses, such as a glTF's `.bin`. Nothing else is, so a
  `.pdn` beside a texture stays out.
- A used file that is missing or outside the asset folders is left out with a
  warning. A `.meta` that does not parse stops the packing.
- A model's sub-assets are in its `.meta` once it was imported from the
  folders, and only then can they be found by id before the model loads.
- Only the exact format number opens, and no format is converted. Raise
  `FORMAT` in `assets/archive.rs` when the layout, the index or what an entry's
  content means changes.
- Opening checks the header, the index and the file's length. Reading an entry
  checks its size and zstd checksum. Each error names the `.cxassets` file.
- In the registry, the files are below `<file>.cxassets/project` and
  `<file>.cxassets/engine`, two asset roots that exist only as names. As on
  disk, the case of a path matters except on Windows.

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
