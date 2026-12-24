# Audio

Game code asks for sounds through a resource, and the host plays them with
[Kira](https://docs.rs/kira). Kira stays behind the engine's own types.

Code: `crates/calyx_engine/src/audio/` (`manager.rs` for `AudioManager` and
`Sound`, `output.rs` for `AudioOutput`, `device.rs` for the audio device) and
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
  changes that. One more ends the oldest. Looped sounds do not count.
- A sound whose clip is not loaded yet starts when it is. The player
  loads the clips a scene's components refer to before it updates the scene.
- A sound that plays keeps its samples when its clip reloads.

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
- They pause with the simulation, or while a remote client pauses the player.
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
