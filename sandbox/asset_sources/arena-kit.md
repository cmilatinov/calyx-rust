# Arena kit

The 30 models the knockout map is built from. They follow
[the concept sheet](../../docs/design/art/concept-sheet.png). Each has one
parameter file in `models/`, a mesh per part in `assets/generated/models/` and
a prefab in `assets/generated/prefabs/sunny/`. Regenerate them from the
repository root with `cargo run -p calyx_model_gen --`, which finds the newest
installed Blender. Palette roles and construction rules are in
[the direction guide](../../docs/design/art/tank-game-direction.md).

A model that no map uses is deleted with its parameter file. Git history has the
models of the first arena, such as the sentry, the explosive barrel, the ramp
and the platform.

## Wall modules

Walls stand on a **1 metre** grid. Their pivots are at ground level, and they
are 1.6 m high and 1.2 m thick. Open connection faces share one rounded profile
with a 0.12 m bevel, which
`every_tileable_wall_open_end_has_the_same_exported_contact_profile` checks. The
bevel leaves a narrow seam where two pieces meet, as in the concept sheet.

Coordinates are `(x,z)` relative to the root, before yaw rotation.

| Model | Open connection centres | Collider |
| --- | --- | --- |
| `wall_short` | `(-1,0)`, `(1,0)` | Box, 2 x 1.6 x 1.2 m |
| `wall_long` | `(-2,0)`, `(2,0)` | Box, 4 x 1.6 x 1.2 m |
| `wall_corner` | `(3,0)`, `(0,3)` | Two arm boxes; keep the inner corner open |

Rotate a module by multiples of 90 degrees and place the next one so that their
connection centres coincide. A long module replaces two short ones without
moving either outer connection.

## Other models

The kit's prefabs have no colliders. The knockout scene's builder
(`sandbox_authoring/examples/knockout.rs`, `solids`) gives each placed piece its
own.

| Models | Construction |
| --- | --- |
| `barrier_hazard` | Rounded Jersey body, wide foot, two lifting loops, clipped diagonal stripes on both sloping sides and a plain roof |
| `crate_framed`, `crate_large` | 1.1 m and 1.65 m slatted timber boxes with diagonal braces and silver corners |
| `rock_medium`, `rock_large` | Faceted rocks, 1.45 and 2.05 m wide, with grass at the base |
| `tree`, `tree_large` | A layered crown, and a large uneven crown over visible branch forks |
| `orchard_tree` | A low, broad fruit tree about 2.7 m high, hung with red fruit |
| `hedgerow`, `hay_bale`, `fence`, `feed_trough` | Farm cover and furniture |
| `barn`, `silo`, `windmill`, `water_tower` | Farm landmarks, 6.5, 11.8, 11.9 and 9.7 m high |
| `chimney`, `roof_ruin` | The ruined farmhouse, with two `wall_corner`s |
| `depot_shed`, `fuel_tank`, `tractor` | The supply depot |
| `bridge` | A timber bridge whose rails stop tanks |
| `lamp` | A post and a framed warm lantern with a pyramidal cap |
| `sandbag_stack` | Three staggered rows of soft bags, 1.27 m high |
| `grass_tuft` | Five tapered leaves in a fan |
| `tall_grass` | A brush clump: seven thin blades, 3.2 to 3.8 m long, drooped by the grass shader |
| `aim_reticle` | A flat open ring and four ticks, light marks over a dark border, 1.66 m wide |

Every opaque prop material has `outline_style = 3`, the props' outline layer.
Walls use 1, the terrain's, and both reticle materials use 0.

## Materials outside the kit

`assets/game/materials/` has the materials that no model of the kit uses:
`creek_bank` on the island's banks, `pickup_yellow` and `pickup_blue` on the gun
pads, and `ember` on rounds.

## Ground

`python sandbox/asset_sources/ground/ground_detail.py sandbox/assets/generated/ground`
draws the two detail textures of the ground's material. The scene's builder
paints the masks and the heightmap.

## Brush patches

Tall-grass brush (`sandbox/src/brush.rs`) is placed as patches, the prefabs in
`assets/game/prefabs/brush/`. A patch is an object with the **Brush** component
and child volumes in the `BRUSH` collision groups (memberships 8, filter 0) that
stop no tank, round or sight. It is the union of its volumes, turned boxes and
upright capsules 2 m high, so its outline need not be a rectangle.

Its grass stands one `tall_grass` clump to each cell of an even 0.9 m grid whose
clump area lies wholly inside the outline. Each cell is a child with a
**Foliage** of exactly one clump, placed at random in its area and casting no
shadow. The clumps are instances, not game objects, so a patch draws in a few
instanced draws.

The Arena carries the scene's **Grass Field**, whose wind and bend the grass
shader reads. The brush hands it the tanks moving through the grass every frame.
