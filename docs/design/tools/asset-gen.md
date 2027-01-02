# Asset Generator

`calyx_gen` makes concept images, props, people, animation clips, textures and skies from
words, with models that run on the developer's own PC. A
[queue](#making-approved-assets-on-google-colab) makes props, people, textures, skies, sound
effects and music with larger models on Google Colab. It works for any Calyx project.
Its `--help` lists the options, and it runs as
`cargo run --release -p calyx_gen -- ...`.

Code: `crates/calyx_gen/src/`.

The `/vibe` skill in Claude Code makes a whole room with it from one sentence.
Its instructions are in `.claude/skills/vibe/`, and those of its agents in
`.claude/agents/vibe-*.md`. The agents read this file for the commands. The `/model`
skill makes [one clean model by hand](#modelled-by-hand).

## Tools and licenses

`catalog.toml` pins every tool and model to its version, license, URL, size and
SHA-256. They are in the Calyx Tools folder, outside the repository, so that all
worktrees share them. `--tools` names another folder.

- **On Windows** it is `C:\Program Files\Calyx Tools`. Every run writes to it, and
  Windows protects `C:\Program Files`. On a new PC, create it once as
  administrator and give your user write access to it.
- **On Linux** it is `~/.local/share/calyx-tools`, or `calyx-tools` in
  `$XDG_DATA_HOME`. See [Linux](#linux).

`calyx_gen doctor` hashes the downloads and lists each tool with its state. It
then shows what is missing or damaged, and downloads it only when the answer is
`yes`. A download with another hash is deleted and refused. The zips stay in
`downloads/`, because `doctor` compares the unpacked files' sizes with them.

A tool with `only_for` in the catalog is needed by few assets. `doctor` lists it, and
installs it only with `--all`. Now those are [Pixal3D](#pixal3d), with 11 GB, and
[FLUX.3](#flux3), with 6 GB.

The other commands compare only sizes before they start, which takes no time.
Run `doctor` after a catalog entry changes. Otherwise old weights of the same
size would make something that is stored and recorded under the new hash.

Both sound tools run with libraries of another download, which `unpack_only`
names:

- openmoss takes minutes to decode a sound with its own `ggml-cuda.dll`.
- The `ggml-cpu.dll` of acestep.cpp crashes on a processor without AVX-512.

kimodo.cpp has no releases for Windows, so `doctor` compiles it with the `[tool.build]`
script of its catalog entry. That needs Visual Studio 2022 with "Desktop development
with C++" and takes about a minute. A changed script compiles it again.

Three model licenses are not open source, but allow commercial games: DINOv3's, NVIDIA's for
Kimodo, and Meta's for its text encoder. MPFB is GPL, which covers the add-on and not
what it makes.

To replace a model, change its catalog entry and the code that starts it.

### Linux

`catalog-linux.toml` has the programs for Linux on x86-64, which take the place of
those with the same name in `catalog.toml`. A new version of a program has to go
into both. The models are the same.

- **GPU.** The programs compute with Vulkan, so they need a Vulkan driver and
  neither CUDA nor ROCm. They were tested on a Radeon RX 9070 XT with Mesa's RADV.
  All use the first GPU, which is not the one in the processor.
- **Free memory** comes from the files of the `amdgpu` driver for an AMD GPU, and
  from `nvidia-smi` for an NVIDIA one. With both, the larger one counts. Without
  either, GPU jobs do not start.
- **Blender.** Unpack the archive from blender.org into `tools/blender/` of the
  Calyx Tools folder, so that `tools/blender/blender-5.3.1-linux-x64/blender`
  exists. The newest one there is used, or else the `blender` on the `PATH`.
- **kimodo.cpp** is compiled with `cc` and `c++`, which have to know C++23, such as
  gcc 14 or later.
- **A killed `calyx_gen`** takes its sound server with it, through the signal that
  Linux sends when a parent ends.
- **Stored stages** are not shared with Windows, since the programs differ.

Times on that GPU with a Ryzen 7 7800X3D: an image or texture 6 to 13 s, a sky 13 s,
a prop 3 minutes, a sound 80 s, half a minute of music 20 s, and a person 100 s.

## Asset files

Each asset is one TOML file in the project's `asset_sources` folder, which git
tracks. `sandbox/asset_sources/models/` belongs to `calyx_model_gen`, so use
another folder there.

```toml
# <project>/asset_sources/props/lantern.toml, for `concept`
description = "old brass oil lantern with a glass chimney"
seed = 11   # 1 when left out; each further image adds 1
images = 2  # 1 when left out
painter = "flux3"      # else FLUX.2 klein
image = "lantern.jpg"  # your own concept image, only if you have one

[model]             # only for a prop
size = 0.35         # its longest side in meters
triangles = 4000    # the most of the detailed level, 3000 when left out
texture = 1024      # width and height of each texture, else as the vibe says, or 1024
lods = 3            # levels of detail, 1 when left out
collider = "box"    # or "hull", the convex hull, when left out
concept = 2         # which concept image to use, 1 when left out
seed = 1            # of the 3D generator, 1 when left out
generator = "pixal3d"  # else TRELLIS.2
tilt = 8            # degrees to lean the object back, 0 when left out
```

The output goes to `assets/calyx_gen/props/lantern/`. `calyx_gen` writes a
`.gitignore` to `assets/calyx_gen/`, so git ignores everything in it.
`record.json` there holds the model, prompt, seeds and license of the asset,
and the version and license of every tool that made it.

A packaged game holds every asset of its project, so it also holds
`concept-<n>.png` and `tiled.png`, unless the project
[leaves its unused assets out](../project/standalone-player.md#unused-assets).

## One style

Assets made one at a time look like one game because of `vibe.toml` in the
project's `asset_sources`. Every field but `seed`, `sheet` and `approved` is
required, and an unknown one is refused.

```toml
feeling = "an abandoned arctic research station, lonely but not scary"
avoid = "blood, monsters, weapons"
palette = ["#8a9ba8", "#dfe6ea", "#b4573a", "#3d474f", "#8b7355"]
light = "low pale sun outside, a few warm lamps inside"
shapes = "sturdy boxy shapes with rounded edges"
materials = "painted steel, faded canvas and weathered wood"
wear = 0.5               # from 0, clean, to 1, falling apart
detail = "few small parts"
roughness = [0.45, 0.9]  # the lowest and the highest
texture_density = 512    # pixels per meter
sound = "muffled and close, wind outside, old metal that creaks"
music = "slow, sparse piano with long pauses"
props = ["a wooden supply crate", "a fuel barrel", "a folding chair", "an oil lantern", "a two-way radio"]
looks = [                # one for each style sheet
    "realistic photograph with fine surface detail",
    "hand-painted storybook illustration with visible brush strokes",
    "matte clay miniature with soft rounded forms and thumb marks",
    "low-poly 3D render with flat facets and simple colors",
]
seed = 1                 # of the style sheets, 1 when left out
sheet = 1                # the chosen one
approved = ["station/props/sled", "station/surfaces/planks"]
```

| Field | Used by |
| --- | --- |
| `props`, `seed` | The style sheets |
| `looks`, `wear` | The prompts of style sheets, concepts and textures |
| `shapes`, `materials`, `detail` | The prompts of style sheets and concepts |
| `palette` | Those prompts and the corrections |
| `wear`, `roughness` | The corrections |
| `texture_density` | `model`, `build`, `pieces` and `photo` |
| `approved` | `photo` |
| `feeling`, `avoid`, `light`, `sound`, `music` | No command. The agents that make a scene read them |

`avoid` is in no prompt, because FLUX.2 klein draws what a prompt names, also
after "no".

1. `calyx_gen concept --project <project> <project>/asset_sources/vibe.toml`
   makes four style sheets in 40 s, `assets/calyx_gen/vibe/sheet-<n>.png`. Each
   shows the same five props, drawn as one of the `looks`.
2. Write the number of the best one as `sheet`. Until then no concept or
   texture is made.
3. From then on `concept`, `texture`, `model` and `pieces` follow the vibe. When
   a changed field makes the chosen sheet outdated, the first three ask for new
   sheets. `pieces` needs no sheet, since it only takes the texture density, and
   neither does a prop from [your own image](#your-own-image).

### What carries the style

Tried with FLUX.2 klein 4B on a hand-painted and a photo-like style and three
objects, always with the same seed:

- The words for the look, materials and colors do most of it. Without them the
  reference passes on its colors and rust, but not the hand-painted look.
- A whole sheet as the reference puts its props into the new object. A sled and
  a cabinet became the sheet's crate. A single prop cut out is worse: a radio
  got the shape of the mug.
- So `concept` gives the model `sheet-<n>-swatches.png`, small squares cut from
  all five props and mixed, and says "in the same art style as the reference
  image". Those pass on colors, brush strokes, scratches and rust, and no shape.
- The size of the reference, from 256 to 1024 pixels, made no difference. A
  reference doubles the time of an image to about 32 s.
- The model follows colors written as `#8a9ba8`.
- Materials may end up in odd places. A filing cabinet got drawers of canvas,
  because the vibe names canvas. Then name the material in the description.

### Corrections

`correct.rs` moves the textures of props and texture sets toward the vibe:

- **Color.** The hue and strength of each color move half of the way to the
  nearest palette color. The lightness moves 20 %, by the average around the
  pixel, so a grain stays visible. Rust, wood and paint go to different palette
  colors, so they do not turn into one another.
- **Wear.** The contrast of fine detail moves half of the way to what `wear`
  asks for, by at most 1.3 times. It cannot add rust or scratches. Those come
  from the prompt.
- **Roughness.** What lies outside the range moves in, and keeps 30 % of how far
  it was outside.
- **Texture density.** A prop's textures get the power of two pixels that comes
  nearest, from 128 to 2048. A texture set has 1024 pixels, so its record says
  how many `meters` one repeat should be. [One from the queue](#larger-textures-from-the-queue)
  has 2048 and keeps those `meters`, so it has twice the density. A cell of `pieces` holds the nearest
  whole number of repeats.

`model-record.json` and a texture's `record.json` hold what was changed.
`<name>_review.png` shows a prop before the correction. Skies do not follow the
vibe.

### The colors of a prop from Colab

TRELLIS.2 follows the shapes of a picture closely but not its colors: a yellow tractor
came out orange. So a prop from Colab gets the colors of its approved concept image, and
of the corrections above only the roughness.

`picture_colors.py` runs in Blender before the textures are baked. It looks for the side
that the image shows, compares the colors there, and changes the whole texture in the
same way. The lightness follows only half of the way, because the image has light on it.
`picture_match` in `model-record.json` says how well the two cover each other, up to 1.
Below 0.7 the prop keeps its colors, `model` says so, and the corrections above apply.

An object from Colab is closed already, so its own surface is simplified. Filling it on
the voxel grid first, as for other objects, dented its flat sides: the faces of a tractor
were 11 degrees off on average, and 4 degrees without the grid.

Props from Colab have more detail than 3,000 triangles can hold. A tractor had jagged
wheels with 5,000 triangles and a 1024 texture, and round ones with `triangles = 20000`
and `texture = 2048`.

### A photo of everything

```sh
cargo run --release -p calyx_gen -- photo --project sandbox sandbox/asset_sources/props/lantern.toml
```

`photo` puts the named props and textures beside those that `approved` lists,
in one scene under one light, and photographs them in Calyx. Props have to be
imported first. It writes `assets/calyx_gen/photo/photo.png` with all of them,
`new.png` with the new ones up close, and the scene. Add the name of a good one to
`approved`.

It builds the editor in release and starts one without a window, which it closes
at the end, also after an error. If `calyx_gen` was killed, the next `photo`
closes the editor that it left open. When somebody else has a headless editor open
on the project, `photo` stops with a message and leaves it alone. An editor with a
window does not matter.

## Concepts

```sh
cargo run --release -p calyx_gen -- concept --project sandbox sandbox/asset_sources/props/lantern.toml
```

`concept` writes `concept-<n>.png`, each with one whole object on a light grey
background, made by FLUX.2 klein 4B in stable-diffusion.cpp. The description
follows the words "A single", so it needs no article. `-r <image>` gives the
model that image in place of the vibe's [swatches](#what-carries-the-style). Use
a crop of a surface, since the model copies whole objects.

### FLUX.3

`painter = "flux3"` draws the concept images of one asset with FLUX.3 Image klein. Use it
when FLUX.2 leaves out something that the description names. Asked for a market stall with
three crates of apples, FLUX.2 filled one box with apples, and FLUX.3 drew three crates.
It also drew fewer shadows on the ground, which the 3D generator may take for a part.

- **Install it with `calyx_gen doctor --all`.** It is 6 GB.
- **An image takes 14 to 23 s** on a Radeon RX 9070 XT, and 36 s with swatches. It needs 3.8 GB
  of GPU memory, and 5 GB with swatches, so a GPU with 8 GB is enough.
- **It follows the vibe's swatches** too. Style sheets, textures and skies stay with FLUX.2.
- **Its license is not open source.** Only who earns less than 5 million US dollars a year
  may use the images commercially, and has to check them for unlawful content before they
  are published. `record.json` names the license.

[Other models](#other-models-that-were-tried) has the comparison.

### Your own image

A prop or a [person](#people-from-a-concept-image) can start from your own drawing, photo or
render. Save it as a PNG or JPEG
file beside the asset file and name it there:

```toml
description = "cast iron parlor stove"
image = "parlor_stove.jpg"  # the path starts at the asset file

[model]
size = 1.2
```

`concept` then makes it the asset's only concept image, `concept-1.png`, and
generates nothing. `seed`, `images` and the `concept` of the `[model]` table do
nothing. `record.json` says `"supplied_by": "the developer"` and holds the
SHA-256 of your file.

The vibe's words do not change the image, so it needs no style sheet. The vibe
still [corrects](#corrections) the textures of the finished prop. Run `concept`
again after you change the file. `model` asks for it.

A good image of a prop:

- shows one whole object, sharp, with nothing in front of it and no edge cut off
- shows it from the front and slightly above, turned a little, so that its front,
  a side and its top are visible. The 3D generator invents what it cannot see
- has even light. Shadows and reflections end up in the color texture
- shows the object large. The 3D generator cuts it out and shrinks it to 512
  pixels
- has no thin wires, glass or small letters, which [become thick, opaque or
  garbled](#how-the-mesh-is-made)
- has no pure black on the object. The 3D generator puts it on black, and made holes of a
  black face and lost hands beside a black sleeve. Dark grey, such as `#2c2c2c`, works

Any size and shape works. The 3D generator removes the background, also a busy
one, but it may keep something that touches the object. Then cut the object out
yourself: in an image with a transparent background, the generator takes exactly
what is not transparent. Leave out the ground and the shadow on it too, or the
prop stands on a slab.

## Props

```sh
cargo run --release -p calyx_gen -- model --project sandbox sandbox/asset_sources/props/lantern.toml
cargo run --release -p calyx_gen -- import --project sandbox sandbox/asset_sources/props/lantern.toml
```

`model` needs a `[model]` table and the concept image, and refuses an image made
from another description, seed or [vibe](#one-style) than there is now, so run
`concept` again after a change to the vibe's words or palette. An image
[of your own](#your-own-image) is refused only after its file changed. TRELLIS.2, or
[Pixal3D](#pixal3d), makes a dense object from the image in trellis.cpp, and `prop.py`
turns that into the prop in Blender, on the CPU. It writes three files to the asset's folder:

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
5. All levels of detail are mirrored on X, because the
   [glTF import](../assets/model-import.md#axes) mirrors them back. So another
   program shows `<name>_mesh.glb` mirrored, and lettering reads correctly in
   Calyx and in `<name>_review.png`.

The front of a prop looks along +Z, which is the first picture of the review.
TRELLIS.2 sometimes leaves an object turned, such as a crate by 30 degrees. Turn
the prefab in the scene then.

Parts thinner than a cell become about three cells thick before step 3 moves
them back, so a wire that nearly touches something merges with it. Glass becomes
an opaque, light surface.

The mesh of step 3 lies where the smoothed voxels reach 1/2 + 1/128, and not
1/2. A gap one voxel wide, as around a drawer, is exactly 1/2. There the mesh got
thousands of triangles without an area, which Blender's Decimate cannot remove.
It then tore the rest of a filing cabinet to reach the budget.

TRELLIS.2 garbles thin or small letters. A word of two or four thick letters
that fills the front has a better chance.

### Pixal3D

`generator = "pixal3d"` makes the object with Pixal3D, which was trained from TRELLIS.2 to
follow the picture point by point. Use it when the outline matters, as for a character
drawn from the front. Both were given the picture of a wizard with two seeds each, and what
they made was compared with the model that the picture was drawn after:

| | TRELLIS.2 | Pixal3D |
| --- | --- | --- |
| Surface within 1% of the height from the model | 62% and 58% | 74% and 69% |
| Time on a Radeon RX 9070 XT | 1 minute | 3 to 5 minutes |
| GPU memory | 1.9 GB | 8.4 GB |

On [four other models](#other-models-that-were-tried) it was better with the solid ones, a
farmhouse, a hat and a tank, and worse with a crane of thin bars. It also left out the thin
antenna of the tank. On average the two were
equal. So keep TRELLIS.2 for thin parts.

- **Install it with `calyx_gen doctor --all`.** It is 11 GB, which most people do not need.
- **It needs a GPU with more than 8 GB**, and fails at once on a smaller one.
- **It builds what the camera sees.** An object that was drawn from 8 degrees above leans 8
  degrees forward. `tilt = 8` leans it back. TRELLIS.2 stands it up by itself.
- **It takes a picture for one with hardly any perspective**, as concept images are. Told
  otherwise, it distorted them. A photo from close by has more, and was not tried.
- **The queue** has only TRELLIS.2, so it refuses an asset that asks for Pixal3D. `model`
  does not use an object from Colab for one either.
- **Its files** lie with those of TRELLIS.2, whose decoders it uses.

### Other models that were tried

Tried on 2 January 2027 on a Radeon RX 9070 XT with 16 GB and a PC with 32 GB of RAM. "8 GB"
marks the runs that had at most 7 GB of GPU memory and 14 GB of RAM, which stands in for a
smaller PC. No real one was tried. The memory is the most that a run added to the GPU's.

**3D generators.** Four models that were made by hand, a farmhouse, a wizard's hat, a tank
and a crane, were drawn from the front and a little above, and each generator got the
pictures, with one seed. The share is how much of both surfaces lies within 1% of the
object's diagonal from the other, as an F-score.

| Generator | Farmhouse | Hat | Tank | Crane | Mean | Time for one | GPU memory |
| --- | --- | --- | --- | --- | --- | --- | --- |
| TRELLIS.2, 512 (the default) | 82% | 76% | 90% | 95% | 86% | 1 to 3 min | 1.7 to 5.5 GB |
| TRELLIS.2, 1024 | 81% | 76% | 91% | 94% | 86% | 2 to 17 min | 3.0 to 9.6 GB |
| Pixal3D | 85% | 86% | 92% | 80% | 86% | 2.5 to 10 min | 8.0 to 8.4 GB |
| Hunyuan3D-2mini, also 8 GB | 85% | 73% | 83% | 97% | 85% | 30 s, and 45 s to load | 5.8 GB |
| Hunyuan3D-2.1 | 80% | 68% | 79% | 94% | 80% | 1 min, and 1.5 min to load | 9.4 GB |
| Hunyuan3D-2.0 | 68% | 71% | 80% | 90% | 77% | 45 s, and 1 min to load | 7.0 GB |
| InstantMesh | 67% | 67% | 46% | 73% | 63% | 14 s, and 15 s to load | 8.3 GB |
| InstantMesh, 8 GB | 67% | 70% | 39% | 76% | 63% | 16 s, and 16 s to load | 6.3 GB |
| TripoSR, 8 GB | 61% | 52% | 45% | 53% | 53% | 10 s, and 7 s to load | 3.2 GB |

- TRELLIS.2 for 1024 is not more accurate than for 512, and takes up to 17 minutes.
- The Hunyuan3D runs made only the shape. Its license also excludes the EU, the United
  Kingdom and South Korea, for what it makes too.
- InstantMesh asked for 15 GB at once and failed, until its code was changed to work out the
  weights of the surface in parts.
- All but the two in trellis.cpp need Python and PyTorch, which `calyx_gen` does without.
- Stable Fast 3D was not tried, as its weights need an account that accepted its license.

**Image models.** Each drew a lantern, a market stall with three crates of apples and a
signpost that says SWAMP INN, once. Nobody but the author of this table judged them.

| Model | Time for one | GPU memory | What it drew |
| --- | --- | --- | --- |
| FLUX.2 klein 4B, Q4 (the default) | 10 to 30 s | 3.4 GB | good, one box of apples for three crates |
| FLUX.2 klein 4B, Q4, 8 GB | 5 to 13 s | 3.4 GB | the same as above |
| FLUX.2 klein 4B, Q8, 8 GB | 14 to 19 s | 5.1 GB | good |
| FLUX.3 Image klein, Q8 | 30 to 33 s | 6.3 GB | good, follows the words best |
| FLUX.3 Image klein, Q4, 8 GB (`flux3`) | 23 s | 3.8 GB | as good as Q8 |
| Qwen-Image-2.1 Turbo, INT8 | 37 to 41 s | 7.5 GB | good, but its license is not commercial |
| Z-Image-Turbo, BF16 | 43 to 50 s | 12.5 GB | good, but the signpost is cut off |
| Z-Image-Turbo, Q8 | 26 to 30 s | 7.0 GB | the same as BF16 |
| Z-Image-Turbo, Q4, 8 GB | 16 to 22 s | 4.3 GB | the signpost is cut off |
| SDXL, FP16, 8 GB | 17 to 30 s | 5.5 GB | extra things, shadows and "SSWAMNP" |
| HiDream-O1-Image dev, FP8 | 29 to 31 s | 9.5 GB | garbled, or not what was asked, also with a newer stable-diffusion.cpp |

Z-Image-Turbo takes no reference image here, so it cannot follow the vibe's swatches.

### Rejected props

`Report::faults` in `mesh.rs` rejects a prop when more than 5% of the generated
surface is in loose parts, 2% of what can be seen of it from outside is missing from the prop, 2% of the
prop is not in the generated object, or 1% of the prop has no color. It also rejects an
empty object, a flat one, and an open edge or too many triangles at any level.
`model` then uses the next seed and gives up after three. The prop of an earlier run stays.

## Making approved assets on Google Colab

A queue makes approved props with the full TRELLIS.2, and [people](#people-from-a-concept-image)
with a model made from it. It also gives [textures](#larger-textures-from-the-queue) better
maps and [skies](#brighter-suns-from-the-queue) a real sun, and makes
[several takes of a sound or track](#takes-from-the-queue). Most of that needs more GPU
memory than an 8 GB card has, and the PC's own GPU stays free.

```sh
cargo run --release -p calyx_gen -- queue add prop --project sandbox sandbox/asset_sources/props/lantern.toml
cargo run --release -p calyx_gen -- queue run
cargo run --release -p calyx_gen -- queue status
```

- **PC or Colab.** Every kind of asset can also be made on the PC alone. Prefer Colab for
  props, textures, skies, sound effects and music, which the developer compared and found
  better there. For people, both ways are fine.
- **Once per PC**, run `uv tool install google-colab-cli==0.8.1` and then
  `colab usage`, which asks you to sign in to Google. The queue needs a paid Colab
  plan or units.
- **Approval.** Add an asset only once the developer approved its concept image, or the
  description of a sound or track. `queue add prop` copies the concept image that `model` would use and the `seed`, so
  later changes to the files do not matter. Adding an asset again replaces its
  waiting or failed item.
- **Running.** `queue run` makes the items in the order they were added, also those
  added while it runs. It prints the units after each item, and those of setting up the
  machine on their own. They are the time it took at the speed that Colab names, since
  Colab lowers the balance only after a machine stopped. It gives the machine back 10 minutes after the last item.
- **Results.** `<name>_colab.glb` and `colab-record.json` go to the asset's folder. The
  object is not cleaned up or imported. [`model`](#props) does that when you run it, and
  then uses the object from Colab for the same image and seed. When that object is
  broken, `model` says so and makes no local one in its place. Set another `seed` then,
  and add the asset again. A closed object keeps its own surface, with all its parts, so
  the check for loose parts is only for the others. In Calyx the GLB itself looks
  [mirrored](../assets/model-import.md#axes), and the prop from `model` does not.

What goes wrong:

- **No GPU.** Colab gives one account one machine with a GPU at a time. While another
  session has it, or none is free, `queue run` asks again every 20 seconds. It asks for an
  A100, a G4, an L4, an H100 and then a T4. The T4 is usually free but slow: a take of a
  sound needs 8 minutes there and half a minute on an L4.
- **A failed item** is listed with its reason, and the next one starts.
- **A lost machine.** Its item runs once more on a new one. The units that the run prints at
  its end are those of the last machine.
- **No connection.** `queue run` keeps asking Colab until it answers, because the machine
  may still use units. The item that ran then counts as failed.
- **A killed run.** Start `queue run` again. It stops the machine that was left
  behind and continues, and finished items are not made again. Until then the machine
  uses units. `colab stop -s calyx-gen-queue` stops it by hand.

`queue run` only stops its own machine, never another Colab session. When one runs at the
same time, its units are in the reported ones too, and `queue run` says so.

The scripts for the machine are in `src/colab/`. The models are in `catalog.toml` as
`[[colab]]`, and `doctor` lists them without downloading them. The machine installs them
in about three minutes for a prop and five for a texture, and checks their hashes.

### People from a concept image

```toml
# asset_sources/farm/people/farmer.toml, for `concept` and `queue add person`
description = "sturdy middle-aged woman farmer with a wide straw hat and blue denim overalls"
seed = 1      # of the images
images = 4

[body]
height = 1.75  # in meters, from the soles to the top of the head or hat
concept = 1    # the number of the approved image; 1 when left out
seed = 1       # of the 3D generator; 1 when left out
```

```sh
cargo run --release -p calyx_gen -- concept --project sandbox sandbox/asset_sources/farm/people/farmer.toml
cargo run --release -p calyx_gen -- queue add person --project sandbox sandbox/asset_sources/farm/people/farmer.toml
```

- **The concept image** shows the whole person from the front, with the arms away from the
  body and the fingers spread, because the 3D generator joins what touches. Choose one with
  five fingers on each hand. With `image`, it is [your own](#your-own-image), which has to
  show the person in the same way: straight from the front, not turned as a prop is.
- **The queue** makes the body with SDForcer and then the skeleton with SkinTokens, on the
  same machine. The person in `<name>_colab.glb` is as tall as `height` says, stands on the
  origin and looks along +Z. They have 22 bones, at most four of them for each point, and
  none in the fingers. There is no normal map, since it showed the wrong surface where hair
  or a collar lies close over skin.
- **The hands** need work by hand. The `/model` skill says in `rig.md` how to put approved
  hands with finger bones on.
- **Moving.** Then `motion` makes a clip in which they stand and one in which they walk, and
  [`character`](#a-finished-character) and `import` make the prefab.

[MakeHuman people](#people) need none of this work, but only come in the shapes and clothes
that it has.

### Modelled by hand

The generator melts grilles, invents backs and fuses fingers. For a prop that has to
look right from close by, a Blender script beside the asset file makes the mesh, and the
generated object only supplies the measurements. The `/model` skill in
`.claude/skills/model/` says how to work with these two commands:

```sh
cargo run --release -p calyx_gen -- measure --project sandbox sandbox/asset_sources/arena/tractor.toml
cargo run --release -p calyx_gen -- build --project sandbox sandbox/asset_sources/arena/tractor.toml
```

`measure` makes the object from the concept image as `model` does, or takes the one that the
queue made on Colab, or the GLB named with `--object`. It scales the object to `size`, and writes to `measure/` in the asset's
folder:

- `front.png`, `back.png`, `left.png`, `right.png`, `top.png` and `bottom.png`, without
  perspective and with a ruler in meters over them
- `cut_side.png`, `cut_front.png` and `cut_top.png`, the object cut in half
- `rough.glb`, the object in the place where the pictures show it

`build` runs `<asset>.py`, here `tractor.py`. The script calls the shapes of `shapes.py`
without an import:

```python
box((-0.4, 0.4), (-0.3, 0.3), (0.2, 0.9), "#4B6F3A", bevel=0.02)
with mirrored():
    wheel((0.5, 0, 0.3), 0.3, 0.2, 0.17, "#E6B93A", lugs=14)
```

Lengths are in meters. The front is at -Y, the object's left at +X, and the floor at
z = 0. `rough()` loads the measured object with its textures, for a script that
repairs it instead of building all of it.

`build` then takes away the triangles that nobody can see, bakes all colors with the
darkness of their creases onto one set of textures, and makes the levels of detail. The
`[model]` table gives `size`, `triangles`, `texture` and `lods`, and the
[vibe](#one-style) the pixels per meter. Its other rules do not touch the colors, since the
script chooses them. Parts from `rough()` and `load` keep their hidden triangles and may
have holes, because a character shows its armpits when it moves. Take away what a new
part covers with `remove`. The files are those of `model`, so `import` works the same. The
review picture shows eight sides.

It rejects a prop that is more than 5% longer or shorter than `size`, one with too many
triangles, and one with a part that has a hole or is inside out, and names the line of the
script that made the part. The picture of a rejected prop is written, the prop is not.

## People

```toml
# asset_sources/arctic_station/people/cook.toml, for `person` and `import`
description = "the station's old cook"  # for the reader

[person]
height = 1.65            # in meters, with shoes and hair
gender = "woman"         # or "man"
age = 70                 # from 18 to 90
ethnicity = "caucasian"  # or "african" or "asian"
weight = 0.5             # from 0, thin, to 1, fat; 0.5 when left out
muscle = 0.45            # from 0, weak, to 1, strong; 0.5 when left out
skin = "old_caucasian_female"  # the one for the age, ethnicity and gender when left out
hair = "ponytail01"       # bald when left out
hair_color = "#8f8c8a"   # of the hair and eyebrows; its own when left out
texture = 2048           # the longest side of a texture; 2048 when left out
idle = "A person stands upright and still with their arms at their sides."
walk = "A person walks forward slowly with short steps."
seed = 1                 # of both clips

[[person.clothes]]       # the lower piece first
wear = "toigo_ankle_boots_male"

[[person.clothes]]
wear = "toigo_wool_pants"
color = "#665445"        # its own colors when left out
over = "toigo_ankle_boots_male"  # the piece whose edge it covers

[[person.clothes]]
wear = "toigo_fisherman_sweater"
color = "#738073"
over = "toigo_wool_pants"
```

These people are not generated from an image, as those
[from the queue](#people-from-a-concept-image) are. MakeHuman's body, hair and clothes are modelled
by people and fit each other. What TRELLIS.2 made of a photo of a person had a melted
face and fingers grown together. The motions are generated from the two sentences.

- **Skins, hair and clothes** are folders in
  `tools/makehuman/extensions/.user/user_default/mpfb/data` of the Calyx Tools folder.
  A wrong name makes `person` list the right ones. It leaves out 39 assets with a file
  that names the AGPL or CC BY, although their packs are listed as CC0. The `.thumb` file in a folder is a PNG
  of it.
- **The prefab** has bones, a capsule as collider and an animator. The person
  stands, and walks while the animator's parameter `walking` is true:
  `animator.set_parameter(registries, "walking", AnimationParameterValue::Bool(true))`.
- **Walking** happens in place, so the game moves the object. `person` prints the speed
  at which the feet do not slide, and `person-record.json` has it as `speed` of `walk`.
- **In the editor** the person stands as in the first moment of `idle`.
- **The parts** are objects of their own, each with a mesh and a material: skin, eyes,
  brows, lashes, hair and every piece of clothing.
- **Levels of detail** do not exist for people, since the engine draws a skinned mesh at
  one level. A person has 35,000 to 45,000 triangles.
- **The face** does not move.

The sentences work best in plain words about the movement. "Old", "hunched" and "relaxed"
bend the person far over. `person` says when the chest leans more than 20 degrees.

A new motion takes about 2 to 4 minutes on the processor and no GPU memory. It is
[stored](#stored-stages), so new clothes take only the half minute in Blender.

### A finished character

`character` brings in somebody who was not made by `person`, such as a model from TRELLIS.2
with a skeleton. `motion` makes the two clips first.

```toml
# asset_sources/harbor/people/fisherman.toml, for `character` and `import`
description = "an old fisherman"  # for the reader

[character]
idle = "fisherman_idle.glb"  # the take of `motion` in which they stand
walk = "fisherman_walk.glb"  # the take in which they walk
```

- Both files hold the character and one clip. They have to have the same skeleton, and the
  mesh comes from `idle`. `[character.bones]` names bones as `[motion.bones]` does.
- They stand on the origin and walk along +Z, and no object in the file is moved, turned or
  scaled. `character` refuses a file where that is not so.
- The way a clip goes is taken out of it, since the game moves the object. `character`
  prints the speed of the walk, which it reads from the feet when the clip has
  `in_place = true`.
- It writes the same files as `person`, with a mesh for each material, and `import` makes
  the same prefab of them.
- The feet are checked as those of a person are. A fault is printed and stops nothing.

### How a person is made

`person.py` does all of it in one run of Blender.

1. MPFB, MakeHuman's add-on, shapes the body and fits the hair and clothes to it.
2. A garment that is `over` another is pushed outside of it, and its lower half moves
   with that one. Skin and cloth that something covers are removed, except for a strip
   under the edge.
3. The engine draws only the front of a face, so hair and the edges of clothes get a
   second side 2 mm behind the first.
4. The skeleton gets its joints from MPFB's. Its weights come along, four bones for each
   point.
5. Kimodo's motion has 30 bones and no fingers. Every bone of the person takes the turn
   of the matching one. The fingers are half closed, as in a hand that hangs down. The
   head is leveled, because many motions look at the ceiling.
6. A clip is the part of the motion whose ends fit together best: two steps of a walk, or
   at least five eighths of an idle. Its end is blended into what comes before its start.

A clip is made again with the next seed, twice at most, when the feet slip while they are
on the floor, a foot sinks more than 3 cm, a foot moves more than 3 cm while standing, or
a walk stays in its place. The other clip is kept.

`<name>_review.png` shows the person from the front, back and side, the face, and eight
moments of the walk below.

## Motion

`motion` makes a clip for any rigged character with two arms and two legs. The `/animate`
skill in Claude Code runs it in a loop with three critics. Its instructions are in
`.claude/skills/animate/`.

```toml
# asset_sources/ninja/kick.toml, for `motion`
description = "kicks an enemy away and jumps back"  # for the reader

[motion]
character = "../../assets/models/ninja.glb"  # its path starts at this file
says = "A fighter does a strong front push kick with the right leg."
frames = 30          # at 30 in a second, from 15 to 300
then = [{ says = "A person jumps backward and lands in a crouch.", frames = 45 }]
seeds = [1, 2, 3]    # a take with each; 1 when left out
cut = [14, 62]       # the first and last frame to keep; all when left out
turn = 0             # degrees to the right
loop = false         # the end goes over into the start
in_place = false     # true when the game moves the character
left_grip = 0.3      # from 0, as at rest, over 0.2, a loose hand, to 1, a fist
right_grip = 0.3
right_holds = "club" # the bone of what the hand holds, or left_holds; left out for an empty hand

[motion.bones]       # only the bones it does not find itself
left_toe = "Bone.031"

[[motion.key]]
frame = 13           # of the clip, so 0 is the first frame of `cut`
right_foot = [0.05, 1.1, 0.9]
hips = [0, -0.05, 0.1]

[[motion.key]]
frame = 20
free = ["right_foot", "hips"]
```

Kimodo makes the takes, on the processor, in 2 to 4 minutes each. They are
[stored](#stored-stages), so another cut or key takes only the half minute in Blender.
Without `says` the character stands still, and only the keys move it for `frames` frames.
That needs Blender only. A loop without a `cut` needs 45 frames to look in.

Kimodo knows no fingers, so the grips shape them. In a loose hand they fan out a little
and the little finger rests beside the ring finger, but never more than the model's own,
and they and the wrist follow the swing of the arm a moment later. Fingers bend badly
when their joints are not in the middle of them.

A weapon with a bone of its own needs `right_holds` or `left_holds`. The bone then follows
the hand, whatever it hangs on, and `right_hand_aim` points the longest way through the
weapon's mesh. Without it, the aim is that of a stick held square in the fist, which a
weapon that lies aslant misses. The hand holds the weapon as at rest. For a weapon in both
hands, name it at the hand that leads and give the other one a `*_hand_on`. A long weapon
may slide and lean in the fist with `*_held`, which keeps the wrist straight as the arm
reaches out.

### What comes out

In `assets/calyx_gen/<asset>/`, with the seed in the name of each take:

| File | Holds |
| --- | --- |
| `<name>_1.glb` | The character with its own bones and the clip as its only animation |
| `<name>_1_side.png`, `<name>_1_front.png` | At most 32 numbered frames, from the right side and the front left. The right limbs are orange, the left ones blue |
| `<name>_1_left_hand.png`, `<name>_1_right_hand.png` | The same frames of each hand from close by, first from its outer side and then from the front |
| `<name>_1.mp4` | Both views, twice at full speed and once at a third of it |
| `<name>_1_places.csv` | Where hips, hands, feet and the two ends of what a hand holds are in every frame, in the numbers of a key. `held_top` is the end on the side of the thumb |
| `motion-record.json` | Where the takes came from, and their measurements |

`motion` prints which way the hips look at the start, in the middle and at the end, and
what may be wrong: a foot that slides more than 5 cm, a character more than 4 cm in the
floor, a bone that turns more than 50 degrees in one frame, a wrist bent more than 80, a
key that a limb cannot reach, and a loop that jumps. It rejects nothing, since a slide can
be meant. `import` does not take clips.

### Keys

A key has three numbers for each part that it moves, and one for a grip. Places are `[right, up, ahead]` in
meters, from the spot on the floor below the hips at the start of the clip.

| Part | Numbers |
| --- | --- |
| `left_hand`, `right_hand`, `left_foot`, `right_foot` | The place of the wrist or ankle |
| `hips` | How far they move away from where the take has them |
| `hips_turn`, `chest_turn`, `head_turn`, `left_foot_turn`, `right_foot_turn` | How far they lean ahead, turn to the right and tilt to the right, in degrees, on top of the take |
| `left_elbow`, `right_elbow`, `left_knee`, `right_knee` | The direction the joint points, for a hand or foot with a key |
| `left_held`, `right_held` | What the hand holds, moved in it: how far it slides through the fist to the side of the thumb in meters, then how many degrees it leans to the fingers and out of the palm |
| `left_hand_on`, `right_hand_on` | Puts the hand on what the other one holds: how far from that fist, to the side of its thumb, in meters, then how far ahead of the wrist and how far out of the palm the object lies |
| `left_grip`, `right_grip` | One number: how closed the hand is from here on, instead of the clip's grip. `free` does not take it, and a loop has to end as closed as it starts |
| `left_hand_aim`, `right_hand_aim` | The direction of what the hand holds, or of a stick in an empty fist, on the side of the thumb |

Between two keys a part moves on a smooth curve that never goes beyond them, so a foot
with two equal keys stands still. Before its first key a part leaves the take slowly, from
the start of the clip or from the last key that made it `free`. After its last key it stays
there, until a key names it in `free`: at that frame it is back in the take. The feet stay
where they are when only the hips move.

### How a clip is made

`clip.py` does it in one run of Blender.

1. `figure.rs` finds the bones by the names that Mixamo, Unreal and MakeHuman use.
   A bone it does not find, such as the hips of a Rigify skeleton, goes under `[motion.bones]`. Everything between
   hips and head is spine, or neck when it is called so.
2. Every bone takes the turn of the matching one of Kimodo's 30, as for a
   [person](#how-a-person-is-made). The hips' path is scaled to the length of the legs,
   and the feet are held where they stand, because recorded feet creep.
3. The clip is turned so that the hips look ahead in its first frame. Kimodo's people
   often begin turned away.
4. A loop without a `cut` gets the part whose ends fit together best. Its end is blended
   into what came before its start.
5. The keys move the hips, chest and head, and the arms and legs bend to their places.

"Right" is always the side whose bones are called so. The pictures show it that way for
mirrored characters too, such as those of `person`.

Kimodo can also fill in the motion between given poses. That is left out: when critics
compared eight sword attacks made so with the same ones made of keys, without knowing
which was which, they chose the keys every time. Whoever tries it again needs to know:

- Its root is not the hips but the smoothest path within 6 cm of them. Give it that path in
  every frame, and poses only at the key ones and where one knee passes the other.
- It has not seen fast lunges and glides through them. Ask for the strike about 2.8 times
  slower, and play it back at speed.
- Use only its legs, the path of its hips and its lean. It opens the chest while the weapon is
  still drawn back.
- It swaps the legs in a leap, whatever the seed.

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

It also writes the material `<name>.cxmat` with the first three, and their
`.meta` files with `"repeat": true`, so the material tiles on any mesh whose
texture coordinates go past 1.

### Larger textures from the queue

```sh
cargo run --release -p calyx_gen -- queue add texture --project sandbox sandbox/asset_sources/ground/cobblestone.toml
```

`texture` makes the picture, and the developer approves `tiled.png`. The
[queue](#making-approved-assets-on-google-colab) then enlarges that picture to 2048 x 2048
with SeedVR2 and makes its maps with Comfy Tatami, which has learned them from scanned
surfaces and does not guess them from the brightness. The new files take the place of the
old ones, so materials and scenes keep working.

- **Approved picture.** It has to be in the stored stages of this PC. When the
  description, the `seed` or the vibe changed since, `queue add texture` refuses it.
- **Seams.** The enlarger sees 128 pixels of the opposite edges around the picture, and the
  other model runs with its edges joined. The steps across the edges of a cobblestone path
  were 0.3 to 1.3 times those between neighbouring pixels, in all maps. Those between the
  left and right edge of planks were up to 2.5 times as large, a quarter of the largest
  step inside the picture, and no line shows.
- **What the asset file still sets.** `material` sets the metalness and how much baked light
  is evened out. `relief` multiplies the slopes of the normals. Its sign does not matter,
  because the model sees which parts are raised. The vibe corrects the color and roughness.
- **Changing `material` or `relief`** later needs no machine: add it again and run the
  queue, which finds the stored maps. Running `texture` again brings the smaller maps back.
- **Size in a scene.** `meters` in `record.json` stays the same, so the texture has twice
  the pixels per meter. Its four images take four times the memory.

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
  no light, and neither does an orange sun without a white core: a flat disc of
  [255, 200, 100] or redder is too dark. So describe a sunset sun as white or
  pale yellow in the middle. A white cloud can still pass for a sun. A wide
  strip of white haze at the horizon that is higher than the sun's radius wins
  over any sun, which put the light 34 degrees off in one painted test. A sun
  within 20 degrees of the zenith blurs with the pole. So compare the direction
  with the panorama.

### Brighter suns from the queue

```sh
cargo run --release -p calyx_gen -- queue add sky --project sandbox sandbox/asset_sources/skies/arctic.toml
```

`sky` makes the panorama, and the developer approves `panorama.png`. The
[queue](#making-approved-assets-on-google-colab) then restores the light that the picture
lost where it is white, with UniHDR on top of Qwen-Image-Edit 2511. The new `sky.exr` and
`record.json` take the place of the old ones. The version from the PC stays usable without
Colab, and running `sky` again brings it back.

- **Sun.** It becomes a small disc that is far brighter than its glow. The PC gives the whole
  white patch one brightness of 6.
- **Colors.** Calyx shows the sky as `panorama.png`, as with the version from the PC. Only
  the white parts of the picture get the restored light, made as bright as the picture where
  the two meet. Nothing exceeds 50, the most that Calyx counts when it lights a scene with
  a sky.
- **Directional light.** It is found in the new light in the same way.
- **Approved picture.** It has to be in the stored stages of this PC. When the description,
  the `seed` or the `horizon` changed since, `queue add sky` refuses it.
- **Time.** A sky takes about 21 minutes on a T4 and 9 on an L4, and the first one on a
  machine 6 more for the setup. That is about 1 unit on a T4.
- **Memory.** The model needs about 40 GB of the machine's memory, so ComfyUI is stopped
  during a sky and started again after it.

## Modular pieces

```toml
# asset_sources/station/shell.toml, for `pieces`
grid = 2.0               # width of a wall in meters, 2 when left out
height = 2.6             # from the floor to the ceiling
thickness = 0.2          # of the walls, 0.2 when left out
door = [1.0, 2.1]        # width and height of the opening
window = [1.2, 1.0]
sill = 1.0               # from the floor to the window opening
repeats_per_meter = 0.5  # of every texture, else as the vibe says

[surfaces]               # names of texture sets
wall = "surfaces/panel"
trim = "surfaces/trim"   # posts, boards, beams and frames
floor = "surfaces/linoleum"
ceiling = "surfaces/ceiling"
outside = "surfaces/cladding"
door = "surfaces/door"   # the leaf
```

```sh
cargo run --release -p calyx_gen -- pieces --project sandbox sandbox/asset_sources/station/shell.toml
```

`pieces` builds the set with `pieces.py` in Blender in a few seconds, without an
AI model or the GPU. It writes the prefabs itself, so `import` is not needed:
`wall`, `wall_2`, `wall_3`, `door`, `door_leaf`, `window`, `window_2`,
`inner_corner`, `outer_corner`, `floor` and `ceiling`. A surface is the folder
of a `texture` asset with `color.png`, `normal.png` and `orm.png`. `record.json`
holds the records of the textures. The window glass, handles and hinges have
plain materials without textures.

Choose surfaces without seams or gaps, since the pieces bring their own panels.
The grain of a wooden trim has to run from left to right in its texture: `pieces`
turns it along each post and board. The grain of a wooden `outside` runs up.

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
- `wall_2` and `wall_3` differ from `wall` only in the part of the texture they
  show, and so does `window_2` from `window`. Use them in turn along a wall, so
  that the same piece never stands beside itself.
- A `door_leaf` closes a `door`. Make it a child of the `door`, unturned, at
  X -(door width / 2 + 0.03) and Z -(`grid` / 2 - 0.04). For the sizes above that
  is `--parent <door> --position -0.53 0 -0.96`. Its origin is the hinge, on the
  right for who looks at the closed door from inside. A yaw of 0 is closed, and
  a yaw down to -120 opens it into the room.
- Leave `floor` and `ceiling` unturned, so that their textures and beams run on.
- The posts, rail, skirting, cornice and casings stand up to 5 cm out from a
  wall's face, a window's sill 9 cm, and the ceiling's beams hang 9 cm down. None
  of them collides.
- A room that was built with older pieces takes over new ones with
  `calyx_ctl prefab update`.
- Put a second floor `height` + 0.2 m higher. The floor and the ceiling are
  0.1 m thick, and the walls cover their edges.

- Textures show unmirrored in Calyx, so another program shows them mirrored.

### Why nothing leaks

- A piece has a shell, which keeps the light out, and parts with rounded edges on
  it, which are what shows. The shell is a list of boxes that `pieces.py` adds and
  cuts. It makes a face wherever a filled block touches an empty one, so every
  shell is a closed solid without overlapping faces.
- All walls are cut at the same heights and depths. Neighbours therefore have the
  same corners at their joint, and no corner lies on the middle of another edge.
- A cell has to hold whole repeats of a texture, or `pieces` refuses the file.
  The texture then runs on in the next piece of a floor or ceiling.
- Every panel, tile and post starts its texture at another place, to the side and
  up, so a mark comes back at uneven distances and not every 2 m. The gaps between
  them hide where one texture ends. Boards that go on in the next piece keep
  theirs in place.
- A door leaf has a front that lies 3 cm over the frame on the sides and above,
  like a lid, so no light comes in there. Below it is a gap of 4 mm, which lets in
  only a sun that stands lower than about 3 degrees.
- A floor or ceiling does not share the corners of the walls. The boards inside
  and the rim on the roof cover those joints. In a doorway there is no board, so
  the floor has the corners of the door's threshold.
- A new detail is one more box in `pieces.py`. The test compares the corners,
  surfaces and texture places where walls, floors or ceilings go on in the next
  cell, and checks the boards, the rim and the doorway.

### Collision and memory

- Each prefab has box colliders. A door has one on each side of the opening, one
  above and one below, so a character walks through. A window's
  glass collides over the whole opening. What stands on the walls does not, so nothing gets caught on them. A door
  leaf has one box, which turns with it.
- All pieces are in one GLB, `<name>_mesh.glb`, whose sampler repeats the
  textures. A set of textures is therefore in GPU memory once per set of pieces,
  and not once per piece: 10.7 MiB for each 1024 x 1024 image. It is also on disk
  twice, in the GLB and in the folder of the texture.
- A wall has about 2200 triangles, a corner 4800 and a window 5600. Pieces have no levels of
  detail, so they merge into the
  [static batches](../rendering/draw-collection.md#static-batches).

## Sounds

`sfx` makes sounds on this PC. For sounds that the developer generates with ElevenLabs, use
the `/sound` skill in `.claude/skills/sound/`.

```toml
# asset_sources/station/snow_footstep.toml, for `sfx`
description = "Heavy boots walking slowly on dry crunchy snow, separate footsteps with a pause between them, close-up recording."
seconds = 10
variations = 4  # 1 when left out
seed = 1        # 1 when left out
```

```sh
cargo run --release -p calyx_gen -- sfx --project sandbox sandbox/asset_sources/station/snow_footstep.toml
```

`sfx` writes mono files, `sound-<n>.wav`, made by MOSS-SoundEffect v2.0. The
model always works on 30 s, so a short sound takes as long as a long one, about
5 minutes on an RTX 2070.

- **Variations** are separate sounds cut out of one generated sound, such as the
  steps of somebody walking. So describe the sound repeating, with pauses, and
  ask for enough seconds. Noises more than 20 dB quieter than the loudest sound
  do not count. Asked for a single step, the model made two and a half.
- **`loop = true`** makes a loop of about `seconds`, from 3 to 22.

### Takes from the queue

```toml
# asset_sources/sounds/rocket_explosion.toml, for `queue add sfx`
description = "Compact cartoon-like explosion, a hard punchy boom with a very short tail and no long rumble, clean video game sound effect, close-up, dry."
seconds = 3
seed = 1   # of the first take, and each other one has the next
takes = 4  # how many to make; 4 when left out
take = 2   # the chosen one; the first that can be used when left out
```

```sh
cargo run --release -p calyx_gen -- queue add sfx --project sandbox sandbox/asset_sources/sounds/rocket_explosion.toml
cargo run --release -p calyx_gen -- queue run
```

The [queue](#making-approved-assets-on-google-colab) makes the takes with the full weights of
the same model, in about half a minute each. The listening page plays them with their
numbers.

- **Files.** `take-<take>-<n>.wav` has every take, and `sound-<n>.wav` the chosen one, which
  the game plays. All are finished [as other sounds are](#how-sounds-are-finished).
- **Choosing.** Write the number into `take` and run `sfx`. It uses the takes from Colab for
  the same description, seed and length, and makes none on the PC, whose own model does not
  have to be installed.
- **More takes.** Raise `takes` and add the asset again. Only the new ones are made.
- **A take that cannot be used**, such as a silent one, is on the page with the reason. When
  it is the chosen one, the item fails and the game keeps the sound it had.

`queue add music` does the same with ACE-Step 1.5 XL SFT for an asset file of
[`music`](#music). The chosen take is `music.wav`, and `music` uses the takes from Colab. This
model does not choose the tempo or the key, so the asset file needs `bpm` and `key`. It has no
separate plan.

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

A finished image, sound, motion or 3D object is kept in `stages/<stage>/<hash>/` in the
Calyx Tools folder. The hash covers the prompt, seed, size or length, edges, the
input image's contents, the tool's arguments and the hashes of its files, which
`settings.json` there lists. A later run with the same ones uses it again.
Deleting `stages/` is safe for everything but music, which may come out
different afterwards, because its plan is made anew. The Blender step of a prop or person
takes up to a minute and runs every time, as do the maps, the EXR and the
finishing of sounds, in a few seconds.

## Sharing the GPU

- One GPU job runs at a time. The lock is the file
  `C:\ProgramData\calyx_gen\calyx_gen-gpu.lock`, opened so that no other process
  can open it, and on Linux `/tmp/calyx_gen-gpu.lock` with a file lock. The
  started generator holds it too, so killing `calyx_gen` does not let a second
  job start beside it.
- A job then waits until enough GPU memory is free, and names the programs
  using the GPU. It fails at once when the GPU never has so much. The limits are beside
  each tool in the code, measured on an RTX 2070.
  A 3D object waits for 3300 MiB and takes 2 to 5 minutes. How much it uses depends on
  the object: 1851 MiB for a lantern and 2951 MiB for a barrel. One from
  [Pixal3D](#pixal3d) waits for 8800 MiB, measured on an RX 9070 XT.
- Kimodo runs on the processor. Its lock, `calyx_gen-motion.lock`, is another one, so
  people can be made while a GPU job runs or waits.
- Blender does not use the GPU, and the lock is free while it works. Only the pictures of
  `motion` are drawn on it, with Workbench, which needs little memory.
- `calyx_gen` never closes another program. `photo` stops only the editor that it
  started, and holds the lock until that is closed, so no GPU job runs beside
  it.
- The sound tools are web servers. `server.rs` starts one for a single job, on a
  free port that only this PC can reach, and stops it afterwards. Windows ends
  it when `calyx_gen` is killed, through a job object, and so does
  [Linux](#linux).

## Tests

`cargo test -p calyx_gen` needs no GPU, model or internet connection.
`tests/concept.rs`, `tests/texture.rs` and `tests/sky.rs` run the commands with
a fake `ImageTool` and `GpuProbe`, `tests/sounds.rs` runs `sfx` and `music` with
fake tools that make tones, and `tests/doctor.rs` downloads from a web server it
starts itself.
`tests/model.rs` does the same for `model` and `import` with a fake `ImageTo3d`
and `MeshTool`. Its tests of `prop.py` need Blender and are ignored by
default. Run them with `cargo test -p calyx_gen --test model -- --ignored`.
`tests/build.rs` has the same two kinds of test for `measure` and `build`.
`tests/person.rs` has the same two kinds of test for `person` and for `import` of a
person. The one in Blender needs the installed MakeHuman too.
`tests/pieces.rs` and `tests/motion.rs` have the same two kinds of test for `pieces` and
`motion`.
`tests/vibe.rs` tests the style sheets and corrections, and `tests/photo.rs` tests
`photo` with a fake `calyx_ctl`, which checks whose editor gets closed.
`tests/queue.rs` runs the queue with a fake machine, so no test contacts Colab. Its fake
maps and sounds go through the real finishing steps.
