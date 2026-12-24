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
clicks as runtime UI elements, without an action.

## Tanks

Each tank job has its own module, and `tank.rs` holds the controller that
composes them every frame:

- `TankInput` (`tank_input.rs`) is one step of what a player asks: how long it
  lasts, throttle, steering, aim point and trigger. The hull, turret and gun
  act on it alone, so a tank can be simulated without its player's keyboard,
  mouse or camera. Only the controller reads those.
- `ComponentTankController` (`tank.rs`) builds that input, counts ammo, cooldown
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

## Multiplayer sessions

`ComponentTankSession` (`session.rs`), on the arena's Game State, hosts or
joins a session and gives every player in it a tank.

- `--host [address]` hosts, on `0.0.0.0:7777` by default, and
  `--join <address>` joins:

  ```
  CALYX_SCENE=assets/game/scenes/arena.cxscene cargo run --release -p sandbox --bin game -- --host
  CALYX_SCENE=assets/game/scenes/arena.cxscene cargo run --release -p sandbox --bin game -- --join 127.0.0.1:7777
  ```

- On every peer the scene's own tank is the local player's, with the camera,
  crosshair, HUD and fog. Other players' tanks are instances of the tank
  prefab with a `ComponentRemoteTank`, which the local input does not drive.
- The host sends the whole roster whenever a player joins or leaves. A
  player's slot in it sets their side and colour. The host also picks the
  spawn point they start at, since only it knows which are free. A point
  stays theirs until they leave. While their side has none, a player waits
  for their tank: the arena has four points, so a fifth player waits.
- A client whose host is gone drops the other tanks and returns to the main
  menu.
- A client sends the host its `TankInput` every frame, and the host drives
  that client's tank by them (`remote_input.rs`), with its own ammo, cooldown
  and reload. An input names no tank: it drives the sender's. The host clamps
  throttle and steering, refuses values that are not finite, and simulates no
  more time than has passed, plus a quarter of a second for inputs that arrive
  late.
- The host sends its match 20 times a second (`match_snapshot.rs`): every
  tank, the health of every target, the phase, the clock, the scores and the
  result. Snapshots are not resent, since the next one replaces a lost one,
  and a late one is dropped.
- A client simulates no other tank, respawn, sentry or match rule. It shows
  the others' tanks 0.1 seconds late, moving between the two snapshots around that
  time. Asking for the main menu leaves the session.
- The host alone decides kills, and sends each one to every client as a
  `SandboxMessage` (`sandbox_message.rs`), once and reliably. A client only
  adds it to its kill feeds: the counts and the result come with the
  snapshots. It refuses a kill from anyone but the host.
- A kill names a player's tank by the player's network id, because each peer
  plays its own scene's tank: that object is a different player on each peer.
  Sentries and practice targets keep their object ids.
- A client's own tank acts on each input at once (`prediction.rs`). A snapshot
  names the last input it includes. When the client predicted something else
  for that input, it takes the host's state and simulates its later inputs
  again. That counts ammo and never spawns a round.
- The host sends each shot, impact and damage as a `CombatEvent`
  (`combat_events.rs`). These are reliable. A client plays them at the time it
  shows the other tanks at, so a round leaves the barrel on its screen.
- On a client a round only flies. It disappears where it hits something, and
  the host's events bring the impact and the damage.
- A client's own round appears on the frame of the key press. The host's event
  for that shot names the input that fired it, and only gives the round its
  number. The host may fire a few inputs earlier or later than the client did.
- A target that is missing from the host's snapshot was destroyed, and goes on
  the client too.

## Combat

`combat.rs` records kill events. A projectile records its shooter, and a
lethal hit becomes a `KillEvent` passed to `record_kill`, which counts kills
and deaths on `ComponentCombatStats` and adds the kill to every
`ComponentKillFeed`. `match_rules.rs` reads those kills to end a match.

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
