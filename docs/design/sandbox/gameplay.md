# Sandbox Gameplay

The sandbox is the tank game: tanks, sentries, rounds, fog of war, brush and a
HUD, built as project components on the engine. Its look is in
[Tank Game Visual Direction](../art/tank-game-direction.md) and its HUD in
[HUD Visual Direction](../hud-ui/visual-direction.md). Each module's rustdoc
holds its own rules; this doc keeps the ones that span modules.

Code: `sandbox/src/`.

The game's only scene is the [knockout prototype](#knockout-prototype)'s. The
first arena was removed. It had the main menu, the lobby, the online sessions,
the sentries and the first HUD. Their code is still here to build on, and
the tests run it in a small match scene, `sandbox/tests/match_scene/`. Where
this doc says "the arena", it means that first one.

## Input

`sandbox/assets/input.cxinput` is the sandbox's action map: `shoot` (primary
button, Space), `jump` (Space), `scoreboard` (Tab), `menu_confirm` (Enter),
`restart_match` (R),
and the `move_forward` (W/S) and `move_right` (D/A) axes. Menu buttons take
clicks as runtime UI elements, without an action. The rest of the map, such as
`dodge` and `ability_1`, belongs to the [knockout prototype](#knockout-prototype).

R starts the match over at once, also from its results (`restart.rs`), with the
targets and sentries it began with. It does nothing in a multiplayer session:
the copies have new ids, which clients would not know. A rematch keeps the
targets as they are.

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
  CALYX_SCENE=<a scene with a session> cargo run --release -p sandbox --bin game -- --host
  CALYX_SCENE=<a scene with a session> cargo run --release -p sandbox --bin game -- --join 127.0.0.1:7777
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
  snapshots.
- A client takes the roster, the match, the shots and the kills from the host
  alone (`receive_from_host`). The server lets the owner of a network object
  send to every peer, so these could also come from another client.
- A kill names a player's tank by the player's network id, because each peer
  plays its own scene's tank: that object is a different player on each peer.
  Sentries and practice targets keep their object ids.
- A client's own tank acts on each input at once (`prediction.rs`). A snapshot
  names the last input it includes. When the client predicted something else
  for that input, it takes the host's state and simulates its later inputs
  again. That counts ammo and never spawns a round.
- The host sends each shot, impact, damage and kill as a `CombatEvent`
  (`combat_events.rs`). These are reliable. A client plays them at the time it
  shows the other tanks at, so a round leaves the barrel on its screen.
- On a client a round only flies. It disappears where it hits something, and
  the host's events bring the impact and the damage.
- A client's own round appears on the frame of the key press. The host's event
  for that shot names the input that fired it, and only gives the round its
  number. The host may fire a few inputs earlier or later than the client did.
- A practice target or sentry that is missing from the host's snapshot was
  destroyed, and goes on the client too, also on one that joins afterwards. A
  match reset brings none back and heals none, on the host or a client.

## Combat

`combat.rs` records kill events. A projectile records its shooter, and a
lethal hit becomes a `KillEvent` passed to `record_kill`, which counts kills
and deaths on `ComponentCombatStats` and adds the kill to every
`ComponentKillFeed`. `match_rules.rs` reads those kills to end a match.

A round hits a sphere around its target. A tank stands on its origin and its
rounds fly 1.6 m above the ground, so its `hit_height` raises the sphere to the
middle of the tank. Practice targets and sentries stand higher and need none.

## Combat effects

`combat_vfx.rs`:

- The tank and sentry share a signal-amber shell, a muzzle burst and
  world-space smoke. Hits spawn additive sparks on targets or alpha-blended
  dust on static cover.
- A `ComponentCombatEffectLifetime` follows each round with its trail emitter,
  stops emission when the round disappears, and deletes the emitter after the
  last particles drain. One-shot emitters also expire; the particle
  simulation drops their GPU state.
- Rounds are a sphere in the emissive `game/materials/ember`, with a
  round head and a narrow luminous tail; visual children compensate the
  physics root scale.
- Damaging hits use a brighter, briefly sustained streak burst.

## Combat sounds

`combat_sounds.rs`. The arena's Game State object has a `ComponentCombatSounds`
with the clips and how loud each is. A scene without one is silent, and so is a clip that is
not set. The knockout match's Domination object has one with only the rail gun's sounds.

- `spawn_shot` and `spawn_impact` note the shot or hit they show, and
  `record_kill` notes the end of its victim. The component plays what was noted
  at its next update, because only an update hook reaches the audio. Clients get
  all three as a `CombatEvent`, so they hear a kill with its hit.
- The local player's tank has the scene's audio listener. It stays where it was
  destroyed until it respawns, and so does what the player hears.
- Shots, hits and kills are heard from where they happen, whether fog hides
  them or not. A shot carries across the whole arena.
- The reload sound is as long as a reload and starts with it. Only the local
  player's own is heard. It stops when the tank is destroyed, which holds the
  reload, and plays again, faster, when the reload goes on after the respawn with at least
  half of it left.
- The rail gun's `rail_charge` starts with its charge and is as long as one, so
  `rail_shot` follows it without a gap. It stops when the charge is
  dropped, waits while a block holds the charge, and slows with slow motion. Both are cut
  from one mix, so they share `rail_volume`.
- Each kill plays the next of the three `destroyed` clips, and later ones the
  third. The streak ends when the killer is destroyed or another match begins.
  A sentry's kills and those of one's own side always play the first.
- Each tank has an idle and a moving loop on two child objects. Both play all
  the time, and the tank's speed moves the volume from one to the other. They
  are silent while the tank is destroyed, while combat is paused, and while fog
  or brush hides it. They fade with the tank as it comes into sight.

## Menu, match and music sounds

`match_sounds.rs`. The arena's Game State object has a `ComponentMatchSounds`
with the clips.

- `choose` in `hud.rs` plays the click, in the UI volume group, so Enter and
  every button have it whatever they look like. Quit leaves play after its click,
  since leaving ends every sound.
- The start and end sounds play when the Game State goes to `Playing` and from
  there to `GameOver`. Leaving a match early has no end sound, and joining one
  under way has no start sound: a client sees its Game State go to `Playing`
  then too, with a match that has gone on for longer than a second.
- The menu track plays on the main menu and in the lobby, the match track
  during a match and under its results. They crossfade.
- The tracks are recorded louder than the effects, so `project.toml` starts the
  Music volume at 5%.

## Collision groups

`collision.rs` defines the sandbox's groups: `HULL_GROUP` (1), `ROUNDS_GROUP`
(2), `SIGHT_GROUP` (3), `BRUSH_GROUP` (4) and `PIECES_GROUP` (5).

- The hull's sweep and turn, a round's flight and arena sight each ask with
  their own groups (`HULL`, `ROUNDS`, `SIGHT`), so a static collider stops
  only what it is a member of; a default collider is a member of all of them.
- `TANK_BLOCKER` stops the hull alone, for water: rounds, the cursor aim
  (drive surfaces only), sentry rounds, fog of war and the minimap's sight
  cross it.
- `LOW_COVER` stops the hull and rounds but not sight, for cover a tank sees
  over.
- `BRUSH` is a member of `BRUSH_GROUP` only and interacts with nothing, for
  the volumes of brush patches.
- `PIECES` is for the pieces of broken props. They land on what stands still, and
  meet no tank and no other piece.

The engine side of groups is in [Physics](../engine/physics.md#collision-groups).

## Obstacles

The knockout scene's builder places each obstacle as an instance of a kit
prefab and gives it colliders of its own. `vision.rs` tells walls and cover from other
colliders by their names, and the minimap outlines both. One of them blocks
sight when its collider is in `SIGHT_GROUP`. The builder takes cover lower than
1.5 m, and the water tower on its legs, out of that group (`LOW_COVER`). Lamps
and trees are props: they stop tanks but block no sight.

## Brush

`ComponentBrush` (`brush.rs`) is a tall-grass patch whose shape is the
primitive colliders on it and its descendants, in the `BRUSH` collision
group, which stops no tank, round or sight.

- A tank in a patch is hidden from every side and sentry outside it,
  `TankVision::concealed` and `sees_unit` carrying the rule to fog, health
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
  ground `marks_texture` is that texture, with one tint, so the
  material asset itself never changes ([Terrain](../rendering/terrain.md#ground-shader)).

## Vision

`vision.rs` decides what a tank sees (`TankVision`) and hides the units, rounds
and effects the player's tank does not. Teammates share no sight: each tank, bots
included, sees only by itself. The player's teammates are always drawn. `vision/line_of_sight.rs` holds the one
implementation of sight over the ground: the blocks (`GroundRect`), the
arena's border (`SightBorder`), whether a line is clear (`clear_line`) and how
far a ray reaches (`reach`). `TankVision`, the drawn fog and the minimap's
light all trace their lines there, and the fog's shader repeats its rules on
the GPU. Change both together. A test in `fog_of_war/pass/tests.rs` compares the
drawn fog with `TankVision`.

The local player's HUD, `ComponentTankHud` or `ComponentPoiseHud`, keeps the
fog's state (`PlayerFog`) and runs it once a frame in `update_fog`, which reads the
arena once. Whatever else asks what a tank sees in that frame, the bots included,
shares that read through `tank_vision`.

### Fog of war

`FogOfWarPass` (`vision/fog_of_war/pass.rs`) is an `Ldr` post-process pass
that darkens what a side cannot see, by the world position of the surface each
pixel shows. `plugin_main` registers it as a [project
pass](../post-processing/architecture.md#project-passes). It runs while the
settings hold a `ComponentFogOfWar` (`vision/fog_of_war.rs`) whose `sight` is
set, which it never is in edit mode. It reads `SceneInput::Depth` and records
one full-screen pass (`sandbox/assets/game/shaders/fog_of_war.wgsl`).

- **Sight**: what the player sees is game state, not a look. The component's
  `color` and `opacity` are authored on the volume like any effect, while
  `sight` (`FogOfWarSight`) is runtime state, `#[serde(skip)]` and
  `#[reflect_skip]`, that the player's HUD writes into the volume's
  component every frame (`vision/sight.rs`); settings resolution copies it in
  place with the rest of the effect, reusing its storage.
- **Viewers and blockers**: a sight is a list of `FogOfWarViewer`s, each a
  ground position `(x, z)`, a distance fade (`fade_start`, `fade_end`, and
  `fade_curve` `k`: `1 - (e^(k t) - 1) / (e^k - 1)` over the fade, linear at
  0) and a `weight` from 0 to 1 that scales its sight, so a tank joining or
  leaving the side fades its sight in or out; and a list of `GroundRect`s,
  ground rectangles (a centre and two half axes, so turned footprints are
  exact) that block sight. A viewer sees a ground point, as much as its fade
  and weight leave, when the line from the viewer to it leaves no blocker
  before reaching it into open ground: sight carries on through the run of
  blockers it meets that overlap or touch, within `TOUCHING` (5 cm), so a
  blocker in sight and the blocks it touches are lit, and only the ground past
  the run's far side is in shadow. A point within `EDGE` (5 mm) past the side
  a line leaves a blocker by still counts as on the blocker: every pixel of a
  wall's face rebuilds from depth to the footprint's edge, give or take the
  depth's rounding, so without that margin a face turned from the viewer came
  out lit or fogged row by row and flickered as the camera or a viewer moved.
  The side sees a point as well as its best viewer does.
  `FogOfWarSight::visibility` holds the same rules on the CPU for the tests.
- **Border**: a sight may carry a `SightBorder`, the wall round the playable
  area as two closed rings on the ground, its `inner` and `outer` faces (an
  empty ring means no border). The wall blocks sight as one blocker does, with
  no joints at its bends: a line of sight that leaves the area into the wall
  sees the wall, faces and top, but nothing past it, whether it comes back
  into the area through the wall's other side, as past a cove's point, or
  carries on out past the outer face; ground outside the outer face is never
  seen, and a viewer outside the inner face sees nothing. A line is stopped
  when it crosses the outer face, or crosses the inner face twice more than
  `SightBorder::REENTRY` (1 mm) apart, before its point; a crossing of an edge
  its point lies within `EDGE` of does not count, so a point on either face is
  on the wall give or take the depth's rounding. Drawn across a gap in the
  wall, such as where water leaves the area, the rings close it to sight.
  `SightBorder::blocks` holds the rule on the CPU, and `SightBorder::reach`
  gives how far a ray sees past it, for the minimap. `arena_geometry` gives
  the border instead of blockers for the wall's own solids, so the overlapping
  blocks at the wall's bends, and two stretches of wall running close
  together, leave no slivers of sight between them.
- **Exact, antialiased shadow sides**: lines of sight are traced per pixel,
  not looked up from rays, so a shadow's side is the exact line from the
  viewer past a blocker's corner and moves smoothly as the viewer does, with
  no ray spacing to snap to. Each pixel traces four lines, to the rotated-grid
  points `FogOfWarSight::PIXEL_SAMPLES` across its own ground footprint, and
  takes their mean (`FogOfWarSight::pixel_visibility`): a hard side covers
  part of the pixel, so it is antialiased at the pixel's scale without being
  softened. The footprint is the ground step to the neighbouring pixels,
  rebuilt from their depth, taking the shorter of the steps ahead and behind
  on each axis, so a pixel on a silhouette steps along its own surface rather
  than onto the ground behind it.
- **Depth**: each pixel's world position is rebuilt from the scene depth
  (`camera_view_position`, then `view_to_world`), and its fog comes from its
  ground position. A wall a viewer sees is lit up to its top, while ground in
  its shadow stays dark wherever it lands on screen, including behind the
  wall's top in a tilted view. The sky lies at the far plane and is fogged by
  that far point.
- **Data and cost**: the viewers and blockers go to the GPU each frame in
  storage buffers, 32-byte viewers (`GpuViewer`) and 32-byte blockers
  (`GpuBlocker`: the centre, the rows of the matrix to the blocker's local
  space and their lengths), each holding at least one element; a flat blocker
  is left out. Each viewer's surroundings split into `SIGHT_SECTORS` (64)
  equal angular sectors, and a sector table lists, per viewer and sector, the
  blockers whose angular span seen from the viewer (the circle around the
  blocker's corners, widened by `TOUCHING`) overlaps it; a viewer within that
  circle sees the blocker in every sector. Each pixel loops over the viewers
  whose fade reaches one of its samples, and for each over the blockers of the
  sectors its four lines lie in (those within `asin(spread / reach)` of the
  line to its centre, every sector close to the viewer), reading each once for
  its four lines: a blocker whose footprint, widened by the samples' spread,
  misses the line to the pixel's centre is skipped, and the rest are traced
  four lines at a time in `vec4` lanes. A line of sight only meets blockers of
  its own sector, so the sectors change no pixel; they spare each pixel the
  blockers in other directions. `near_blockers` hands over only the blockers
  within reach of a viewer's faded-out range. The border's edges go in a third
  buffer (`GpuEdge`: the two ends, the inner face's edges first,
  `inner_edge_count` of them, then the outer face's), and the sector table
  lists, beside each sector's blockers, the edges whose angular span seen from
  the viewer (the angle between the directions to its ends, the short way
  round) overlaps it, leaving out edges beyond the viewer's faded-out range;
  viewers outside the border are left out. Each pixel tests the edges of the
  sectors its four lines lie in before the blockers, four lines at a time, and
  skips the blockers for lines the border already stops. In the sandbox arena
  (one tank, a vision range of 15 m faded out 12 m further) at 1920x1080, the
  pass took about 1.1 ms of GPU time testing every blocker in reach and about
  0.75 ms with the sectors.
- **Colour**: the pixel mixes towards the sRGB `color` by `opacity * (1 -
  seen)` in sRGB-encoded colour, as a translucent overlay drawn over the image
  in egui would, and alpha passes through. A pixel the side sees fully is
  returned unchanged.
- **Order**: after the ink outlines, as a project's `Ldr` pass follows the
  engine's, so lines in unseen ground darken with it, and before FXAA, whose
  stage comes after `Ldr`. Being a chain pass, it fogs the scene and not the
  HUD the game view draws over it, nor the editor overlays. Every view of the
  scene goes through it, so the editor's scene view fogs too while a sight is
  set.
- **Blending**: colour and opacity blend as usual and fade in from opacity 0;
  the sight is game state, so it switches to the volume's at 0.5 and a volume
  without one keeps the sight below.
- **Tests**: `fog_of_war/pass/tests.rs` draws depth it knows and checks each
  pixel against the CPU rules and against `TankVision`, and checks the packing
  and the shader's layout. `fog_of_war/tests.rs` checks the CPU rules, what is
  saved and the blending.

## HUD

`ComponentTankHud` (`hud.rs` and `hud/`) draws health, weapon, a minimap drawn
from world positions, the kill feed, the menu, and a scoreboard while the
`scoreboard` action is held. The menu's buttons are runtime UI elements whose
clicks its update reads with `Input::hud_clicked`, as
[HUD / Runtime UI Behavior](../hud-ui/runtime.md#click-handling) describes.

Cards, lists, buttons, scores and tiles are engine elements, built in
`hud/pieces.rs`. `Painter` in `hud/paint.rs` draws only what no engine element
does: shadows, rings, what is on the minimap, and what is placed over tanks and
the ground.

The main menu's sliders set the Master, Music, Effects and UI volumes. They are
saved for the player in `Tank Arena/volumes.toml` in the system's settings
folder (`%APPDATA%` on Windows), which the HUD loads in its first update, also
in the editor's Play mode. Without the file, or with a damaged one, the
project's volumes stay.

## Knockout prototype

`poise.rs` and `poise/` are a throwaway prototype (#610): a Smash-style
knockout meter with ring-outs, guns, abilities, bots and team domination. It
works only on tanks carrying its components.
`poise.rs`'s rustdoc maps its modules. Its HUD, `poise/hud.rs`, is built from the
same pieces as the arena's. Its scene starts in the match, without the menu and
the lobby.

- `cargo run -p sandbox --example knockout` writes the domination
  match, `assets/game/scenes/knockout.cxscene`, and the tank prefab. The map is
  its own: four islands of about one size, each with a theme. The west team's is
  a farm, the east team's a depot, the north one a barnyard and the middle one a
  windmill in an orchard. It starts from the scene it wrote last: it
  keeps its sky, light and tall grass, and makes the rest anew.
- Its props are the prefabs in `assets/game/prefabs/props`. How their models are
  made is in [Arena kit](../../../sandbox/asset_sources/arena-kit.md). The
  windmill's sails turn with `ComponentSpin` (`sandbox/src/spin.rs`).
- One set of outlines makes the ground's collider and height, the banks and the
  water's `land`, so they cannot drift apart. Every prop has a box as big as it
  is drawn, except the crane's arm and the windmill's sails, which are over the
  tanks and stop nothing. The generator stops when a prop hangs over the water, stands in a lane
  or a zone, or leaves a gap too narrow for a tank.
- On this map, a tank is out as soon as it touches water. The ground's collider
  is a triangle mesh cut at the shores, so whatever is not ground is water.
- Fog of war and brush hide enemy tanks here as in any arena, with their
  meters, tells, rounds, mines and other gadgets. A tank's team is
  its `ComponentKnockout::team`. Guns, the hook, the boot, the gravity well, the
  sticky bomb and the ground slam reveal a tank in brush. Dropping a mine and dodging do not, and the
  dust and flashes of a hidden tank stay hidden with it (`give_away`). The hook, the swap,
  the tether and the bots pick only enemies the tank itself sees.
- Bots find their way with `poise/nav.rs`, a grid over the drive surfaces
  sampled when the match starts. How hard they are is in the Dummy Driver's
  fields: `ability_pause`, `burst_time`, `burst_pause`, `aim_error`,
  `dodge_skill` and `recover_skill`.
- `poise/drive.rs` is the quick driving: a tank goes the way its keys point on the
  screen and its hull swings round after it, tail first when that is the shorter
  turn. It saves up two dodges, and the air boost spends one. The values are on
  the Quick Drive component, and the bots drive slower than the player.
- Small props break (`poise/breakable.rs`, #195). The builder's `breaks` lists
  them and the damage each takes, in the guns' own damage. Stone walls, rocks,
  bridges, buildings and landmarks do not break.
  - Rounds, the rail beam, rockets and the ground slam damage props, whoever
    fired. So does a thrown tank, by its speed. It goes on through a prop that it
    breaks, a little slower and unhurt, and slams into one that holds. A launch
    damages each prop once, since one contact lasts for several frames.
  - A broken prop's look is hidden and its colliders are disabled, so sight, the
    minimap and rounds pass at once. The bots' grid samples the ground there anew.
  - It falls apart into its prefab in `game/prefabs/props/broken`. The pieces lie
    for a few seconds and sink into the ground. A tree's stump and a lamp's foot
    stay. When too many pieces lie about, the oldest sink early.
  - A reset brings every prop back. Nothing else does.
- Every hit goes through `strike`, so all share one knockback curve:
  `base * exp(knockback_growth * percent)`, capped at `knockback_cap`.
- A shot that would have hit in the first `dodge_perfect_window` seconds of a
  dodge goes back at its shooter and refills the dodger's gun. When the player
  does it, the game slows down for `perfect_slow_time` real seconds. The rail beam
  stops at the dodger and is sent back once.
- A tumbling or hooked tank that runs into cover goes through `slam`: percent by
  impact speed, counted once per contact, and a bounce.
- The rail gun and the rocket launcher come from `ComponentPickup`s, with
  limited shots that a knockout or the reset takes away.
- A `ComponentPickup` gives a gun or a powerup (`poise/powerups.rs`, #197).
  Their values are on the tank's Tank Powerups component:
  - Turbo raises a tank's top speed by a share, the bots' too.
  - Heavy hits multiplies the knockback on enemies, up to the cap. It leaves
    the damage alone, and the tank's own blast on itself. `strike` applies it
    to every hit but those with `passed_on`: a thrown tank that runs into
    another flew faster for it already.
  - Rapid fire runs the clocks of the reloads and the waits between shots
    faster, but not the rail gun's charge.
  - Repair lowers the meter at once. Nothing else but a knockout does. A tank
    at 0% leaves it there.
- The timed powerups run side by side. Taking one again restarts its time, and
  a knockout or the reset ends them all. Only the player's own HUD shows the
  time left.
- A tank with a timed powerup has a light and a thin ring in the powerup's
  colour (`Powerup::glow`). Several powerups share the one ring in equal parts.
  The light is a child of the tank, and the HUD draws the ring only round a
  tank that shows, so fog and brush hide them with it.
- A pickup with `random_powerup` draws its powerup when the match starts or
  resets, and draws the next one as soon as a tank takes it, so the HUD can show
  it during the wait. Children with a `ComponentPowerupModel` show only for
  their powerup. The seed is the game's time, so a game without a window always
  draws the same.
- Bots go for a powerup as they do for a gun, within `pickup_reach`, and leave
  Repair at 0%.
- A tank has three ability slots, on its Tank Abilities component. The player
  starts with the hook, the boot and the block, and changes them while testing
  (`poise/loadout.rs`).
- The block is a shield held up. It takes every hit in the tank's place, wears down
  while up and with each hit, and grows back while down. Worn through, it is
  gone for `block_broken_time`. A blocking tank stands still and cannot shoot,
  but may dash out. The hook goes through a block.
- A match ends at `target_score`, or after `time_limit` seconds for the side ahead.
  A tie then goes on until one side leads.
- `poise/tally.rs` records who hit whom, for the hit markers, the kill feed and
  the end screen.
- `poise/gadgets.rs` holds abilities that only the player uses, not the bots. A bounce pad throws every tank, and a passed-on sticky bomb hurts whoever
  carries it, its owner too. The others affect enemies only.
  The swap and the ground slam work out of a tumble.
- While its key is down, the swap marks the enemy nearest the cursor. Letting go
  locks it, and `swap_delay` seconds later the two trade places. With nobody in
  range, or if it fails, it has no cooldown.
- A swap trades positions and what the tanks were doing there, so whoever takes
  a tumbling tank's place falls on in it.
- Teammates' colliders ignore each other (`collision::team_groups`), so two
  launched tanks of one team cannot lock together in the air.
- A raised wall is a fixed collider like the arena's cover. The bots' grid does not
  know it: they steer round it by its distance.
- Its keys: 1 to 4 choose the gun, Shift dodges, and boosts back while tumbling. Q
  (or the secondary button), E and R use the ability slots, and Z, X and C change
  what is in them. Backspace resets the match. K puts
  the player back at its start at once, for play-testing. After a match, Enter
  plays again and Escape leaves.
