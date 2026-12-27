# Asset Generator

`calyx_gen` makes concept images, props, textures and skies from words, with
models that run on the developer's own PC. It works for any Calyx project.
Its `--help` lists the options, and it runs as
`cargo run --release -p calyx_gen -- ...`.

Code: `crates/calyx_gen/src/`.

The `/vibe` skill in Claude Code makes a whole room with it from one sentence.
Its instructions are in `.claude/skills/vibe/`, and those of its agents in
`.claude/agents/vibe-*.md`. The agents read this file for the commands.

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
# <project>/asset_sources/props/lantern.toml, for `concept`
description = "old brass oil lantern with a glass chimney"
seed = 11   # 1 when left out; each further image adds 1
images = 2  # 1 when left out
person = false  # true for someone who stands and walks, see People

[model]             # only for a prop
size = 0.35         # its longest side in meters
triangles = 4000    # the most of the detailed level, 3000 when left out
texture = 1024      # width and height of each texture, else as the vibe says, or 1024
lods = 3            # levels of detail, 1 when left out
collider = "box"    # or "hull", the convex hull, when left out
concept = 2         # which concept image to use, 1 when left out
seed = 1            # of the 3D generator, 1 when left out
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
| `texture_density` | `model`, `pieces` and `photo` |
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
   sheets. `pieces` needs no sheet, since it only takes the texture density.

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
  how many `meters` one repeat should be. A cell of `pieces` holds the nearest
  whole number of repeats.

`model-record.json` and a texture's `record.json` hold what was changed.
`<name>_review.png` shows a prop before the correction. Skies do not follow the
vibe.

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

## Props

```sh
cargo run --release -p calyx_gen -- model --project sandbox sandbox/asset_sources/props/lantern.toml
cargo run --release -p calyx_gen -- import --project sandbox sandbox/asset_sources/props/lantern.toml
```

