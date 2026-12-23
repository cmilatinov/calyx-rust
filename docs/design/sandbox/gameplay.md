# Sandbox Gameplay

The sandbox is the tank game: tanks, sentries, rounds, fog of war, brush and a
HUD, built as project components on the engine. Its look is in
[Tank Game Visual Direction](../art/tank-game-direction.md) and its HUD in
[HUD Visual Direction](../hud-ui/visual-direction.md). Each module's rustdoc
holds its own rules; this doc keeps the ones that span modules.

Code: `sandbox/src/`.

## Input

`sandbox/assets/input.cxinput` is the sandbox's action map: `shoot` (primary
button, Space), `jump` (Space), `scoreboard` (Tab), `menu_confirm` (Enter),
and the `move_forward` (W/S) and `move_right` (D/A) axes. Menu buttons take
clicks as runtime UI elements, without an action. The rest of the map, such as
`boot` and `hook`, belongs to the [knockout prototype](#knockout-prototype).

## Tanks

Each tank job has its own module, and `tank.rs` holds the controller that
composes them every frame:

- `ComponentTankController` (`tank.rs`) reads input, counts ammo, cooldown
  and reload, and fires. It drives the hull, moves the camera
  (`tank_camera.rs`) and the crosshair, and turns the turret.
- `hull.rs` holds the hull's speed, its sweep and turn against static
  obstacles, and how it settles on the drive surfaces under it.
- `turret.rs` turns the turret towards the aim point at a fixed rate.
- `projectile.rs` holds `ComponentProjectile` (a round in flight),
  `ComponentProjectileTarget`, and the damage a hit deals. Tanks and
  sentries (`sentry.rs`) fire the same rounds through `spawn_round`.
- `health.rs` holds `ComponentHealth` and the lost-health trail its bar
  draws.
- `ComponentDriveSurface` (`drive_surface.rs`) marks the floor, ramps and
  decks tanks ride on and the cursor aims at. It is the game's own marker,
  not the engine's terrain.
- `collision.rs` decides which static colliders stop the hull and rounds;
  `vision.rs` holds the ground-plane helpers (`ground`, `flatten_xz`,
  `yaw_rotation`) beside its ground rectangles.

## Combat

`combat.rs` records kill events. A projectile records its shooter, and a
lethal hit becomes a `KillEvent` passed to `record_kill`, which counts kills
and deaths on `ComponentCombatStats` and adds the kill to every
`ComponentKillFeed`. Networked kills are meant to enter through the same
`record_kill`. `match_rules.rs` reads those kills to end a match.

## Combat effects

`combat_vfx.rs`:

- The tank and sentry share a signal-amber shell, a muzzle burst and
  world-space smoke. Hits spawn additive sparks on targets or alpha-blended
  dust on static cover.
- A `ComponentCombatEffectLifetime` follows each round with its trail emitter,
  stops emission when the round disappears, and deletes the emitter after the
  last particles drain. One-shot emitters also expire; the particle
  simulation drops their GPU state.
- Rounds reuse the approved look-dev sphere and emissive materials, with a
  round head and a narrow luminous tail; visual children compensate the
  physics root scale.
- `ComponentCombatPalette` selects the scene's `MapPalette`
  (`map_palette.rs`, the palette enum model generation also uses): Sunny
  (default), Sunbaked or Moonlit signals. Moonlit uses its weaker shell
  amber and reduced shell/muzzle lights, independently of sodium lamps. Damaging hits use a
  brighter, briefly sustained streak burst in every palette.

## Collision groups

`collision.rs` defines the sandbox's groups: `HULL_GROUP` (1), `ROUNDS_GROUP`
(2), `SIGHT_GROUP` (3) and `BRUSH_GROUP` (4).

- The hull's sweep and turn, a round's flight and arena sight each ask with
  their own groups (`HULL`, `ROUNDS`, `SIGHT`), so a static collider stops
  only what it is a member of; a default collider is a member of all of them.
- `TANK_BLOCKER` stops the hull alone, for water: rounds, the cursor aim
  (drive surfaces only), sentry rounds, fog of war and the minimap's sight
  cross it.
- `BRUSH` is a member of `BRUSH_GROUP` only and interacts with nothing, for
  the volumes of brush patches.

The engine side of groups is in [Physics](../engine/physics.md#collision-groups).

## Openings in the arena

A gap between two pieces of cover, or between cover and the border, the
creek's banks or a bridge's rails, is at least 2.8 m wide or at most 0.5 m.
The hull's 1.5 m by 2 m collider turns in a 2.5 m circle, and 0.3 m is the
margin. `every_opening_in_the_arena_fits_a_tank_or_is_closed` in
`sandbox/tests/feature_regressions.rs` lists every opening of the arena in
between, except onto a nook smaller than the hull's footprint. Run it after
moving anything in `remake_arena`.

## Brush

`ComponentBrush` (`brush.rs`) is a tall-grass patch whose shape is the
primitive colliders on it and its descendants, in the `BRUSH` collision
group, which stops no tank, round or sight.

- A tank in a patch is hidden from every side and sentry outside it,
  `TeamVision::concealed` and `sees_unit` carrying the rule to fog, health
  bars, damage numbers and minimap blips. Tanks in the same patch see each
  other.
- Firing from a patch reveals the shooter for the patch's `reveal_time`
  (`ComponentBrushReveal`).
- The patch's grass is a `ComponentFoliage` of `tall_grass` clumps drawn with
  the engine's [grass](../rendering/grass.md) shader. The reveal rules live
  here, in `grass_benders`: every frame the first patch hands the scene's
  `ComponentGrassField` the tanks the local player sees as benders (never a
  tank fog hides), each bending the grass within `BEND_RADIUS`. The player in
  brush and the tanks it sees in the same patch also get a fade radius of
  `REVEAL_RADIUS`, so the grass round them turns truly transparent.

## Track marks

`ComponentTrackMarks` (`track_marks.rs`): tanks give the scene's terrain the
component when play starts.

- Each frame it stamps the two treads of every tank that moved on the terrain
  (not on a bridge or deck, and not while fog hides it) into a byte-per-texel
  field over the terrain's rectangle, 8 texels a metre by default.
- The prints keep the grousers still on the ground as a tread rolls, and
  turning in place sweeps them round into scuffs.
- Every 0.25 s each tile of 32 by 32 texels holding marks fades by what the
  time is worth, so a print is gone after `fade_time`. Only the tiles stamped
  or faded that frame are written to the texture (`Texture::writable_rgba8`
  and `write_rgba8`), and a faded tile drops out, so the cost follows the
  fresh marks, not the distance driven.
- The terrain draws a copy of its material (`Material::duplicate`) whose
  ground `marks_texture` is that texture, tinted per map palette, so the
  material asset itself never changes ([Terrain](../rendering/terrain.md#ground-shader)).

## Vision

`vision.rs` decides what a side sees and fogs the rest; it writes the fog of
war sight every frame (`vision/sight.rs`), whose rendering is in
[Post-Processing Architecture](../post-processing/architecture.md#fog-of-war).

## HUD

`ComponentTankHud` (`hud.rs` and `hud/`) draws health, weapon, a minimap drawn
from world positions, the kill feed, the menu, and a scoreboard while the
`scoreboard` action is held. The menu's buttons are runtime UI elements whose
clicks its update reads with `Input::hud_clicked`, as
[HUD / Runtime UI Behavior](../hud-ui/runtime.md#click-handling) describes.

## Knockout prototype

`poise.rs` and `poise/` are a throwaway prototype (#610): a Smash-style
knockout meter with ring-outs, guns, abilities, bots and team domination. It
works only on tanks carrying its components, so the arena is unchanged.
`poise.rs`'s rustdoc maps its modules.

- `cargo run -p sandbox_authoring --example poise_arena` writes the domination
  match on the arena, `assets/game/scenes/poise_arena.cxscene`, and the tank
  prefab. It copies `arena.cxscene`, so run it again after `remake_arena`. The
  border wall's outline becomes a coast: the wall goes, and the sea lies past it.
- `--example poise_domination` writes the match on a small deck, and
  `--example poise_poc` the first test arena, against one bot.
- On the arena, a tank is out as soon as it touches water. The ground's collider
  is a triangle mesh cut at the shores, so whatever is not ground is water.
- Bots find their way with `poise/nav.rs`, a grid over the drive surfaces
  sampled when the match starts. How hard they are is in the Dummy Driver's
  fields: `ability_pause`, `burst_time`, `burst_pause`, `aim_error`,
  `dodge_skill` and `recover_skill`.
- `poise/drive.rs` is the quick driving: a tank goes the way its keys point on the
  screen and its hull swings round after it, tail first when that is the shorter
  turn. It saves up two dodges, and the air boost spends one. T switches every
  tank between this and the old driving. The values are on the Quick Drive
  component, and the bots drive slower than the player.
- Every hit goes through `strike`, so all share one knockback curve:
  `base * exp(knockback_growth * percent)`, capped at `knockback_cap`.
- A shot that would have hit in the first `dodge_perfect_window` seconds of a
  dodge goes back at its shooter and refills the dodger's gun. When the player
  does it, the game slows down for `perfect_slow_time` real seconds. The rail beam
  stops at the dodger and is sent back once.
- A tumbling or hooked tank that runs into cover goes through `slam`: percent by
  impact speed, counted once per contact, and a bounce.
- The rail gun and the rocket launcher come from `ComponentGunPickup`s, with
  limited shots that a knockout or the reset takes away. Only the domination
  scenes have pickups.
- `poise/gadgets.rs` holds the player's second set of abilities. Bots do not use
  them. A bounce pad throws every tank, and a passed-on sticky bomb hurts whoever
  carries it, its owner too. The others affect enemies only.
  The swap orb and the ground slam work out of a tumble.
- A swap trades positions and what the tanks were doing there, so whoever takes
  a tumbling tank's place falls on in it.
- A raised wall is a fixed collider like the arena's cover. The bots' grid does not
  know it: they steer round it by its distance.
- Its keys: 1 to 4 choose the gun, E kicks with the boot, Q or the secondary
  button holds the hook, Shift (or Z) dodges and boosts back while tumbling, Ctrl
  (or C) anchors, R drops a mine, F throws the gravity well, G shoots the swap
  orb, V puts a bounce pad down, X slams the ground, B raises a wall, 5 ties two
  enemies together, 6 throws a sticky bomb, T switches the driving and
  Backspace resets.
