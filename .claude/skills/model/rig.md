# A skeleton for a finished mesh

For a mesh without bones, such as one from TRELLIS.2. It is one fused lump: cloth, straps
and hands are grown together, and hollow things are filled. A person from the queue has a
skeleton, so they need only [new hands](#new-hands-for-a-person-from-the-queue).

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

## New hands for a person from the queue

Their skeleton has 22 bones: hips, spine, neck, head, and four for each arm and leg. The
fingers have none. Take a pair of hands with finger bones that the developer approved for
another person.

1. Scale the person to the `height` of their asset file, with the soles on the floor and the
   hips above the origin. Name the bones by the shape of the tree, not by their numbers.
2. Cut the old hand off about 2 cm above the wrist and the new one just past its cuff.
   Cut the skin only: a sleeve beside the cut stays whole.
3. Turn the new hand to the forearm and scale it until its wrist is as wide as the arm. A
   hand that is too wide looks like a glove. For the farmer that was 0.82.
4. Use the better hand for both sides, mirrored, with the bone names of the other side.
5. Join the cuts with rings of vertices that go from one outline to the other, and smooth
   them. Vertices in the same place need the same weights, or a crack opens at the palm.
6. Give both hands one skin color, the middle one of the person's own two. Weaken shadows that
   were painted into the hand, also a few pixels past the edges of its texture pieces.
7. Count five fingers on each hand, from both sides, in every frame of a walk.

## In Blender

Set `scene.render.fps = 30` before you import a GLB with clips. Blender converts the keys
to the scene's rate as it reads them, so later all frames are off.
