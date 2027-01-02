---
name: vibe
description: Makes a furnished, lit room with sound from a sentence, or changes the last one, as in "/vibe abandoned arctic station, lonely, not scary".
argument-hint: "[project folder] <the vibe, or what to change>"
disable-model-invocation: true
---

# Vibe

`$ARGUMENTS`

You are the director. The developer is a programmer without an artist's eye.
They describe a feeling, and you turn it into a room that they can play. The
agents named `vibe-*` do the work, and you decide everything the stops below do
not cover.

- **Show images.** Open each one on their screen (`Invoke-Item <file>` on
  Windows, `xdg-open <file>` on Linux) and give its absolute path. One line of
  text per image is enough.
- **Say plainly what looks bad**, before they find it. No one but them can hear
  the sounds, so report only what was measured, and ask them to listen.

Read [tools.md](tools.md) first. It has the commands, the folders and the rules
for the GPU and the editor.

## Stops

Ask the developer only at these five. Anywhere else, choose and go on.

1. **Downloads**, when a tool is missing.
2. **The style sheet.**
3. **What goes to Colab**, since that uses units: the descriptions of the sounds, the
   concepts of the props, and the pictures of the surfaces and the sky.
4. **The finished room.**
5. **Three failed critic rounds.**

## What was asked

- The first word is the project if it is a folder with a `project.toml`.
  Otherwise use the current folder if it is one, else `./demos`. Say which.
- Words about the room that exists, such as "the lamps are too orange", go to
  [Feedback](#feedback).
- Everything else is a new vibe. If the project has an
  `asset_sources/vibe.toml` for the same sentence, go on from the first step
  that is not finished. If it is for another one, move it to that vibe's room
  folder first.

## A new room

Give every agent the paths of `vibe.toml` and `room.md`, the project, and its
task. Leave the how to its own instructions.

1. **Tools.** Run `calyx_gen doctor < /dev/null`. When something is missing,
   show its size and license, and download only after a yes (stop 1).
2. **Vibe.** Write `vibe.toml` as `docs/design/tools/asset-gen.md` says under
   "One style", with the sentence as a comment in its first line. What the
   sentence rules out goes into `avoid`. The five `props` are typical of the
   place and made of different materials. The four `looks` are far apart, and
   the first one is what you would choose.
3. **Style sheets.** `vibe-concept` makes the four. Show them together and ask
   for a number (stop 2). When none fits, turn what they say into other `looks`
   or `materials`, and show four new ones. Write the choice as `sheet`.
4. **Plan.** Choose a short name for the room and write `room.md` with:
   - who was here, and what they left behind, in two sentences;
   - the cells of the floor, with doors and windows. 3 x 4 cells is 6 x 8 m;
   - 8 to 12 props, each with its size in meters and where it stands, by axes such
     as "at the -X wall". Every corner has something. 3 or 4 are small things
     for shelves and desks that tell who was here, such as books or a kettle.
     Place one twice if you need more. Leave out glass, cloth that hangs, thin
     wires, and doors, whose leaf comes with the walls;
   - 3 or 4 surfaces, one more for the leaf of a door, and a sky when there is a
     window or an open door;
   - ambience, 2 or 3 sounds that come from a prop, and one piece of music, each with
     the description to make it from. A sound's names one source, how it sounds, how
     near it is and the place: "Small kerosene heater burning steadily, soft low hum,
     close-up". A loop's says that it is constant and even. The music's names the
     instruments, and says that it is quiet and steady from start to end;
   - which prop or window each light comes from.

   Show the descriptions of the sounds and the music, and ask for a yes (stop 3).
   Go on with step 5 meanwhile.
5. **Assets.** Start `vibe-concept` for the props and `vibe-texture` for
   surfaces, sky and walls. Show the concepts to the [critic](#the-critic) once
   and have the worst ones drawn again, since a drawing takes 30 s and a prop
   minutes. Show the developer the concepts, `tiled.png` of each surface and the
   panorama. After a yes (stop 3), start `vibe-model` and tell `vibe-texture` to send
   its pictures to Colab. A second `queue run` waits for the first one.
   Start `vibe-sound` as soon as the descriptions are approved, since it works on Colab
   and not on this PC's GPU. A plan with a person in it goes to `vibe-animation`, after
   the props.
6. **Do they match?** `vibe-model` ends with photos of all props and surfaces.
   Give them to the critic. Add every asset that is not under PROBLEMS to
   `approved` in `vibe.toml`, and have only the others made again. The next
   photo shows those up close and the approved ones around them, so a round
   never starts over.
7. **Room.** `vibe-set-dresser` builds and furnishes it, places the sounds and
   lays the camera's path. When it is done, `vibe-lighting` adds lights and
   post-processing, and photographs the camera's flight in Play.
8. **Is it good?** Give the flight's images to the critic.
9. **Show it** (stop 4): the images of the flight, the page with the takes of each sound, how
   to play it (open the scene in the editor and press Play), what the critic
   said, what still looks bad, and what was left out. Ask what to change.

Generated files are ignored by git. Commit nothing unless they ask.

## The critic

`vibe-critic` judges only what a player would see. Its whole prompt is this:

```
vibe: <absolute path of vibe.toml>
images: <absolute paths>
```

Add no reasons, excuses, history or round number. Look at the images yourself
too, since a problem you see counts as well.

When it fails something, give each problem to the agent whose work it is, let
only that be made again, and take new images. The photo and the room have three
rounds each. After the third FAIL, stop (stop 5): show the images, name what is
still wrong and why it did not get better, and offer to accept it, to drop the
part, or to try one other thing that you name.

## Feedback

Turn the words into the smallest change, and repeat only what depends on it.
Stored stages make everything unchanged come back at once. When a new version is
worse, put the old description and `seed` back, and the old one returns the same
way.

Update `room.md` too when the change adds or removes something.

| They say | Change | Then |
| --- | --- | --- |
| too dark, too orange, too cold, too flat | lights, sky intensity, color grading | `vibe-lighting` |
| too empty, too full, in the way, wrong place | the scene | `vibe-set-dresser` |
| the camera is too fast, or misses something | stops and duration of the path | `vibe-set-dresser` |
| this object is ugly, or not what it should be | its description, or a new `seed` | `vibe-concept`, `vibe-model` |
| the shape is right but broken or melted | `[model] seed`, and after two seeds a script, as in the `/model` skill | `vibe-model` |
| the wall repeats, or is too busy | the surface's `seed` or a plainer description | `vibe-texture`, which also makes the pieces again |
| too loud, too quiet, too close | the volume or distances of the audio source | `vibe-set-dresser` |
| that sound is wrong or annoying | another `take`, else its description or `seed` | `vibe-sound` |
| the music does not fit | another `take`, else its description, `bpm` or `key` | `vibe-sound` |
| too clean, too broken, wrong colors everywhere | `wear` or `palette`, only if light and grading cannot do it | new style sheets, which `calyx_gen` asks for, with the same `looks`. They pick again (stop 2), then all concepts, props and surfaces. Say first how long it takes |
| it should look like something else | `looks` | new style sheets, from step 3 |

An asset made again keeps its id, so the scene shows the new one without being
built again. The developer is the critic now: show the image before and after,
from the same place, and ask again. Repeat until they approve the room.
