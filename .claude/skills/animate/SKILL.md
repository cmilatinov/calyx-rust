---
name: animate
description: Makes or fixes an animation clip for any rigged character, from words, a video of a person and key poses, through a loop with a critic. Use for attacks, staggers, kicks, walks, idles and gestures.
argument-hint: "[project folder] [video of a person] <the character and what it does, or what to change>"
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
`asset_sources/<group>/client.md`, unchanged, and add to them in every round. The critic
reads this file.

When the developer gives a video, agree on the part of it to use too, in seconds.

Done when each clip has a line that the developer agreed to. A request that already
says all of this is a yes.

## 2. Takes

A take gives weight, balance and overlap that keys have to be worked for. Choose where it
comes from:

- The developer gave a video: use it, and skip Kimodo and Wan.
- A strike that needs a weapon at an exact place: keys alone.
- The body turns over in the air, or both hands swing one weapon: start with Wan. It beat
  Kimodo at these two in a blind test.
- Everything else, kicks among it: start with Kimodo.
- Three takes of Kimodo, one changed sentence and three more all fail: Wan.
- Three takes of Wan, one changed sentence and three more all fail: ask the developer for
  a phone clip of the move, and wait for it.

**Kimodo.** Write `says` in plain words about the movement of the body, and make three takes
(`seeds = [1, 2, 3]`). Chain sentences with `then` when one of them gets lost.

Look at both sheets of each take, every frame. Choose a take and its `cut`. When none
fits, change the sentence once and make three more. Kimodo knows nothing of objects, and
seldom gets a body that turns over or the leg that leads a leap.

**Wan.** It generates a video of a man who does the move, and GEM-X takes the motion from
it. Set `source = "video"` beside `says`, with `frames = 90` and `seeds = [1, 2, 3]`. Write
`says` about "he", from "Seen from the side," on: how he stands, each thing he does in
order, how he lands, and what he holds. The man, the gym and the camera are added to it.

Check every video before you look at its take. `motion` prints its path:

```sh
"C:/Program Files/Calyx Tools/tools/gem-x/bin/ffmpeg" -y -i <video.avi> -vf "select=not(mod(n\,2)),scale=320:-1,tile=7x4" -fps_mode vfr -frames:v 1 <sheet.png>
```

Drop a video where a limb is extra, swaps sides, melts or disappears, where the held
object jumps from hand to hand, or where the move is another one. Then choose the take and
`cut` from the sheets of the rest, as for Kimodo. The take still needs keys: expect the
other foot in front, an end before the weight has settled, and a turn that slows down in
the air.

**A phone clip.** Name it as `video` in place of `says`. `frames` counts from its start, so cut
a long one down to the agreed part first. Look at both sheets of the whole take, then
choose a `cut` that goes from a stance on both feet to a landing that has taken the
weight. It gives one take: a bad one needs another `cut` or a new clip, and seeds change
nothing. Tell whoever films it:

- a camera that stands still, with the whole body and both feet in the picture;
- a plain background, good light and nobody else;
- one move in each clip, a bit slower than it should be, but without holding a pose in it;
- a moment of standing still before and after it.

Done when a take and its cut are written into the asset file, or the clip is keys alone.

## 3. Keys

Correct what is wrong in the cut, and only that. `<take>_places.csv` has where
everything is in each frame, in the numbers of a key. Begin with the part that causes
the fault: hips before chest, chest before hands. `free` a part again as soon as the
take is good again.

A strike in a take lasts two or three frames and seldom passes through its target.
Key at least the wind-up, the hit and the follow-through of the hand.

Done when every pose that the move depends on can be read in the sheets with the
numbers covered.

## 4. Check

`motion` prints what it measured. Explain or fix each line. Then look at every frame of
both sheets, and compare with the agreed line: does the character face the right way at
the start, at the end, and when it matters? A clean report says nothing about how it
looks.

Done when no fault is left without a reason, and you have looked at each frame.

## 5. Critic

Start a new `animation-critic` for each round, since one that saw an earlier round
forgives. Its whole prompt is this:

```
sheets: <absolute paths of the _side.png and _front.png files>
client: <absolute path of client.md>
clip: <the agreed line>
```

Fix each must-fix at its cause and go back to step 4. To choose between two versions,
copy their sheets to names that say nothing, such as `a_side.png`, and ask a new critic
which is better, without a word on how they differ.

Done when a new critic answers SHIP for the clip as it is now. After three rounds
without one, go on to step 6 and say what is still wrong.

## 6. Films

Show the developer the `.mp4` of every clip and name the faults that are left. What
they reject goes into `client.md`, and back to step 3.

Done when they answered for every clip.

## 7. Into the game

Use only what they approved. The `.glb` holds the character with the clip as its only
animation. When the game blends from or into other clips, compare the feet: a clip that
ends right foot forward makes a guard with the left one forward swap legs.

Commit nothing unless they ask.
