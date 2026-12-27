# HUD Visual Direction

The tank game's HUD is paper cards with ink on them, small and flat, over the
[clay world](../art/tank-game-direction.md). It shows icons and keys instead of
sentences, and only what the player can act on. The developer approved this
look for #785. It replaces the near-black, bevelled one, whose concepts are kept
in `concepts/` for reference only.

`sandbox/src/hud/pieces.rs` holds the pieces every screen is built from, and
`paint.rs` the colours. Sizes below are points of a 1920 by 1080 view.
`pieces::unit` scales them to the view, down to 0.6 of their size.

What this guide says about the arena, its border and creek, and its menu,
lobby and team deathmatch describes the first arena, which was removed. Their
code stays, but no scene in the game uses it now. The knockout map starts
in a match, as [Knockout prototype](../sandbox/gameplay.md#knockout-prototype)
describes.

## Visual rules

- A card is paper (`#F5F0E6`) with ink (`#23282C`) on it, corners of radius 8
  and a soft shadow. It has no outline. Amber marks what is reloading or
  contested. Blue (`#2F66B0`) is always the player's side and red (`#B5362B`) the
  other one, in the scores, the feed, the map and over the tanks.
- Type is Barlow, medium or bold, in sentence case. No italics, no capitals.
  Text over the world has an ink outline.
- Icons are white textures, `game/hud/<name>`, which the HUD tints. No two
  things share an icon.
- The minimap is a square card at the top left, in light colours: land, water,
  brown bridges and grey obstacles. What the
  player does not see is darkened with ink.
- The scores and the time are one bar at the top centre, in one type size. The
  zones' letters are under it, each in its owner's colour with the taker's colour
  closing round it.
- The kill feed is at the top right: who, with what, whom.
- Over each tank is one card centred on it, just above its visible mesh. Its size
  never changes with the tank's size, heading or distance. Under the player's own
  is the ammo of the gun in use, a pip a round. A reload fills the strip in
  amber. No other tank shows its ammo.
- Everything the player can press is in one row at the bottom centre: the guns,
  then the dash and the abilities, each an icon over its key and one word. A
  cooldown shows its seconds in place of the icon while the tile fills up. What
  cannot be used now is faded.
- A status effect is an icon in a ring that runs out. The player's own are above
  the controls, another tank's above that tank.
- A hit marker is four blades on the diagonals, pointing at the tank hit. White is
  a hit, amber a heavy one, cyan a perfect one, red a knockout and grey a blocked
  one. The damage pops up beside it in the same colour.
- The menu, the lobby, the held scoreboard and the end screen are one card in
  the middle over the darkened, blurred match, which hides the rest of the HUD.
  Their main choice is the ink button, which Enter also presses. The player's own
  row is darker and bold, and is named "You".
- The existing scene crosshair stays. The HUD draws no reticle of its own.

## Live behavior

Every element shows game state: values, names, team membership, visibility,
combat feedback and time.

Hit markers respond to the local player's confirmed damage. Damage numbers
follow actual hits, age and disappear. The scoreboard counts real kills,
deaths, assists and score. The timer advances with simulation time. The minimap
shows the ground, the obstacles and their outlines without shared tile seams.
What the player's own tank sees keeps the map's colours. The rest is darkened with
translucent ink, never a white glow over what is in sight, stopped by live cover and
fading with distance as the main view's fog does, and only detected enemies are on it. The map
follows the player, with vision covering 70% of its radius. Keep the cached
contours current when floor or cover geometry changes.

The arena's edge is one line along the border wall's inner face, from
`ComponentArena::border_inner`. The creek's banks are broken where its branches
meet and under each bridge. A bridge is a deck between two rails, at its real
place, width and angle. The creek and bridges show in and out of sight, so a
route over them can be planned from the map.

The main view follows the same vision (`sandbox/src/vision.rs`): the player
sees what their own live tank sees within its vision range, unless cover is in
the way. Teammates share no sight, but are always drawn. Enemy tanks, sentries and targets outside it are not drawn, nor
their HP bars and damage numbers, and enemy rounds and muzzle effects follow
the same rule except a round on course to hit the player. What the player
does not see is darkened with near-black ink by the sandbox's fog of war
(`ComponentFogOfWar` on the arena's global post-process volume, fed by
`sandbox/src/vision/sight.rs`), under the HUD and health bars: each pixel by
the ground position of the surface it shows, so cover a tank sees is lit up
to its top. Walls and tall cover, such as crates, hedgerows, large rocks and
buildings, block sight. Low cover such as barriers, sandbags and hay bales does
not. The arena's border
blocks sight as one wall, from its two faces the arena carries
(`ComponentArena::border_inner` and `border_outer`, written by
`remake_arena`, removed since, from the outline it builds the wall along): the wall is seen
up to its outer face, nothing outside it ever is, and the creek's gaps in
it are closed to sight. Sight fades out with
distance, fully lit to 8 m inside a tank's vision range and fading along an
exponential to dark 12 m past it, and cover shadows have hard, radial sides,
traced per pixel so they stay crisp and antialiased while tanks move. Fog
does not pop: the player's sight fades out over 0.3 s when their tank dies and
back in when it returns, and an enemy that leaves sight
stays drawn
while its HP bar and minimap blip fade out over the same time, then hides.
An enemy that comes into sight shows at once and its HP bar and blip fade
in. Tall-grass brush (`sandbox/src/brush.rs`) hides an enemy tank inside a
patch from every enemy outside the same patch, wherever it is in
sight: no model, HP bar, minimap blip or damage numbers, fading out as fog
does. Firing from a patch reveals the shooter to everyone for the patch's
reveal time (1.5 s by default), and sentries obey the same rule. Brush is
not cover: it blocks no sight, shot or tank. Around the player's tank in
brush, and the tanks it sees in the same patch, the grass fades in a soft
circle to 35 % opacity, truly alpha blended with no dither or ink, so they
read clearly through it; the grass sways and bends away from the tanks the
player sees, never from one fog hides. Fog is current vision only and changes
nothing but what is drawn: hidden enemies still collide, shoot and take
damage.

The arena's Game State (`sandbox/src/game_state.rs`) runs the match flow:
the main menu, the lobby, the match and the end screen, then a rematch from
the lobby or back to the menu. Combat runs only while the match is playing:
in the menu, the lobby and the end screen, tanks, sentries, rounds and
respawns hold still and no damage or kill counts. Leaving a match for the
lobby or the menu removes the rounds still in flight and puts every tank back
at its spawn point at full health and ammo; Match Rules clear the totals. The
local player readying starts the match, since bots are always ready. Quit
sends the host `HostCommand::Quit`: the editor stops play, as its Stop button
does, and the standalone player closes.

Keep these presentation rules separate from
configurable scoring, timing and damage rules.

The initial scoring defaults are 100 points per enemy kill and 50 per assist,
with a ten-second contribution window. A qualifying assist requires actual
damage followed by another combatant's enemy kill; self kills, friendly kills
and environmental deaths do not award assist points. The scoreboard contains
only tanks (the local player and bots), never Sentry or Target A/B. Sentry is
a fixed hazard: its kill increments the tank victim's death but gives nobody
a kill, score or assist, even when another tank contributed damage. Its name
remains in the kill feed in neutral grey. Explicit spawn teams take precedence
over a tank's configured or inferred team; hazards have no tank team.

A scene's Match Rules component sets the mode and limits; the arena plays
team deathmatch to 20 kills or five minutes. In free for all every tank is on
its own side, for damage credit, assists, colours and sight alike. A kill of
one's own side counts only the death. The first tank (free for all) or team
(team deathmatch) to the kill limit wins; at the time limit the kill leader
wins, and a tie is a draw. The decided match freezes: tanks, sentries, rounds
and respawns stop, and no further kill counts. The match clock drives the HUD
timer.

Each health bar owns an amber recent-damage segment, including incoming damage
to the local tank. Accepted damage immediately exposes the removed segment; it
holds for 0.35 seconds then drains to current health over 0.60 seconds. Further
hits restart from the current amber edge. Invalid or nonpositive damage does
not restart it. Healing, maximum-health changes, death and respawn snap the
segment to current health. This transient state is not serialized.

Damage labels show health actually removed, including the overkill clamp.
A hit removing at least half the target's maximum health is a heavy one. Hits
below 15% use the quieter low-damage style. Feedback expires with simulation time.
Use the existing match clock when present; otherwise the configurable HUD
countdown defaults to five minutes and resets with a fresh play session.

The scoreboard backdrop uses a temporary camera-local depth-of-field volume.
It temporarily overrides depth of field and fades late-composited ink outlines
to zero, so sharp silhouettes cannot redraw over the blur. Authored effects
remain intact and return when the scoreboard closes or its owner is removed.

## Verification

Check live captures of every screen at 1920 by 1080 and at a narrow size.
Exercise damage, hit confirmation, kill feed, timer, minimap occlusion, ammo and
reload, and a scoreboard with populated friendly and opposing rows. Test attribution, timing, score and visibility
through their real game-state paths; synthetic setup for a capture must be
identified in its verification record.
