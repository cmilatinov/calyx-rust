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

`concept` compares only sizes before it starts, which takes no time. Run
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

## Stored stages

A finished image is kept in `stages/concept/<hash>/` in the Calyx Tools folder.
The hash covers the prompt, seed, size, the reference image's contents, the
tool's arguments and the hashes of its files, which `settings.json` there
lists. A later run with the same ones copies the image. Deleting `stages/` is
safe.

## Sharing the GPU

- One GPU job runs at a time. The lock is the file
  `C:\ProgramData\calyx_gen\calyx_gen-gpu.lock`, opened so that no other
  process can open it. The started generator holds it too, so killing
  `calyx_gen` does not let a second job start beside it.
- A job then waits until enough GPU memory is free, and names the programs
  using the GPU. The limits are `NEEDS_MIB` and `NEEDS_MIB_WITH_REFERENCE` in
  `image.rs`, measured on an RTX 2070.
- `calyx_gen` never closes another program. It starts no editor yet, so it
  stops none.

## Tests

`cargo test -p calyx_gen` needs no GPU, model or internet connection.
`tests/concept.rs` runs the command with a fake `ImageTool` and `GpuProbe`, and
`tests/doctor.rs` downloads from a web server it starts itself.
