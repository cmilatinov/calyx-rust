---
name: sound
description: Makes a game's sounds on Google Colab or with ElevenLabs, from the prompt to cut, levelled files that the game plays in time. Use for steps, swings, hits, deaths, ambience and loops, for a prompt for such a sound, or when one sounds wrong. The sounds of a room from /vibe belong to that skill.
argument-hint: "[project folder] <the sounds, or what is wrong with one>"
---

# Sound

`$ARGUMENTS`

You write the prompts, the developer chooses what they hear, and you cut the files and put
them into the game. You cannot hear. Report what you measured, and leave "good" to them.

There are two generators. Use Colab unless the developer asks for the other one. `$gen sfx`
and `$gen music` also work on the PC alone. The developer found those sounds worse, so use
that only without Colab.

| | Google Colab | ElevenLabs |
| --- | --- | --- |
| Who generates | You, with `calyx_gen queue` | The developer, on the web page |
| Cutting and loudness | Done by `calyx_gen` | [Step 4](#4-cut) |
| Good for | Several takes of many sounds at once | A sound that Colab gets wrong twice |

## 1. Agree on the list

Look at the moment in the game before you write its prompt. Write one line for each sound
into `<project>/asset_sources/<group>/sounds.md`: what makes it, on what, when it starts, how
long the effect on the screen lasts, how many variations, and whether it loops.

Make sounds that happen at the same time apart: feet and a scraping blade, a swing and its
hit, a hit and the ring of a critical one. The game layers them, so each has its own volume.

Done when the developer agreed to the list. A request that names its sounds is a yes.

## 2. Prompts

Give each prompt ready to paste, with the length to set beside it, and keep it in
`sounds.md`. A prompt has, in this order:

1. one source that a microphone could record, with its material;
2. the surface or what it hits, and two or three words on its character;
3. for a single sound "starts instantly", and for several "six single hits, long silent
   pause between hits";
4. "close and dry recording" or "close-up foley recording, dry studio", and at most a few
   "no": echo, music, voice.

These worked:

| Sound | Prompt |
| --- | --- |
| Steps | Fast running footsteps in flat woven straw sandals on wet cracked stone, soft dull slaps, 4 evenly spaced steps per second, clear gap between steps, close and dry recording, no echo, no music, no voice, no wind |
| Critical hit | Powerful sword critical hit sound effect, hard slicing impact with a deep punch, then a bright steel blade ringing out like a tuning fork, four single hits, long silent pause between hits, video game combat foley, dry studio |

These went wrong:

| Heard | Cause | Fix |
| --- | --- | --- |
| Something else altogether | The source is an idea, such as a cut through a ghost | Name a real sound that is like it: a knife through a crisp cabbage, thick leather that tears |
| The sounds that it should leave out | A long list of "no" names them | Describe what is there, and cut the list to three |
| A blade on stone sounds like two rocks | "Gritty", "rough" and "stone" win over the metal | Begin with the metal, "thin bright singing steel", and call the stone "the floor" |
| One of two sounds is missing | It lets one source win | Make them the only source of a clip each, and layer them |
| Several sounds run into each other | It ignored the pauses | One sound for each clip, 0.5 to 2 s long, in three or four takes |
| The sound is over before the effect, or its strongest part is late | Nothing says how it runs | "Strongest at the start, slowly fading into silence", and the length of the effect |
| A loop swells or stops | It tells a story | "Constant speed and constant volume from start to end", no start or stop, and as many seconds as it allows |

A clip that is too bright can be softened afterwards. Metal, punch or bass that is missing
cannot be added, so ask for a new one. Tell the developer what makes a take good for this
sound: silence between hits, a start at once, or for a loop the most boring one. When they
reject a sound, write their words into `sounds.md` and change the prompt at the cause they
name.

Done when the developer has a prompt and a length for each sound on the list. For Colab,
they also have to say yes to the prompts, since that is the sign-off.

## 3. Generate on Colab

Write one asset file for each sound, as "Takes from the queue" in
`docs/design/tools/asset-gen.md` shows, with at least four `takes`. Then:

```sh
gen="cargo run --release -p calyx_gen --"
$gen queue add sfx --project <project> <asset files>
$gen queue run
```

- `queue run` may wait an hour for a free GPU, so run it in the background, with all sounds
  in one run. Tell the developer the units it prints. Its machine is `calyx-gen-queue`.
  Leave every other Colab session alone.
- Say what is heard, and not which weapon makes it: "railgun shot" came out as an explosion
  every time. A sound in stages, such as a charge and its shot, comes out better as one asset for each,
  which you layer.
- Open `<project>/assets/calyx_gen/listen.html` for the developer and ask for a take of each
  sound. Write its number into `take` and run `$gen sfx` on the asset file.

The chosen files are `sound-<n>.wav`. They are cut and levelled, so go on with
[step 5](#5-into-the-game). When no take is right, write down what they said, change the
prompt at that cause and add the asset again. After a second miss, offer ElevenLabs.

Done when the developer chose a take of each sound.

## 3b. Take the files from ElevenLabs

The developer says when they have downloaded them. Take the newest files in their Downloads
folder whose names match the prompts, and copy them out: the originals stay. Tell them
which file you took for which sound, and measure each before you use it: its length, how
many sounds are in it, and how loud each is.

Blender reads MP3 and has NumPy, so nothing has to be installed: `aud.Sound(path).data()`
in `--background --python` gives the samples, and `aud.Sound(path).specs` the rate and channels.

Done when each file belongs to a line of the list, or you asked about it.

## 4. Cut

- **Start.** Cut a one-shot where its level first passes about a third of its loudest
  50 ms. What lies before is 65 to 100 ms of quiet that feels like lag in the game.
- **Swings.** Put the loudest moment of each at the same place, such as 0.05 s, so that the
  game can put it on the blade.
- **End.** Fade out the tail. When the sound has to be longer, layer it over itself later.
  Stretching, bending the pitch and raising a faint clip by 20 dB leave hiss: ask for a
  new one.
- **Loudness.** Give all variations the same level: the loudest 50 ms at 0.18 RMS after a
  high-pass at 150 Hz, since deep bass measures loud and is hardly heard. Keep peaks
  below 0.95.
- **Loops.** Use the steadiest part and even out single loud drips. Fade the last 0.75 s
  into the start with equal power.
- **Channels.** Write mono for everything that has a place in the scene.

Done when every variation has the same level within 1 dB and starts on its sound, and each
loop has no jump where it starts again.

## 5. Into the game

`docs/design/engine/audio.md` says how to play them.

- Steps need about six variations and hits four. Vary the pitch by 4 %. `Sound::one_of`
  may choose the same one twice in a row, which is heard at once in steps, so let the game
  remember the last one.
- Start a sound with what is seen: a step on the frame of the contact, a swing ahead of the
  hit by its lead, a death when the body begins to dissolve. Slow motion delays both.
- A hit plays on top of the swing, and a critical one adds its ring on top of the hit, a
  little louder in sum.
- A sound of a movement, such as sliding, follows its speed and fades out as it ends.
- Cut single distant sounds out of a long clip and play one every 15 to 40 s. In a loop they
  give the repeat away.

Run the game, and check in its log or with a counter that each sound starts when it should.
Then tell the developer what to listen for, and which sounds are still old or missing.

Done when they have heard every sound in the game. What they reject goes back to step 2,
or to step 4 when only its level or length is wrong.

Commit nothing unless they ask.