`model` needs a `[model]` table and the concept image, and refuses an image made
from another description, seed or [vibe](#one-style) than there is now, so run
`concept` again after a change to the vibe's words or palette. TRELLIS.2 in
trellis.cpp makes a dense object from the image, and `prop.py` turns that into
the prop in Blender, on the CPU. It writes three files to the asset's folder:

- `<name>_mesh.glb`, with color, normal, and roughness and metalness textures as
  PNG. The prop stands on its origin, and each level of detail has half the
  triangles of the one before. Compare frame profiles before using
  [levels of detail](../rendering/draw-collection.md#levels-of-detail), since
  such a mesh is left out of the static batches.
- `<name>_review.png`, the front, back, side and top, and below them a
  [person](#people) standing and walking. Look at it: the checks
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

### Rejected props

`Report::faults` in `mesh.rs` rejects a prop when more than 5% of the generated
surface is in loose parts, 2% of what can be seen of it from outside is missing from the prop, 2% of the
prop is not in the generated object, or 1% of the prop has no color, 3% of a person. It also rejects an
empty object, a flat one, and an open edge or too many triangles at any level.
`model` then uses the next seed and gives up after three. The prop of an earlier run stays.

## People

```toml
# asset_sources/arctic_station/people/keeper.toml, for `concept`, `model` and `import`
description = """man, a station keeper in a short work jacket of faded orange canvas,
dark grey trousers and worn brown boots, with short brown hair and a trimmed beard"""
person = true
images = 2

[model]
size = 1.8        # their height
triangles = 30000
texture = 2048
```

The commands are those of a prop. Describe a grown person with arms and legs that
show, and what the clothes are made of and how worn they are. Leave out gloves, since
the hands get the color of the face. A dress, a long coat, a backpack or something in a
hand is not tried.

- **Three photos** come from each concept image: `concept-<n>.png` with the whole
  person in a T-pose, `concept-<n>-body.png` with a plain head, and
  `concept-<n>-head.png`, a portrait. They do not follow the vibe's words or style
  sheet, which describe things and turn a person into a doll. So the description has
  to name colors and materials that fit the vibe.
- **The prefab** has bones, a capsule as collider and an animator. The person
  stands, and walks while the animator's parameter `walking` is true:
  `animator.set_parameter(registries, "walking", AnimationParameterValue::Bool(true))`.
- **Walking** happens in place, so the game moves the object. At `walk_speed` in
  `model-record.json`, about 1.2 m/s, the feet do not slide.
- **In the editor** the person stands as in the first moment of `idle`.
- `lods` is refused, since the engine draws a skinned mesh at one level, and so is
  `collider = "box"`.
- **The face** does not move, and the eyes are painted on.

A person takes three images and two 3D objects. On an RTX 2070 that is about 2 minutes
for each concept image and 8 for `model`.

### How a person is made

`rig.py` runs in the same Blender run as `prop.py`, on the finished mesh. There are
no commands of their own for the skeleton and the clips, so a changed body never
keeps an old skeleton. Blender's Rigify is not used, because its skeleton has to be
placed by hand.

1. The head and the body are separate 3D objects. In a photo of a whole person the
   head has too few pixels, and the generator gave it no face. `prop.py` cuts the plain
   head off the body at the neck and puts the other one there, as large as in the photo.
   A smooth piece of neck covers the place where they meet.
2. The colors move toward those of the photos, because the generator makes them
   duller. The neck and the hands take their color from the face, because the photos do
   not agree about it. The vibe's palette changes nothing, since it has no skin. Roughness
   below 0.7 is raised to that, because the skin and trousers shone like plastic.
3. The head gets 40% of the triangles, and more texture for its size.
4. `rig.py` finds the joints from the shape: the crotch where the gap between the legs
   ends, or higher when wide trousers touch, the wrists where the arms are thinnest, the ankles from the feet, and the
   fingers from the hand. What does not show, such as a shoulder in a sleeve, gets the
   usual proportion.
5. Blender's automatic weights attach the mesh to the bones, and `rig.py` those of the
   fingers itself.
6. `stand` and `walk` make the clips `idle` and `walk` from the angles that hips, knees
   and feet have in studies of the human gait. The foot on the floor rolls from the heel
   to the toes without sliding, and the hips are as high as the legs allow. Free clips
   were tried first and dropped, because their knees never got straight.

`model` rejects a person whose arms are not stretched out, whose legs are not
apart, whose neck does not show, or whose feet slide more than 2 cm or sink more than 1 cm while standing.
Then it uses the next seed. The lower pictures of `<name>_review.png` show the
person standing and walking.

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
- Soft shadows put faint light on walls that run along the sun's direction, even
  in a closed room. A sun with a `light_size` of 0 puts none there.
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
- A high sun with a `light_size` puts faint light on the walls of a closed room,
  because of how [soft shadows](../rendering/shadows.md#soft-shadows) are
  filtered. Up to 1800 of 1.4 million pixels were brighter than 2 of 255 at 85
  degrees above the horizon. Hard shadows let none through.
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

A finished image, sound or 3D object is kept in `stages/<stage>/<hash>/` in the
Calyx Tools folder. The hash covers the prompt, seed, size or length, edges, the
input image's contents, the tool's arguments and the hashes of its files, which
`settings.json` there lists. A later run with the same ones uses it again.
Deleting `stages/` is safe for everything but music, which may come out
different afterwards, because its plan is made anew. The Blender step of a prop
takes about a minute and runs every time, as do the maps, the EXR and the
finishing of sounds, in a few seconds.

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
- `calyx_gen` never closes another program. `photo` stops only the editor that it
  started, and holds the lock until that is closed, so no GPU job runs beside
  it.
- The sound tools are web servers. `server.rs` starts one for a single job, on a
  free port that only this PC can reach, and stops it afterwards. Windows ends
  it when `calyx_gen` is killed, through a job object.

## Tests

`cargo test -p calyx_gen` needs no GPU, model or internet connection.
`tests/concept.rs`, `tests/texture.rs` and `tests/sky.rs` run the commands with
a fake `ImageTool` and `GpuProbe`, `tests/sounds.rs` runs `sfx` and `music` with
fake tools that make tones, and `tests/doctor.rs` downloads from a web server it
starts itself.
`tests/model.rs` does the same for `model` and `import` with a fake `ImageTo3d`
and `MeshTool`. Its tests of `prop.py` and `rig.py` need Blender and are ignored by
default. Run them with `cargo test -p calyx_gen --test model -- --ignored`.
`tests/pieces.rs` has the same two kinds of test for `pieces`.
`tests/vibe.rs` tests the style sheets and corrections, and `tests/photo.rs` tests
`photo` with a fake `calyx_ctl`, which checks whose editor gets closed.
