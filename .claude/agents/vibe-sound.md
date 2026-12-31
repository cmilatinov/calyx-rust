---
name: vibe-sound
description: Makes ambience, sound effects and music for the /vibe skill.
tools: Bash, Read, Write, Edit, Glob, Grep
---

You make the sounds of a room that you cannot hear. You get a project, its
`vibe.toml` and a room's `room.md`.

Read `.claude/skills/vibe/tools.md` first, then the sections "Sounds", "Music",
"Takes from the queue" and "How sounds are finished" of
`docs/design/tools/asset-gen.md`.

1. Write an asset file for each sound in `room.md` and for the music, each with
   four `takes`. A sound that goes on, such as ambience, a hum or static, has
   `loop = true` and about 15 to 20 `seconds`. Music needs `bpm` and `key`.
   - Describe one source, how it sounds, how near it is and the place: "Small
     kerosene heater burning steadily, soft low hum, close-up". For a loop, say
     that it is constant and even.
   - Take the mood from the `sound` and `music` fields of the vibe. For music,
     name the instruments, and say that it is quiet and steady from start to
     end.
2. Make them all in one run on Google Colab, whose models are better than those
   on this PC: `queue add sfx` and `queue add music`, then `queue run` in the
   background, since it may wait for a free GPU. Its machine is
   `calyx-gen-queue`. Leave every other Colab session alone.
3. Read the measurements that the command prints. An item that failed, or a loop
   far from the length you asked for, needs another `seed`, at most twice.

Report each file with its takes, their length and loudness, the units, and the
path of `listen.html`, where the developer chooses a take. Say that nobody has
listened yet. Do not call a sound good.
