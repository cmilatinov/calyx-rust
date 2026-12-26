# Asset Generator

`calyx_gen` makes concept images, textures and skies from words, with models
that run on the developer's own PC. It works for any Calyx project. Its
`--help` lists the options, and it runs as
`cargo run --release -p calyx_gen -- ...`.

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
size would make an image that is stored and recorded under the new hash.

To replace a model, change its catalog entry and the code that starts it.

## Asset files

Each asset is one TOML file in the project's `asset_sources` folder, which git
tracks. `sandbox/asset_sources/models/` belongs to `calyx_model_gen`, so use
another folder there.

```toml
# <project>/asset_sources/props/lantern.toml, for `concept`
description = "old brass oil lantern with a glass chimney"
seed = 11   # 1 when left out; each further image adds 1
images = 2  # 1 when left out
```

The output goes to `assets/calyx_gen/props/lantern/`. `calyx_gen` writes a
`.gitignore` to `assets/calyx_gen/`, so git ignores everything in it.
`record.json` there holds the model, prompt, seeds and license of the asset,
and the version and license of every tool that made it.

A packaged game holds every asset of its project, so it also holds
`concept-<n>.png` and `tiled.png`, unless the project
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

## Textures

```toml
# asset_sources/surfaces/brick.toml, for `texture`
description = "old red brick wall with light mortar"
material = "stone"
seed = 1       # 1 when left out
relief = -1.0  # 1 when left out
```

`texture` writes a 1024 x 1024 set that tiles, and `tiled.png`, which shows it
3 x 3 times to look for repeats. It takes about 25 s.

| File | Holds | Slot of `engine/shaders/mesh/pbr` |
| --- | --- | --- |
| `color.png` | Color without baked light | Base color |
| `normal.png` | Normals, +Y up the image | Normal |
| `orm.png` | Occlusion in R, roughness in G, metalness in B | Metallic-roughness and occlusion |
| `height.png` | Height, white is high, 16 bits | None |

- **Seams.** `sd-cli --circular` makes an image that tiles. The step across its
  edges was 1.0 times the step between other pixels, and 2.9 and 5.6 times
  without it, so nothing repairs seams afterwards.
- **Baked light.** Changes of brightness and tint over more than 8 % of the
  width are evened out, and over more than 2.5 % for bare metal and ice, whose
  images show reflections. Broad stains go with them.
- **Material.** An image shows no metalness, so `material` sets it, with the
  mean roughness and the depth. `Material` in `texture.rs` lists the kinds.
  Rust on `metal` is metal too.
- **Height is a guess.** Dark parts count as deep, so set a negative `relief`
  when they are the raised ones, such as bricks between light mortar. Dark
  cracks in those bricks then stand out as ridges.
- **Repeats.** A single stain or scratch shows in every tile. Try another seed
  or a plainer description. For bare metal, leave out scratches and wear, which
  come as one patch: "brushed stainless steel, straight fine vertical brushing
  lines, clean".

A material that uses these files directly does not repeat them, because Calyx
clamps an image file at its edges. A glTF model whose sampler repeats tiles
them.

## Skies

```toml
# asset_sources/skies/arctic.toml, for `sky`
description = "clear arctic sky with a low bright sun over a flat snowy plain"
seed = 1        # 1 when left out
horizon = 0.58  # found when left out
```

`sky` writes a 2048 x 1024 panorama as `sky.exr`, the
[skybox](../rendering/skies.md) for a sky light at intensity 1, and as
`panorama.png`. It takes about 70 s.

- **Wrap.** `sd-cli --circularx` makes the left and right edges meet.
- **Horizon.** The model puts it below the middle, and bends it when it sees
  only words. `sky` shows it a plain layout too, which keeps the horizon level.
  It then finds the horizon and stretches the image to bring it to the middle.
  When it finds a wrong one, set `horizon` to its row in the stored image, 0 at
  the top and 1 at the bottom.
- **Poles.** The last 20 degrees before each pole blur along the horizon, more
  so near the pole, where the model draws streaks.
- **Radiance.** The image looks like a finished photo, so `sky` applies the
  inverse of the engine's ACES tone mapping. The sky then shows in a game as in
  `panorama.png`, and its bright parts exceed 1. White stops at 6. An 8-bit
  image does not hold the real brightness, so this is an estimate.
- **Sun.** `directional_light` in `record.json` holds the values for a
  `ComponentDirectionalLight` and its rotation. The direction is that
  of the widest bright circle in the sky, and the color that of the glow around
  it. The sun gives 3 times the light that the sky puts on the ground,
  which is a choice. The disc in the EXR gives part of it, so the intensity is
  only the rest. A sky with no bright circle of at least 0.3 degrees radius gets
  no light. A white cloud can still pass for a sun, white haze can outshine a
  small sunset sun, and a sun within 20 degrees of the zenith blurs with the
  pole, so compare the direction with the panorama.

## Stored stages

A finished image is kept in `stages/<command>/<hash>/` in the Calyx Tools
folder. The hash covers the prompt, seed, size, edges, the reference image's
contents, the tool's arguments and the hashes of its files, which
`settings.json` there lists. A later run with the same ones copies the image
and makes the maps or the EXR from it again, in a few seconds. Deleting
`stages/` is safe.

## Sharing the GPU

- One GPU job runs at a time. The lock is the file
  `C:\ProgramData\calyx_gen\calyx_gen-gpu.lock`, opened so that no other
  process can open it. The started generator holds it too, so killing
  `calyx_gen` does not let a second job start beside it.
- A job then waits until enough GPU memory is free, and names the programs
  using the GPU. The limits are the `NEEDS_MIB` constants in `image.rs`,
  measured on an RTX 2070.
- `calyx_gen` never closes another program. It starts no editor yet, so it
  stops none.

## Tests

`cargo test -p calyx_gen` needs no GPU, model or internet connection.
`tests/concept.rs`, `tests/texture.rs` and `tests/sky.rs` run the commands with
a fake `ImageTool` and `GpuProbe`, and `tests/doctor.rs` downloads from a web
server it starts itself.
