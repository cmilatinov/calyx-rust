# A skeleton for a finished mesh

For a mesh without bones, such as one from TRELLIS.2. It is one fused lump: cloth, straps
and hands are grown together, and hollow things are filled.

## Before the mesh

- Make the concept picture with the arms away from the body, on plain gray, in light
  colors. Folds disappear in black and come out flat.
- Leave out of the picture what has to move alone: a sword, a bell, a rope, a scarf. Model
  each as its own object, and thin strips and hollow things always.

## Joints and weights

1. Mark the joints by hand on a front and a side view: hips, neck, crown, and shoulder,
   elbow, wrist, hip, knee, ankle and toe. Mark one side and mirror it.
2. Weigh each vertex by its distance to the line of each bone, less the bone's reach.
   Blender's automatic weights fail on plates that overlap. In meters, for an adult: torso
   0.15, head 0.12, upper arm 0.07, forearm 0.05, hand 0.04, thigh 0.09, shin 0.07, foot
   0.05. The weight is `exp(-distance / 0.022)`. Add 0.03 to the distance of a limb on the
   other side of the body, or the thighs pull each other.
3. Merge vertices in the same place for this, or seams open, and smooth the weights about
   six times over the surface.
4. Give plates, helmets and everything hard to one bone each, with full weight.
5. Keep the four largest weights of each vertex, and make them add up to 1.

## Parts that need more

- **Hands.** Generated ones are mittens. Cut them off at the cuffs and put in hands from
  Blender's Human Base Meshes, which are CC0. Shape a fist that holds something around its
  grip, and keep the grip in the space of that hand's bone, so that it never slips. The
  other hand is loose.
- **Closed hands.** `motion` cannot tell the palm from the back of a fist. Check in its hand
  sheets which way the palm looks.
- **Forearm.** Give it a twist bone that takes half of the hand's roll, or the wrist pinches
  like a candy wrapper.
- **Robe or coat.** Weighted to the thighs, it tears between them at the first step. Give
  the hem a few bones of its own, front and back of each side. They follow the leg under
  them late and swing past it.
- **A carried object.** Give it its own path, and put the hands on it after the body's
  motion is done.

## In Blender

Set `scene.render.fps = 30` before you import a GLB with clips. Blender converts the keys
to the scene's rate as it reads them, so later all frames are off.
