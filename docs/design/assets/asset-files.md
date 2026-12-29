# Asset Files

An asset root holds files the `AssetRegistry` loads as assets, each beside a
`.meta` that owns its id. The registry watches the roots with `notify` and
reloads an asset when its file changes; `calyx_shader` dependencies decide
which shaders an included file reloads.

Code: `crates/calyx_scene/src/assets/asset_registry.rs`; `.meta` reads,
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
| Index | JSON, as one zstd frame: `files`, a list with one entry per file, and `left_out`, the id and name of every asset and sub-asset that was [left out](#which-assets-are-packed) |
| Contents | Each file's content as a zstd frame of its own, in the index's order with nothing between them |

An entry of `files` has these fields:

| Field | Holds |
| --- | --- |
| `root` | `Project` or `Engine`, the asset folder the file came from |
| `path` | The path below that folder, with `/` |
| `meta` | What the asset's `.meta` holds: the ids, names and types of it and its sub-assets, and whether a texture [repeats](#repeating-textures). `null` for a file that is no asset |
| `packed_size`, `size` | The size of its content in the file, and unpacked |

- Every file of a [packed asset](#which-assets-are-packed) is stored as it is,
  but for [skies](#packed-skies), and so is any other file one of them uses,
  such as a glTF's `.bin`. Nothing else is, so a `.pdn` beside a texture stays
  out.
- The [navigation mesh](../engine/navigation.md#baked-meshes) of each static
  surface in a packed scene is a file of its own, `<scene file>/<id>.navmesh`,
  with the id of the surface's object. No folder on disk has it. It holds
  `NavMesh::to_bytes`, and its `meta` is `null`.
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

### Which assets are packed

An asset is packed when one of these is true. Every other one is left out.

- It belongs to the project, unless the project
  [leaves its unused assets out](../project/standalone-player.md#unused-assets).
- The project file names it: the startup scene, the window icon, or an extra
  asset.
- Engine code loads it by name. `LOADED_BY_ENGINE`
  (`asset_registry/builtins.rs`) lists those: the whole `engine/shaders/`
  folder, the default meshes, textures and material, and the project's action
  map `input`.
- A packed asset uses it.

An asset uses:

- Every asset whose id is in its file, when that file is JSON, as every asset
  type of the engine's own is. `saved_ids` (`assets/saved_ids.rs`) finds the
  ids. The player and the editor's thumbnails use it too. The id of a sub-asset
  means its model.
- Every file that loading it reads: a shader's includes, a glTF's external
  buffers and images.

An asset that only code names, in the project's Rust code or in a text field of
a component, is not found this way.

When engine code starts to load another engine asset by name, add the name to
`LOADED_BY_ENGINE`. A test searches the engine's source for strings that start
with `engine/` and fails when a package would not hold what one names. It does
not see a name that is put together from parts.

Loading an asset that was left out, by id or by name, logs an error with its
name, once per asset. It works in a package whose engine part
`CALYX_ENGINE_ASSETS` replaces with a folder, since that has all of them.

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
| `.wav`, `.ogg`, `.flac`, `.mp3` | Audio clips, mono or stereo; an `.ogg` holds Vorbis |
| `.cxanimclip` | Animation clips |
| `.cxanim` | Animation graphs |
| `.cxmat` | Materials |
| `.cxpostfx` | Post-processing profiles, shared between post-process volumes |
| `.cxinput` | Action maps; a project's bindings are `input.cxinput` |
| `.meta` | Asset metadata (UUID, name, type, whether a texture [repeats](#repeating-textures)) |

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
- A `.meta` that lists sub-assets the model did not have gives them its ids
  when the model reloads, if the `.meta` was written first. When the model had
  one of that name before and lost it, its old id resolves to the new one.
  A sub-asset that is listed under another name keeps its id.

So tools can write an asset and its `.meta` in either order with the editor
open. Materials, scenes and prefabs reference an asset by the UUID in its
`.meta`, so a file moved with its `.meta` keeps its references.

## Repeating textures

An image file's texture clamps by default: outside the texture coordinates 0 to
1 it shows the pixels at its edge. A tiling texture has to repeat instead.
Select the image in the editor and set **Wrap** to Repeat in the inspector.

- The choice is written to the `main` part of the image's `.meta` at once, as
  `"repeat": true`. A `.meta` without it means clamp. A tool can write the
  field too, and an open editor takes the change over.
- It applies in both directions, to everything that samples the image with the
  texture's own sampler: every material that uses it, and particles. The UI
  always clamps.
- Set it on each image of a material, such as the normal texture as well as the
  base color.
- A texture inside a glTF or GLB model repeats as
  [the model says](model-import.md#gltf-materials), and a sky always wraps
  around. Neither has the setting.
- [Packing](#cxassets-files) keeps the choice.
