---
name: model
description: Makes a clean 3D model of an object, vehicle, building or character in Blender from a generated rough shape. Use to make a new model from words or an image, or when a generated prop came out melted, torn or with an invented back.
argument-hint: "[project folder] <the object, its concept image, or what to fix>"
---

# Model

`$ARGUMENTS`

A generator such as TRELLIS.2 gets proportions right and details wrong: melted
grilles, invented backs, fused fingers. So take the measurements from its rough
shape, and make the surface yourself. The developer judges pictures. Find what they
would find before they do.

Read "Props", "Making props and people on Google Colab" and "Modelled by hand" in `docs/design/tools/asset-gen.md` first. Run
everything from the root of the calyx-rust checkout. The project is the first word if
that is a folder with a `project.toml`, else the current folder.

```sh
gen="cargo run --release -q -p calyx_gen --"
```

## 1. Concept

Write the asset file and run `$gen concept`, or use the developer's own image. Show
the images.

Done when the developer picked one. An image they gave you is already picked.

## 2. Rough shape

Make it on Google Colab, whose larger model gives better shapes than the one on the PC:

```sh
$gen queue add prop --project <project> <asset file>    # `person` for people
$gen queue run
```

`queue run` may wait for a free GPU, so run it in the background. Tell the developer the
units it prints. Its machine is `calyx-gen-queue`. Leave every other Colab session alone.

Then run `$gen measure --project <project> <asset file>`, which takes the object from Colab.
It makes one on the PC when there is none, or takes the one named with `--object`. A person
has no `[model]` table, so look at their GLB in Blender instead. Look at all nine pictures in
`measure/`. When `front.png` shows another side, run it again with `--turn`, since every
number below counts from there.

Done when the front is the front, and you can say for each side what is usable.

## 3. Route

| Route | For | What you do |
| --- | --- | --- |
| Keep | simple props whose rough shape looks right from every side | `$gen model`. Go to step 6 |
| Rebuild | vehicles, machines, buildings, weapons, furniture: anything with flat faces, round parts or repeated parts | Model every part. Nothing of the rough shape remains |
| Repair | characters, animals, cloth, plants | Keep the rough body and correct the bad places. Rebuild its hard items, such as a helmet, and put them on |

Tell the developer the route in one line, and go on.

## 4. Script

Write `<asset>.py` beside the asset file. `crates/calyx_gen/src/shapes.py` has the
shapes, which the script calls without an import, and their docstrings.
Set `triangles` and `texture` in the asset file for what the object is: about 30000 and
2048 for a vehicle that the player stands next to, a few thousand for a crate.

**Rebuild.** `sandbox/asset_sources/arena/tractor.py` is an example.

- Read each part's place and size from the rulers, first the big parts and then the
  small ones. Use the cutaways for what is inside, such as a seat in a cab.
- Take the back, the underside and the inside from how the real thing is built. The
  concept does not show them and the rough shape made them up.
- Straighten what the generator bent: equal wheels, straight edges, evenly spaced bars,
  `mirrored` sides.
- Let parts overlap instead of meeting. `build` removes what nobody can see.
- Make small parts too: bolts, hinges, handles, lamps, hoses. Without them it
  looks like a toy.

**Repair.** Start with `rough(<triangles>)`.

- Look at the hands, face, feet and back enlarged. Count five fingers on each
  hand, with a gap between them.
- When one side is good, copy it over the bad one: `split` where it joins, `piece`,
  `remove`, `flip`, `move`. Let the copy start inside the sleeve or the collar, and cut on
  one material, so that no scrap of the other comes along. A mirrored left hand:

  ```python
  body = rough(38000)
  split(body, (0.72, 0, 0), (1, -0.54, 0))
  split(body, (-0.75, 0, 0), (1, 0.65, 0))
  hand = piece(body, lambda x, y, z: z > 1.2 and x > 0.72 + 0.54 * y)
  remove(body, lambda x, y, z: z > 1.2 and x < -0.75 - 0.65 * y)
  flip(hand)
  move(hand, (0.011, -0.043, -0.004))
  ```
- `remove` what a new part covers, such as the hair under a helmet. `build` takes hidden
  faces only from the parts you made.
- `pull` and `smooth` correct a dent or a bump, `recolor` a wrong spot.
- When both hands are wrong, put on a pair that the developer approved, as
  [rig.md](rig.md) says. Fingers cannot be modelled well from shapes.

## 5. Build and compare

Run `$gen build --project <project> <asset file>` and open `<asset>_review.png`. A
rejection names the line of the script at fault.

`build` only finds holes, inside-out parts and wrong sizes. Compare each of the eight
views with the concept yourself, and render the places you changed from close by. Write
down what differs, correct all of it, and build again.

Done when a whole pass over the eight views finds nothing to correct.

## 6. Skeleton

Only for characters that move. A person from the queue has a skeleton already, but without
finger bones. Put approved hands on them as [rig.md](rig.md) says. A mesh that you built or
repaired has none, so make one as that file says. Read it too when a rigged mesh tears,
pinches or has mittens for hands. Give the bones names that `motion` knows, such as
`left_hand` and `left_index_1`, or the fingers stay stretched. The GLB of
`build` is mirrored for Calyx, so the character's right side is at +X in it. Then make a
walk with the `/animate` skill, and look at the hands, elbows, knees and the places you repaired in every frame. A repair that looked
right standing can tear when it bends.

## 7. Show it in Calyx

Run `$gen import`, put the prefab into a scene as `docs/process/agent-loop.md` says, and
take a picture of the front and one of the back. Show them beside the concept, and name
what still looks wrong.

Done when the developer approves. What they reject goes back to step 4.
