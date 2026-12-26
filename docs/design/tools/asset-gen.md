# Asset Generator

`calyx_gen` makes game assets from words with models that run on the
developer's own PC. It works for any Calyx project. Its `--help` lists the
options, and it runs as `cargo run --release -p calyx_gen -- ...`.

Code: `crates/calyx_gen/src/`.

## Tools and licenses

`catalog.toml` pins every tool and model to its version, license, URL, size and
SHA-256. They are in `C:\Program Files\Calyx Tools`, outside the repository, so
that all worktrees share them. `--tools` names another folder.
Every run writes to the folder, and Windows protects `C:\Program Files`. On a
new PC, create it once as administrator and give your user write access to it.

`calyx_gen doctor` hashes the downloads and lists each tool with its state. It
then shows what is missing or damaged, and downloads it only when the answer is
`yes`. A download with another hash is deleted and refused. The zips stay in
`downloads/`, because `doctor` compares the unpacked files' sizes with them.

`concept` and `model` compare only sizes before it starts, which takes no time. Run
`doctor` after a catalog entry changes. Otherwise old weights of the same size
would make an image that is stored and recorded under the new hash.

To replace a model, change its catalog entry and the code that starts it.

## Asset files

Each asset is one TOML file in the project's `asset_sources` folder, which git
tracks. `sandbox/asset_sources/models/` belongs to `calyx_model_gen`, so use
another folder there.

```toml
# <project>/asset_sources/props/lantern.toml
description = "old brass oil lantern with a glass chimney"
seed = 11   # 1 when left out; each further image adds 1
images = 2  # 1 when left out

[model]             # only for a prop
size = 0.35         # its longest side in meters
triangles = 4000    # the most of the detailed level, 3000 when left out
texture = 1024      # width and height of each texture, 1024 when left out
lods = 3            # levels of detail, 1 when left out
collider = "box"    # or "hull", the convex hull, when left out
concept = 2         # which concept image to use, 1 when left out
seed = 1            # of the 3D generator, 1 when left out
```

The output goes to `assets/calyx_gen/props/lantern/`. `calyx_gen` writes a
`.gitignore` to `assets/calyx_gen/`, so git ignores everything in it.
`record.json` there holds the model, prompt, seeds and license of the asset,
and the version and license of every tool that made it.

