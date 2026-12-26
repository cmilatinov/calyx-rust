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

The other commands compare only sizes before they start, which takes no time.
Run `doctor` after a catalog entry changes. Otherwise old weights of the same
size would make something that is stored and recorded under the new hash.

Both sound tools run with libraries of another download, which `unpack_only`
names:

- openmoss takes minutes to decode a sound with its own `ggml-cuda.dll`.
- The `ggml-cpu.dll` of acestep.cpp crashes on a processor without AVX-512.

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

## Sounds

```toml
# asset_sources/station/snow_footstep.toml, for `sfx`
description = "Heavy boots walking slowly on dry crunchy snow, separate footsteps with a pause between them, close-up recording."
seconds = 10
variations = 4  # 1 when left out
seed = 1        # 1 when left out
```

```sh
cargo run --release -p calyx_gen -- sfx --project demos demos/asset_sources/station/snow_footstep.toml
```

`sfx` writes mono files, `sound-<n>.wav`, made by MOSS-SoundEffect v2.0. The
model always works on 30 s, so a short sound takes as long as a long one, about
5 minutes on an RTX 2070.

- **Variations** are separate sounds cut out of one generated sound, such as the
  steps of somebody walking. So describe the sound repeating, with pauses, and
  ask for enough seconds. Noises more than 20 dB quieter than the loudest sound
  do not count. Asked for a single step, the model made two and a half.
- **`loop = true`** makes a loop of about `seconds`, from 3 to 22.

## Music

```toml
# asset_sources/station/quiet_station.toml, for `music`
description = "calm lonely ambient music, sparse felt piano over soft synth pads"
seconds = 60
bpm = 70         # the model chooses when left out
key = "D major"  # the model chooses when left out
seed = 1         # 1 when left out
```

`music` writes an instrumental loop of about `seconds` to `music.wav`, in
stereo, made by ACE-Step 1.5. A loop of a minute takes about 30 s.

A language model plans the music first, and it may plan something else for the
same words and seed. So the plan is a stored stage of its own, `music-plan`, and
the music is made from the stored plan.

## How sounds are finished

`audio.rs` does this on every run, from the stored sound.

- **Silence** around a sound is cut off.
- **Loudness.** Every sound has -20 LUFS. Loops and music are measured as a
  whole, and other sounds at their loudest 0.4 s. A game sets volumes from there.
  Where a peak would pass -1 dB, all variations of the sound become quieter by
  the same amount, and `sfx` says so.
- **Clipping.** A generated sound whose waves are cut off at full volume is
  refused, because that cannot be repaired.
- **Loops.** Neither model makes them, so a longer sound is generated. The loop
  is the part whose start sounds most like what follows its end. Its length may
  differ from `seconds` by 15 %. The first 1.5 s fade over from what follows
  the end, so nothing jumps where it starts again.

`assets/calyx_gen/listen.html` plays every generated sound of the project with
its name and measurements. An agent cannot hear, so it can report what it
measured, and only a person can say whether a sound is good.

## Stored stages

A finished image, sound or 3D object is kept in `stages/<stage>/<hash>/` in
the Calyx Tools folder. The hash covers the prompt, seed, size or length, the reference image's
contents, the tool's arguments and the hashes of its files, which
`settings.json` there lists. A later run with the same ones uses it again.
Deleting `stages/` is safe for images and sound effects. Music may come out
different afterwards, because its plan is made anew. The Blender step of a prop
takes about a minute and runs every time.

## Sharing the GPU

- One GPU job runs at a time. The lock is the file
  `C:\ProgramData\calyx_gen\calyx_gen-gpu.lock`, opened so that no other
  process can open it. The started generator holds it too, so killing
  `calyx_gen` does not let a second job start beside it.
- A job then waits until enough GPU memory is free, and names the programs
  using the GPU. The limits are the `NEEDS_MIB` constants beside each tool,
  measured on an RTX 2070. A 3D object waits for 3300 MiB and takes 2 to 5
  minutes. How much it uses depends on the object: 1851 MiB for a lantern and
  2951 MiB for a barrel.
- Blender does not use the GPU, and the lock is free while it works.
- `calyx_gen` never closes another program. It starts no editor, so it stops
  none.
- The sound tools are web servers. `server.rs` starts one for a single job, on a
  free port that only this PC can reach, and stops it afterwards. Windows ends
  it when `calyx_gen` is killed, through a job object.

## Tests

`cargo test -p calyx_gen` needs no GPU, model or internet connection.
`tests/concept.rs` runs the command with a fake `ImageTool` and `GpuProbe`,
`tests/sounds.rs` runs `sfx` and `music` with fake tools that make tones, and
`tests/doctor.rs` downloads from a web server it starts itself.
`tests/model.rs` does the same for `model` and `import` with a fake `ImageTo3d`
and `MeshTool`. Its test of `prop.py` needs Blender and is ignored by default.
Run it with `cargo test -p calyx_gen --test model -- --ignored`.
