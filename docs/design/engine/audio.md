# Audio

Game code asks for sounds through a resource, and the host plays them with
[Kira](https://docs.rs/kira). Kira stays behind the engine's own types.

Code: `crates/calyx_scene/src/audio/` (`manager.rs` for `AudioManager` and
`Sound`, `output.rs` for `AudioOutput`, `sources.rs` for the sounds of audio
sources, `hearing.rs` for distance and direction, `group.rs` for the volume
groups, `playback.rs` for one clip that plays, `mixer.rs` for the tracks,
`live.rs` for sounds that the game makes while they play, `mix.rs` for hearing
all of it, `device.rs` for the audio device)
and
`crates/calyx_scene/src/assets/audio_clip.rs`.

## Playing a sound

```rust
let shot = Sound::one_of(&self.shots).pitch_between(0.95, 1.05);
let id = resources.audio.play(shot);
resources.audio.set_volume(id, 0.5);
```

- A `Sound` names one or more [audio clips](../assets/asset-files.md#file-types).
  Each play chooses one at random, and a random volume and pitch in the ranges
  the sound gives.
- At most eight plays of the same clips sound at once. `Sound::max_copies`
  changes that. One more ends the oldest. Looped sounds and those
  of audio sources do not count.
- A sound whose clip is not loaded yet starts when it is. The player
  loads the clips a scene's components refer to before it updates the scene.
- A sound that plays keeps its samples when its clip reloads.

## Sounds in the scene

`ComponentAudioSource` plays a clip from its object for as long as the object has
it enabled. With `play_on_start` off, `AudioManager::play_source` starts it and
`stop_source` stops it. Game code changes its volume, pitch and distances by
writing the component. The clip, loop and group apply from the next play.

`Sound::at` plays a one-shot from a position that does not move:

```rust
resources.audio.play(Sound::new(&self.explosion).at(position, 10.0, 80.0));
```

- Up to the loudest distance a sound has its full volume. From there its volume
  drops in a straight line to nothing at the silent distance.
- Its direction moves it left or right. Above, below, in front and behind sound
  the same. Within the loudest distance a sound moves to the middle as it comes
  closer.
- The scene is heard from the first enabled `ComponentAudioListener`, with left
  and right taken from the active camera. Without one, the active camera
  listens.
- When the listener is gone, its last position listens until the scene has
  another, so a player still hears the place where they died.
- A stereo clip keeps its two channels, so one that differs between them loses
  the quieter side as it moves. Use mono clips for sounds in the scene.

The engine computes distance and direction itself and does not use Kira's spatial
tracks. Those play a sound that is exactly where the listener is at about a
quarter of its volume, and that is where a player's own sounds are.

## Live sounds

A live sound plays samples that the game makes or receives meanwhile, such as the voice of
another player:

```rust
let voice = LiveSound::new(16_000).at(position, 8.0, 35.0);
let id = resources.audio.play_live(voice);
resources.audio.feed(id, samples); // whenever there are some
resources.audio.set_position(id, position);
```

- It has one channel, and is as fast as its sample rate says, so its pitch cannot be changed.
- Without samples it is silent and goes on with the next. It ends when the game stops it, and
  with its scene.
- The first sample after a silence waits for `LiveSound::delay`, 0.08 seconds by default. So
  samples that come irregularly, as from a network, still play without gaps.
- When more than twice the delay and 0.1 seconds wait, for example after a frame that took long,
  the oldest are left out until only the delay is left. So it does not stay late.
- Where samples are missing or left out, the jump fades within a few milliseconds and does not
  click.
- `set_position` also moves other sounds that play from a position.
- The game's samples reach the audio thread through a queue without locks. The code on both ends
  of it is the host's, as [for all sounds](#the-host-owns-the-backend).

## Hearing what the game plays

`AudioManager::listen_to_mix` asks for a `MixListener`, and `take_mix` gives it a frame later. It
has all that the device plays, mixed down to one channel, as soon as it is mixed. A game that
listens to a microphone needs that to take the echo of its own sounds out. The listener is meant
for the thread that does so, and reads without waiting for a frame.

- There is one listener at a time. When the device changes, `MixListener::is_over` says so, and the
  game asks again.
- It keeps about a third of a second. What does not fit is lost, and `MixPart::has_gap` tells.

## Music

```rust
resources.audio.play_music(&self.battle_music, 2.0);
resources.audio.stop_music(1.0);
```

- One clip loops as the music. Playing another crossfades to it, over the given
  seconds, once it has loaded. Playing the one that plays does nothing, so every
  scene can ask for its music when it starts.
- Music goes on when another scene plays, also while its assets load, and ends
  when none does. `AudioHold` tells the two kinds of waiting apart.
- Fades follow a curve that keeps the middle of a crossfade about as loud as its
  ends. Kira fades in decibels, so a straight line would drop to near silence.

A clip of ten seconds or longer keeps its file in memory and is decoded as it
plays, on a thread of Kira's. Shorter ones are decoded when they load. A long
file that is broken past its headers therefore loads, and ends with a warning
where the broken part starts.

## Volumes

`AudioManager::volumes` has a volume for music, for effects and for UI sounds,
and a master volume on top. Game code may change them at any time. A sound is in
the Effects group unless `Sound::group` or its audio source names another. One in
the Music group, such as a radio, still ends with its scene.

The volumes start as those in the editor's settings, which `project.toml` keeps in
percent under `[runtime.volume]`. The editor sets them again at each Play, so
what a game changes lasts until Stop.

## In the editor

- The mute button of the Game panel silences the game. Its sounds still go on, so
  they are where they would be when it is off again. The editor keeps the choice
  between sessions.
- The inspector of an audio clip plays the clip itself, at its own volume,
  without Play and also while the game is muted. It ends when another starts or
  when the inspector no longer shows it.

The game and the preview have separate tracks in the mixer. The master volume
and Mute belong to the game's.

## The host owns the backend

`AudioManager` holds only requests and the ids of what plays. `AudioOutput`, in
`GameContext::audio`, carries the requests out at the end of the frame, in
`GameContext::update_audio`.

A [project assembly](../project/project-assembly.md#statics) has its own copy of
the engine and of Kira, and a reload replaces it. If project code called Kira,
the audio thread would go on with objects whose code is in the old assembly.
`AudioOutput` also makes the random choices.

## Scenes and pausing

- Sounds belong to the scene that plays. They end when another one plays, and
  in the editor on Stop.
- They and the music pause with the simulation, or while a remote client pauses
  the player.
- They go on when the window loses focus.
- Sounds asked for while no scene plays are dropped.

## Devices

- The player and the editor open the system's default audio device. Kira moves
  to another when that one goes away or another becomes the default.
- Kira gives up for good when there is no default device for a moment, as while a headset
  connects. When the device takes no sound for a second, the engine opens the default one
  anew, and tries again every few seconds until sound goes out.
- `AudioManager::device` chooses another by its id. `AudioManager::devices` lists what
  there is, once the game asked with `look_for_devices`. A game saves the id and not the
  name, which two devices can share.
- A device needs a mixer of its own in Kira. So when it changes, looped sounds and the
  music start over there, live sounds go on with what the game feeds them next, and
  other sounds end.
- While the chosen device is not there, the default one plays, and the engine looks for
  it every three seconds. On Linux it also looks every three seconds whether the chosen
  one is still there, since PulseAudio moves what plays without telling.
- Opening a device and listing them can take longer than a frame, so threads of the host
  do it.
- On Linux both go through PulseAudio, which PipeWire serves too, and through ALSA
  without it. PulseAudio needs a buffer size, or it plays everything two seconds late.
  A device that a game saved under the one is not there under the other.
- In the editor each play starts on the default device, as the player does.
- Without a device the host logs one warning and the game is silent.
- A headless host and every test are silent and open no device.
- Silence is mixed too, by the frame's length. So `AudioManager::is_playing`
  answers as it would with a device.

`HeadlessSceneRunner::started_sounds` gives a test the sounds a step started.
