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
`AssetFiles` (`assets/asset_files.rs`) picks the asset roots and their source,
and `AssetRegistry::new` opens over one:

- `AssetFiles::folders` reads the folders of the project and the engine. The
  editor and a player outside a package use it.
- `AssetFiles::of_package` reads a package's `.cxassets` file. `CALYX_ASSETS`
  replaces the project's part with a folder, and `CALYX_ENGINE_ASSETS` the
  engine's.


- An `Asset::from_file` never opens its path itself. It reads that file, and
  any file it refers to, such as a glTF's buffers and images or a shader's
  includes, through the source. A texture keeps the source to read its
  heightmap later.
- The source also lists an asset root's files and gives the ids a `.meta`
  holds.
- Where the source's `is_read_only` is true for a path, as for one in an
  archive, the registry writes no `.meta`, keeps no hot-reload dependencies,
  and refuses `persist` and `register_file` of a new file. It is asked per
  path, so a folder that replaces a part of an archive keeps its `.meta`
  files and hot reload.
- A path in an archive exists only in the registry. Code that reads a file
  below `AssetRegistry::root_path` or `asset_paths` reads it through the
  source. A path the project file names, such as the startup scene, goes
  through `AssetFiles::project_file`.
- The watcher, `.meta` writes and `.meta` sync work on folders directly, and so
  do `Asset::to_file` and the tools that write assets.

## `.cxassets` files

A `.cxassets` file holds the assets of a project and the engine for a packaged
game. `pack_assets` (`asset_registry/pack.rs`) writes one from the two asset
folders, as they are on disk. A registry over one writes no `.meta` and starts
no watcher. Assets created in memory work in it as in any other.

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

- Every file of a registered asset type is packed as it is, but for
  [skies](#packed-skies), and so is any other file one of them uses, such as a
  glTF's `.bin`. Nothing else is, so a `.pdn` beside a texture stays out.
- A used file that is missing or outside the asset folders is left out with a
  warning. A `.meta` that does not parse stops the packing.
- Packing imports every model and records the sub-assets the import made. An
  id of one could not be found before the model loads otherwise, since a
  `.meta` lists none until the model's first import. A model that fails to
  import is packed with a warning.
- Only the exact format number opens, and no format is converted. Raise
  `FORMAT` in `assets/archive.rs` when the layout, the index or what an entry's
  content means changes.
- Opening checks the header, the index and the file's length. Reading an entry
  checks its size and zstd checksum. Each error names the `.cxassets` file.
- In the registry, the files are below `<file>.cxassets/project` and
  `<file>.cxassets/engine`, two asset roots that exist only as names. As on
  disk, the case of a path matters except on Windows.

### Packed skies

A `.hdr` or `.exr` sky is packed as its pixels, rearranged so that zstd
compresses them better, which also makes them load faster
(`assets/packed_sky.rs`). They are exactly the pixels the image file gives.
`Texture::from_file` tells a packed sky from an image file by its first bytes,
so a folder that replaces a part of an archive still holds image files.

| Part | Holds |
| --- | --- |
| Header, 20 bytes | `CXPANORA`, then the width, the height and the bytes per pixel (`u32` each) |
| Pixels | The first byte of every pixel, row by row from the top left, then the second of every pixel and so on. Each is stored as its difference from the one before it, and the first of all as its difference from 0 |

| Bytes per pixel | A pixel is | Used when |
| --- | --- | --- |
| 4 | Red, green, blue and the exponent they share, as in an `.hdr` file | It holds every pixel exactly, as for every `.hdr` |
| 12 | Red, green and blue as `f32` | An `.exr` without transparent pixels |
| 16 | Red, green, blue and alpha as `f32` | Any other `.exr` |

- The image file is packed instead when it packs smaller, as an `.exr` of
  16-bit floats can. It then loads as it does from a folder.
- An `.hdr` or `.exr` is always a sky. It cannot be loaded as a texture, so
  none is packed as one, and the 8-bit textures are packed as they are.
- A sky that does not decode is packed as it is, with a warning.
- A sky wider than the project's
  [maximum sky size](../project/standalone-player.md#maximum-sky-size) is scaled
  down first.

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
