# Audio

Game code asks for sounds through a resource, and the host plays them with
[Kira](https://docs.rs/kira). Kira stays behind the engine's own types.

Code: `crates/calyx_engine/src/audio/` (`manager.rs` for `AudioManager` and
`Sound`, `output.rs` for `AudioOutput`, `sources.rs` for the sounds of audio
sources, `hearing.rs` for distance and direction, `group.rs` for the volume
groups, `playback.rs` for one clip that plays, `device.rs` for the audio device)
and
`crates/calyx_engine/src/assets/audio_clip.rs`.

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

The volumes start as those in Project Settings, which `project.toml` keeps in
percent under `[runtime.volume]`. The editor sets them again at each Play, so
what a game changes lasts until Stop.

## In the editor

- The Game panel's Mute button silences the game. Its sounds still go on, so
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
the engine and of Kira, and the editor unloads it. If project code called Kira,
the audio thread would hold objects whose code is in that assembly. For the same
reason `AudioOutput` makes the random choices, since the random generator is a
thread-local that needs drop.

## Scenes and pausing

- Sounds belong to the scene that plays. They end when another one plays, and
  in the editor on Stop.
- They and the music pause with the simulation, or while a remote client pauses
  the player.
- They go on when the window loses focus.
- Sounds asked for while no scene plays are dropped.

## Devices

- The player and the editor open the system's default audio device. Kira moves
  to another when that one goes away.
- Without a device the host logs one warning and the game is silent.
- A headless host and every test are silent and open no device.
- Silence is mixed too, by the frame's length. So `AudioManager::is_playing`
  answers as it would with a device.

`HeadlessSceneRunner::started_sounds` gives a test the sounds a step started.