A packaged game holds every asset of its project, so it also holds the concept
images, unless the project
[leaves its unused assets out](../project/standalone-player.md#unused-assets).

## Concepts

```sh
cargo run --release -p calyx_gen -- concept --project sandbox sandbox/asset_sources/props/lantern.toml
```

`concept` writes `concept-<n>.png`, each with one whole object on a light grey
background, made by FLUX.2 klein 4B in stable-diffusion.cpp. The description
follows the words "A single", so it needs no article. `-r <image>` gives the
model a reference image. The prompt does not mention it, and in the one run
tried, a photo-like crate changed a photo-like lantern little.

## Props

```sh
cargo run --release -p calyx_gen -- model --project sandbox sandbox/asset_sources/props/lantern.toml
cargo run --release -p calyx_gen -- import --project sandbox sandbox/asset_sources/props/lantern.toml
```

`model` needs a `[model]` table and the concept image, and refuses an image made
from another description or seed than the asset file has now. TRELLIS.2 in
trellis.cpp makes a dense object from the image, and `prop.py` turns that into
the prop in Blender, on the CPU. It writes three files to the asset's folder:

- `<name>_mesh.glb`, with color, normal, and roughness and metalness textures as
  PNG. The prop stands on its origin, and each level of detail has half the
  triangles of the one before. Compare frame profiles before using
  [levels of detail](../rendering/draw-collection.md#levels-of-detail), since
  such a mesh is left out of the static batches.
- `<name>_review.png`, the front, back, side and top. Look at it: the checks
  below find broken geometry, not an ugly or invented back.
- `model-record.json`, with the tools and licenses, the seed, the measurements,
  the rejected seeds and the record of the concept image.

`import` writes `<name>.cxprefab`, with the mesh and its collider, and the
`.meta` files. It starts no editor, and an open one notices the files. Run it
again after a change to `collider`, or after `model` when the collider is a box.
A scene or another prefab may refer to the prefab, the mesh or the material:
every id comes from the asset's name, so making the prop again keeps them.

### How the mesh is made

The generated object has open edges, walls that are single sheets, and hidden
inner faces, so simplifying it directly tears it.

1. Its surface is marked in a voxel grid with 320 cells along the longest side.
2. What the surface encloses is filled. Walls made thicker for a moment close
   holes of up to 8 cells.
3. The largest connected part becomes a mesh, is simplified to the triangle
   budget and moved back onto the generated surface.
4. The generated textures are baked onto it.

Parts thinner than a cell become about three cells thick before step 3 moves
them back, so a wire that nearly touches something merges with it. Glass becomes
an opaque, light surface.

### Rejected props

`Report::faults` in `mesh.rs` rejects a prop when more than 5% of the generated
surface is in loose parts, 2% of it is missing from the prop, 2% of the prop is
not in the generated object, or 1% of the prop has no color. It also rejects an
empty object, a flat one, and an open edge or too many triangles at any level.
`model` then uses the next seed and gives up after three. The prop of an earlier run stays.

## Modular pieces

```toml
# asset_sources/station/shell.toml, for `pieces`
grid = 2.0               # width of a wall in meters, 2 when left out
height = 2.6             # from the floor to the ceiling
thickness = 0.2          # of the walls, 0.2 when left out
door = [1.0, 2.1]        # width and height of the opening
window = [1.2, 1.0]
sill = 1.0               # from the floor to the window opening
repeats_per_meter = 0.5  # of every texture

[surfaces]               # names of texture sets
wall = "surfaces/panel"
trim = "surfaces/trim"   # boards along the walls, and frames
floor = "surfaces/linoleum"
ceiling = "surfaces/ceiling"
outside = "surfaces/cladding"
```

```sh
cargo run --release -p calyx_gen -- pieces --project sandbox sandbox/asset_sources/station/shell.toml
```

`pieces` builds the set with `pieces.py` in Blender in a few seconds, without an
AI model or the GPU. It writes the prefabs itself, so `import` is not needed:
`wall`, `door`, `window`, `inner_corner`, `outer_corner`, `floor` and `ceiling`.
A surface is the folder of a `texture` asset with `color.png`, `normal.png` and
`orm.png`. `record.json` holds the records of the textures.

### Building a room

- A room is made of square cells, `grid` meters wide. Every piece has its
  origin on the floor in the middle of a cell, so place it at a cell's middle
  and turn it by quarter turns.
- A `wall`, `door` or `window` stands on the cell's -Z side. Its inner face is on
  the cell's edge and its thickness is outside, so a room of 3 x 4 cells of 2 m
  measures 6 x 8 m inside.
- An `inner_corner` holds the walls on the -Z and the -X side of a corner cell.
- An `outer_corner` goes into the cell outside the room that sticks into it. Its
  walls are on that cell's +Z and +X side, and look out of it.
- Two corners cannot share a cell, so a room is at least 2 cells wide, and so is
  a part of a wall that sticks into it.
- Leave `floor` and `ceiling` unturned, so that their textures run on.
- Put a second floor `height` + 0.2 m higher. The floor and the ceiling are
  0.1 m thick, and the walls cover their edges.

### Why nothing leaks

- A piece is a list of boxes that `pieces.py` adds and cuts. It makes a face
  wherever a filled block touches an empty one, so every piece is a closed solid
  without overlapping faces.
- All walls are cut at the same heights and depths. Neighbours therefore have the
  same corners at their joint, and no corner lies on the middle of another edge.
- A cell has to hold whole repeats of a texture, or `pieces` refuses the file.
  The texture then runs on in the next piece.
- A floor or ceiling does not share the corners of the walls. The boards inside
  and the rim on the roof cover those joints. In a doorway there is no board, so
  the floor has the corners of the door's threshold.
- A high sun with a `light_size` puts faint light on the walls of a closed room,
  because of how [soft shadows](../rendering/shadows.md#soft-shadows) are
  filtered. Up to 1800 of 1.4 million pixels were brighter than 2 of 255 at 85
  degrees above the horizon. Hard shadows let none through.
- A new detail is one more box in `pieces.py`. The test compares the corners,
  surfaces and texture places where walls, floors or ceilings go on in the next
  cell, and checks the boards, the rim and the doorway.

### Collision and memory

- Each prefab has box colliders. A door has one on each side of the opening, one
  above and one below, so a character walks through. The bars of a window
  collide too. Boards and frames do not, so nothing gets caught on them.
- All pieces are in one GLB, `<name>_mesh.glb`, whose sampler repeats the
  textures. A set of textures is therefore in GPU memory once per set of pieces,
  and not once per piece: 10.7 MiB for each 1024 x 1024 image. It is also on disk
  twice, in the GLB and in the folder of the texture.
- A wall has about 1000 triangles and a corner 2200. Pieces have no levels of
  detail, so they merge into the
  [static batches](../rendering/draw-collection.md#static-batches).

## Stored stages

A finished image is kept in `stages/concept/<hash>/` in the Calyx Tools folder,
and a generated object in `stages/model/<hash>/`. The hash covers the prompt,
seed, size, the input image's contents, the tool's arguments and the hashes of
its files, which `settings.json` there lists. A later run with the same ones
uses the stored file. Deleting `stages/` is safe. The Blender step takes about a
minute and runs every time.

## Sharing the GPU

- One GPU job runs at a time. The lock is the file
  `C:\ProgramData\calyx_gen\calyx_gen-gpu.lock`, opened so that no other
  process can open it. The started generator holds it too, so killing
  `calyx_gen` does not let a second job start beside it.
- A job then waits until enough GPU memory is free, and names the programs
  using the GPU. The limits are `NEEDS_MIB` and `NEEDS_MIB_WITH_REFERENCE` in
  `image.rs` and `NEEDS_MIB` in `image_to_3d.rs`, measured on an RTX 2070. A 3D
  object waits for 3300 MiB and takes 2 to 5 minutes. How much it uses depends
  on the object: 1851 MiB for a lantern and 2951 MiB for a barrel.
- Blender does not use the GPU, and the lock is free while it works.
- `calyx_gen` never closes another program. It starts no editor, so it stops
  none.

## Tests

`cargo test -p calyx_gen` needs no GPU, model or internet connection.
`tests/concept.rs` runs the command with a fake `ImageTool` and `GpuProbe`, and
`tests/doctor.rs` downloads from a web server it starts itself.
`tests/model.rs` does the same for `model` and `import` with a fake `ImageTo3d`
and `MeshTool`. Its test of `prop.py` needs Blender and is ignored by default.
Run it with `cargo test -p calyx_gen --test model -- --ignored`.
`tests/pieces.rs` has the same two kinds of test for `pieces`.
