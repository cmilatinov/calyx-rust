---
name: animate
description: Makes or fixes an animation clip for any rigged character, from words and key poses, through a loop with three critics. Use for attacks, staggers, kicks, walks, idles and gestures.
argument-hint: "[project folder] <the character and what it does, or what to change>"
---

# Animate

`$ARGUMENTS`

The developer judges the films. Everything before the films is there to find what
they would find.

Read the section "Motion" of `docs/design/tools/asset-gen.md` first: it has the asset
file, the keys and the files that come out. Read [body.md](body.md) before you write a
key.

Run everything from the root of the calyx-rust checkout, and start takes in the
background, since each one needs minutes:

```sh
cargo build --release -p calyx_gen
cargo run --release -q -p calyx_gen -- motion --project <project> <asset file>
```

The project is the first word if that is a folder with a `project.toml`, else the
current folder.

## 1. Agree on the move

Write one line for each clip: what the body does, how long it takes, how it starts and
ends, and what the game does while it plays: whether it moves the character, repeats
the clip or blends into another. Put the developer's own words for it into
`asset_sources/<group>/client.md`, unchanged, and add to them in every round. The critics
read this file.

Done when each clip has a line that the developer agreed to. A request that already
says all of this is a yes.

A person from the Colab queue has no finger bones. Put hands on them first, as
`.claude/skills/model/rig.md` says, and use that GLB as the `character`.

### A reference

Animate every character beside a reference: a clip of the same kind of move that an
animator or a motion capture made. It shows the timing, the weight and what the hands do.

1. Look in [ActionForge](https://actionforge.app). It needs no login, and its clips are
   CC0. Export a GLB with the character.
2. Then in [Mixamo](https://www.mixamo.com). It needs the developer's Adobe login, so use
   a browser where they are signed in, or name the clip and ask them for the file. Export
   FBX Binary, With Skin, at 30 frames per second.

Keep the file in `<project>/.calyx/references/`: Mixamo lets a game use its clips and
forbids passing on the files, so they stay out of Git. Then draw its sheets, which lie
beside it. The script also makes Git ignore that folder:

```sh
"C:/Program Files/Blender Foundation/Blender 5.3/blender" --background --python-exit-code 1 \
  --python .claude/skills/animate/reference.py -- <file.glb or file.fbx> [clip=<name>] [cut=<first>-<last>]
```

Look at every frame and write into `client.md`, under "Reference", the clip's name and
source and the frames of its wind-up, its fastest part and its settling. Use these for the
sentence and the cut in step 2 and for the keys in step 3. The developer's words win where
the reference differs from them.

Done when each clip has the sheets of a reference, or `client.md` names the searches on both
sites that found none.

## 2. Takes

Start from Kimodo. It gives weight, balance and overlap that keys have to be worked
for. Write `says` in plain words about the movement of the body, and make three takes
(`seeds = [1, 2, 3]`). Chain sentences with `then` when one of them gets lost.

Look at all four sheets of each take, every frame. Choose a take and its `cut`. When none
fits, change the sentence once and make three more.

Skip to keys alone when the move is one that Kimodo cannot do:

- a strike that needs a weapon at an exact place. It knows nothing of objects;
- a body that turns over, as in a somersault;
- a leap in which it matters which leg leads.

Done when a take and its cut are written into the asset file, or the clip is keys alone.

## 3. Keys

Correct what is wrong in the cut, and only that. `<take>_places.csv` has where
everything is in each frame, in the numbers of a key. Begin with the part that causes
the fault: hips before chest, chest before hands. `free` a part again as soon as the
take is good again.

Keys fit one take only, so leave just its number in `seeds` before you write the first.

Key against the reference: put its sheet beside yours and match the poses of the wind-up,
the hit and the settling, elbows, knees and wrists included.

A strike in a take lasts two or three frames and seldom passes through its target.
Key at least the wind-up, the hit and the follow-through of the hand.

Done when every pose that the move depends on can be read in the sheets with the
numbers covered.

## 4. Check

`motion` prints what it measured. Explain or fix each line. Then look at every frame of
all four sheets, and compare with the agreed line: does the character face the right way at
the start, at the end, and when it matters? A clean report says nothing about how it
looks.

Done when no fault is left without a reason, and you have looked at each frame.

## 5. Critics

Start three new `animation-critic` agents at once in each round, since one that saw an
earlier round forgives. Each judges one part:

| `part` | `sheets` and `reference` |
| --- | --- |
| `body` | `_side.png`, `_front.png` |
| `limbs` | `_side.png`, `_front.png` |
| `hands` | `_left_hand.png`, `_right_hand.png`, `_side.png`, `_front.png` |

The whole prompt of each is this:

```
part: <body, limbs or hands>
sheets: <absolute paths of the clip's sheets>
reference: <absolute paths of the reference's sheets, or none>
client: <absolute path of client.md>
clip: <the agreed line>
```

A round passes when all three answer SHIP with a MARK of 9 or more for the same version of
the clip. An answer of SHIP with a lower mark is a FIX.

When a round does not pass, fix each must-fix at its cause, go back to step 4, and start
three new critics, also for the parts that passed: a fix of the hands moves the elbows.
After each round, tell the developer in one line the three marks and what you fix next.
Loop until a round passes. When the same fault comes back a third time, keys are not
curing it: change the take, its cut or the reference, and go on.

To choose between two versions,
copy their sheets to names that say nothing, such as `a_side.png`, and ask a new critic
which is better, without a word on how they differ.

Done when a round passes for the clip as it is now.

## 6. Films

Show the developer the `.mp4` of every clip and name the small things that the critics saw. What
they reject goes into `client.md`, and back to step 3, then through the critics again.

Done when they answered for every clip.

## 7. Into the game

Use only what they approved. The `.glb` holds the character with the clip as its only
animation. When the game blends from or into other clips, compare the feet: a clip that
ends right foot forward makes a guard with the left one forward swap legs.

Commit nothing unless they ask.
