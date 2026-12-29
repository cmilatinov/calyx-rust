# Global Illumination

A `ComponentGlobalIlluminationVolume` ("Global Illumination Volume" in the
editor) lights every surface in a box with the light that bounces once off the
fixed objects around it. A glowing panel lights the wall opposite, and a red
wall reddens the floor beside it. In the box, a surface gets only the sky light
that the fixed objects let through. A scene without the component renders as if
the feature did not exist.

Code: `crates/calyx_scene/src/component/global_illumination.rs`,
`crates/calyx_render/src/render/light_probes.rs` (the probes, for any
renderer), `crates/calyx_render/src/render/global_illumination.rs` (the
scene's pictures), `assets/engine/shaders/common/light_probes.wgsl`,
`assets/engine/shaders/common/probe_pictures.wgsl`,
`assets/engine/shaders/global_illumination/`.

To see it, open
`demos/assets/global_illumination/global_illumination_demo.cxscene`.

## The component

- `center` and `size` give the box in world units, from the object's position.
  The box does not turn or scale with the object. Surfaces on its sides are in
  it, so it may fit a room exactly. The light stops at the box's sides.
- `probe_spacing` is the greatest distance between two neighbouring probes. The
  probes sit in the middles of equal cells that fill the box. When that
  would take more than `MAX_PROBES` (65,536), the spacing is wider.
  The default is 2 units. With 4 units, the first value tried, the wall beside
  the demo's panel showed much less light than with 2.
- `strength` multiplies the bounced light. The sky light is the same at every
  strength.
- Disabling the component turns the bounced light off, and the sky lights every
  surface in the box in full.
- A scene uses its first enabled volume. A second one logs a warning.

The probes are never objects of the scene.

## Which objects bounce light

An object is fixed when neither it nor an ancestor has a rigid body that can
move, and its mesh has no bones. `is_fixed` in
`draw_collection/static_batch.rs` checks the bodies, and
`DrawCollection::insert` the bones. Fixed objects bounce light. Moving
objects in the box receive the light and add none.

A light bounces under the same rule, so a lamp on a moving object adds nothing
to the probes. An object that a script moves without a rigid body counts as
fixed, and the light keeps the place it had when the probes were measured.

The probes see opaque PBR, ground and water materials, the ones the G-buffer
draws. They do not see grass, blended materials or materials with their own
shader. All five kinds of surface receive the light. A `shadow_only` mesh shades
the surfaces the probes see, and they do not see the mesh itself.

## The sky

The probes store which part of the sky they see, not its colour. So the sky's
picture and intensity can change without a new measurement, and each view can
have its own sky.

- Matte light from the sky is multiplied by the open share of the half space the
  surface faces. A closed room gets none.
- The reflection of the sky is multiplied by the open share around the mirrored
  direction. The reflection shows the sky or nothing, never the room itself.
- The flat ambient light is added in full.
- The objects that bounce light also block the sky. Grass, blended materials
  such as window glass, materials with their own shader and moving objects let
  it through.

## Where the light can be wrong

- Point lights have no shadows. Light bounced from a point light can start
  behind a wall that hides the lamp. Use a spot light with shadows, or a
  glowing surface, where that shows.
- The sun's shadows reach 50 units outside the box. Surfaces further away bounce
  sunlight even where a roof shades them.
- At most `MAX_SPOT_SHADOWS` spot lights cast shadows in the probes.
- A picture is 16 pixels wide for 90 degrees. With 8 pixels the light beside a
  small panel changed in visible bands from probe to probe. A lamp much smaller than a pixel
  can be missed. One pixel covers about 0.4 units at a distance of 4 units.
- The light changes over the distance of one probe spacing. Close to a lamp it
  is spread wider than in reality. With 2 units between probes, a wall 2 units
  beside a glowing panel got over four times the exact light where it was
  almost in the panel's plane. From 2 units in front of the panel on, the wall
  was within a third of the exact light.
- A thin wall blocks the light of the probes behind it. A room needs at least
  one probe of its own, or it takes its light from probes behind its walls.
- The sky and the flat ambient light do not bounce. The sky's colour through a
  window is the average of the side the surface faces, not the colour of the
  part the window shows.
- Light bounces once. A surface that only bounced light reaches passes none on.

## How it works

1. A probe draws the fixed objects around it into six small pictures, one for
   each side of a cube. A pixel holds the light that leaves the surface and the
   distance to it. The G-buffer's geometry shaders draw the surfaces, then
   `light_pictures.wgsl` lights a whole batch in one pass.
2. `fold.wgsl` folds the pictures into two small tiles per probe. The light tile
   holds the light that arrives from each half space, and the open share of it.
   The distance tile holds the mean distance to the nearest surface, the mean of
   its square, and the open share of the sky that way.
3. A lit pixel mixes the eight probes around it (`probe_light` in
   `light_probes.wgsl`). A probe counts less when the distance tile says that a
   wall is between it and the pixel.

Surfaces draw with both sides, and a back side has a negative distance. A probe
that sees back sides over a quarter of its view is inside an object and is not
used.

The probes' light adds to the sky's share and the ambient light, before the
albedo. Metals get none, since they have no diffuse reflection.

## When it is measured

The shared `DrawCollection` holds the probes, so the views that share it measure
them once. Nothing is saved to disk.

- **Editing.** `DrawCollection::collect_while_editing` compares what the probes
  see with what they were measured from: the fixed draws, their materials, the
  fixed lights, the box and spacing, and which assets have loaded (`Subject` in
  `global_illumination/subject.rs`). After a change it measures 16 probes in
  each frame. The old light shows until the new light is complete. While an
  object is dragged nothing is measured, and the light follows when the object
  stands still for a frame. Undo and leaving Play keep the old light in the same
  way, because the object that holds the volume keeps its id. A new volume shows no bounced light and the whole
  sky until its first light is complete.
- **Running.** `DrawCollection::collect` measures every probe before the first
  frame of a scene. This is for the player and for Play in the editor. The light
  then stays the same, whatever moves, unless the volume is switched off and on
  or its box or spacing changes. Play keeps the light of the edited scene when
  it is complete and no asset has loaded since.
- **Screenshots.** A headless editor finishes the light before it takes one.

A room of 8 x 4 x 8 units with 256 probes takes 0.1 seconds in a debug build on
an RTX 2070, and with 32 probes 0.03 seconds. The time grows with the number of
probes and with the number of draws around them.

The Scene view shows the box of the selected volume, with the Lights gizmos. A
wall that lies exactly on the box hides its lines.

## Using the probes from another renderer

`ProbeGrid`, `ProbeLayout` and `ProbeRenderer` do not depend on the scene
renderer. A renderer that draws its own world does this:

- It makes a `ProbeGrid` from a `ProbeLayout`. When it knows that many probes
  are inside solid objects, `ProbeGrid::with_probes` takes a list of the ones to
  measure, in order. The others light nothing.
- Each frame it calls `ProbeRenderer::measure` with the most probes to measure.
  The callback draws the world into the `ProbePictures` it gets, with linear
  radiance in RGB and the distance in A, negative for the back of a surface.
- Once `is_complete` returns true, its shaders include `light_probes.wgsl` and
  call `probe_light` with the grid's uniform, textures and sampler. It returns
  the light and the two shares of the open sky. A renderer that draws its sky's
  light into the pictures does not need the shares.
