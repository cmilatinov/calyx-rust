# Arena kit

The models the knockout map is built from. The map's builder is
`sandbox/examples/knockout/main.rs`. Its `solids` gives each placed prop its
collider, since the prefabs have none.

A model that no map uses is deleted with its source. Git history has the
models of the first arenas, such as the sentry, the explosive barrel, the ramp
and the clay props that `calyx_model_gen` made.

## Props

The models are in `assets/game/models/props`, their materials in
`assets/game/materials/props` and their prefabs in `assets/game/prefabs/props`.
Opaque materials have `outline_style = 3`, the props' outline layer. The walls'
have 1, the terrain's, so a prop keeps its outline in front of a wall.

| Made by | Models |
| --- | --- |
| `calyx_gen`, then repainted | `barn`, `barrier_hazard`, `chicken_coop`, `drain_pipe`, `feed_trough`, `fence`, `fuel_tank`, `hand_cart`, `hay_cart`, `lamp`, `lighthouse`, `market_stall`, `orchard_tree`, `sandbag_stack`, `shipping_container`, `silo`, `tool_shed`, `tree`, `tree_large`, `water_tower`, `well`, `windmill`, `woodpile` |
| `calyx_gen`, then repainted. `tractor.py` builds a better one that the arena does not use yet | `tractor` |
| Blender scripts | `bridge`, `chimney`, `crate_framed`, `crate_large`, `depot_crane`, `depot_shed`, `farmhouse`, `greenhouse`, `hay_bale`, `hedgerow`, `powerup_heavy_hits`, `powerup_pad`, `powerup_rapid_fire`, `powerup_repair`, `powerup_turbo`, `rock_large`, `rock_medium`, `wall_long`, `wall_short`, and the windmill's sails |

`calyx_gen` makes a model from its file in `arena/` or `destructibles/`, in the
look of `vibe.toml`. `built/regen.py` gives it the map's colours and its size. The
three trees all come from `tree.toml`. The windmill's tower comes from
`windmill_tower.toml`, without sails, so that the sails can turn.

To change a prop, from the repository root:

1. Make its `.glb` in `<folder>`, with `blender -b
   --factory-startup -P sandbox/asset_sources/built/regen.py -- sandbox/assets/calyx_gen
   <folder> <name>` or with its own script in `built/`. The folder must hold every
   model of the kit, so copy the others from `assets/game/models/props` first.
2. Run `python sandbox/asset_sources/built/publish.py copy <folder> sandbox/assets`.
3. Start the editor and instantiate the changed models, which imports them.
4. Run `publish.py prefabs <folder> sandbox/assets`. It takes the sizes from
   `built/scales.json`.
5. Run the map's builder. It stops when a prop's collider leaves a gap too narrow
   for a tank.
6. If the prop breaks, cut its pieces again, as below.

### Pieces

A prop that breaks has a second model in `assets/game/models/props/broken`: itself,
cut into pieces, without textures. `built/pieces.py` cuts it, and its table `T` says
into how many pieces and how high a stump stays. The builder's `breaks` says how
much damage the prop takes. From the repository root, with
`<broken>` for `sandbox/assets/game/models/props/broken`:

1. Run `blender -b --factory-startup -P sandbox/asset_sources/built/pieces.py --
   sandbox/assets/game/models/props <broken> <name>`.
2. Start the editor twice for a new prop: the first start registers the model.
   Instantiate it, which imports it.
3. Run `python sandbox/asset_sources/built/publish.py pieces <broken>
   sandbox/assets`. It writes the prefabs in `assets/game/prefabs/props/broken`, with
   a rigid body for each piece and the whole prop's materials.

## Models of the model generator

`cargo run -p calyx_model_gen --` makes these from the parameter files in
`models/`, into `assets/generated/`:

| Model | Construction |
| --- | --- |
| `grass_tuft` | Five tapered leaves in a fan |
| `tall_grass` | A brush clump: seven thin blades, 3.2 to 3.8 m long, drooped by the grass shader |
| `aim_reticle` | A flat open ring and four ticks, light marks over a dark border, 1.66 m wide |

Both reticle materials have `outline_style = 0`.

## Materials outside the kit

`assets/game/materials/` has the materials that no model of the kit uses:
`creek_bank` on the island's banks, `pickup_yellow` and `pickup_blue` on the gun
pads, `ember` on rounds, `metal_caps` on the posts of both, and `hazard_yellow`,
`hazard_black` and `metal` on the abilities' gadgets.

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
