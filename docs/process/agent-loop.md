---
inclusion: auto
---

# Agent Editor Loop - Remote Control

The editor embeds a remote control server that lets tools and AI agents drive
it programmatically: launch, load scenes, start/pause/stop simulation, inject
input, query and mutate world state as JSON, take screenshots, and shut down.
Use it to verify engine/editor changes end-to-end instead of asking a human to
click through the editor. The standalone player has the same server and runs
[some of the commands](#controlling-the-standalone-player).

## Components

- `crates/calyx_remote_protocol` - the wire protocol (newline-delimited JSON over
  localhost TCP). Request/response envelopes, the `Command` enum,
  `InputEventSpec` input scripts and, in `response`, each command's response
  data live here.
- `crates/calyx_engine/src/remote/` - the server, the discovery file, the
  responses, the input scheduling, and the object and component reads that the
  editor and the player share. Enabled only when the editor or player starts
  with the `CALYX_REMOTE_PORT` environment variable set (`0` = ephemeral port);
  they are byte-for-byte inert otherwise. The bound port and the pid are
  written to `<project>/.calyx/remote.json` by the editor, to
  `remote-headless.json` there by an editor [without a window](#the-editor-without-a-window)
  and to `remote-player.json` by the player (all gitignored).
- `crates/calyx_editor/src/remote/` - the editor's commands, which it runs and
  answers through the engine's server.
- `crates/calyx_engine/src/runtime/player/remote.rs` - the player's commands.
  They wait while a scene's assets load; see
  [Loading a scene](../design/project/standalone-player.md#loading-a-scene).
- `crates/calyx_ctl` - the CLI client. One subcommand per protocol command plus
  `launch`, `raw` and `profiler compare`. Prints the response payload as JSON on stdout; exit code
  `0` = ok, `1` = the editor or player answered with an error, `2` = transport/discovery
  failure, a response that does not match the protocol's type for its command,
  a profile that `--out` could not save, a file that `profiler compare` cannot
  read as a profile, or output that could not be written. A reader that stops early,
  as in `calyx_ctl objects | head -5`, does not change the exit code.

## Quick start

Use the editor [without a window](#the-editor-without-a-window) by default. It
does not interrupt whoever is at the computer, and a script gives the same game
states on every run. Open a window only for what
[needs one](#when-to-open-a-window).

```
cargo run -p calyx_ctl -- --headless launch --project ./sandbox   # builds, starts it, waits; prints {port, pid}
calyx_ctl --headless info                                # poll until assemblies_loaded
calyx_ctl --headless scene load sandbox/assets/game/scenes/arena.cxscene   # the tank gameplay scene
calyx_ctl --headless object create Marker                # edit the open scene
calyx_ctl --headless transform Marker --position 0 2 0
calyx_ctl --headless scene save sandbox/assets/game/scenes/scratch.cxscene   # delete it and its .meta afterwards
calyx_ctl --headless screenshot --target viewport --out logs/scene.png
calyx_ctl --headless play                                # runs the open scene; `--scene PATH` runs another
calyx_ctl --headless input key Enter --hold-frames 3     # Play on the main menu
calyx_ctl --headless wait --frames 60
calyx_ctl --headless input key Enter --hold-frames 3     # Ready in the lobby
calyx_ctl --headless wait --frames 150                   # the match starts
calyx_ctl --headless input raw '[{"type":"key_down","key":"W"}]'
calyx_ctl --headless step --frames 60                    # one second of driving, then paused
calyx_ctl --headless object get Tank                     # the same transform on every run
calyx_ctl --headless screenshot --target game --size 1920x1080 --out logs/arena.png
calyx_ctl --headless play                                # input needs a running game
calyx_ctl --headless input raw '[{"type":"key_up","key":"W"}]'
calyx_ctl --headless stop                                # discards the play copy
calyx_ctl --headless shutdown
```

### When to open a window

Leave out `--headless` to check:

- panels, menus, prompts, thumbnails or docking, and any other editor UI;
- `screenshot --target window`, or `input` to the scene view;
- how the game or the editor behaves in real time, such as frame pacing,
  vertical sync, gamepads, or a connection to another machine.

The same commands work there, with these differences:

- Call `focus-game` and then `wait --frames 3` before gameplay input.
- Frames run all the time, each as long as the time that passed, so distances
  vary between runs. The game goes on while no command runs.
- A `viewport` or `game` screenshot has the size of its tab, unless `--size`
  sets it for `game`.

### Checking editor startup

For changes to editor startup, repeat the debug launch above for both
`./sandbox` and `./demos`, without `--release` or a larger stack. When the
change touches the window or the panels, repeat it without `--headless` as
well. Wait for `info` to report `assemblies_loaded`, then load each project's
`startup_scene` from its `project.toml`, capture the viewport and shut down.
The demos' startup scene needs the imported RPG Poly pack; without it, load
`demos/assets/terrain/terrain_demo.cxscene`. Both launches must answer the
readiness ping and load their scene without errors in the log. Unit tests run on
worker-thread stacks, so they do not replace this main-thread startup check:
constructing editor state by value can leave too little stack for shader
compilation even when the shader tests pass.

### Launching

`launch` returns once the editor answers a ping, but the editor keeps running
afterwards, so run it detached (a background job) rather than as a foreground
command whose output you wait on. It fails fast if the editor exits first
instead of waiting out the readiness timeout.

A project outside this workspace, such as `--project ../catan`, runs its own
editor binary, built in its own workspace and started from this checkout; it
needs an editor member package (`docs/design/project/project-assembly.md`, "A
project outside the workspace"). Run `launch` from the calyx-rust checkout
either way: it starts the editor there, so logs land in this checkout's `logs/`
and relative `scene load` paths resolve against it. The editor finds the
engine's assets on its own (`docs/design/project/project-assembly.md`, "Engine
assets").

`calyx_ctl` binaries land in the cargo target dir (`target/debug/calyx_ctl.exe`
by default). **Invoke the built exe directly instead of `cargo run -p
calyx_ctl`** once it exists: the editor's background assembly build holds the
cargo lock for the shared target dir, and a `cargo run` client will block on it
for minutes.

The binary links the toolchain's `std` dynamically. When it does not start on
Linux because `libstd-*.so` is missing, run this first:

```
export LD_LIBRARY_PATH="$(rustc --print target-libdir)"
```

In Git Bash on Windows, where the message names a missing `api-ms-win-crt` DLL,
run this instead:

```
export PATH="$(cygpath "$(rustc --print target-libdir)"):$PATH"
```

### The layout of the panels

The window starts with the layout the user had last, in every project. It is
stored per user, in `Calyx/data/layouts.json` in the user's data folder. Find
the Scene and Game views with `calyx_ctl raw '{"cmd":"query_panels"}'` and
not at a fixed place. A panel that does not show has the rect it had when it
last did, or none. An editor writes a changed layout while it runs and when it
closes. After a test, choose the Default layout in the Layout menu again, or
put the file back as it was.

## The editor without a window

`--headless` makes every `calyx_ctl` command use an editor that has no
window. It runs the same session and the same commands as the windowed editor,
and draws no panels, prompts or thumbnails. The [quick start](#quick-start) is a
script for it.

- **Beside a windowed editor.** Each has its own discovery file, so both can
  run on one project. Without `--headless`, a command goes to the windowed
  editor and never to the headless one. With `--player`, `--headless` changes
  only `launch`.
- **Frames.** A frame runs only while a `step`, `wait`, `input` or
  `profiler read` waits for it. It advances the running game, or the particles
  previewed in the edit scene, by exactly 1/60 s. Edits, reads and screenshots
  run no frame. Between frames the editor still loads a finished assembly
  build, reloads changed assets and answers a finished `package`.
- **Play.** `play` makes the play copy, and the game then waits for a command
  that runs frames. While the game is paused, also after a `step`, `wait` and
  `input` leave it still, so `play` before the next `input`. A game's Quit
  stops play and leaves the editor running.
- **Screenshots.** `--target viewport` is the scene view and `--target game`
  is the game with its HUD, in edit and in play. `--target window` is refused.
  A screenshot is rendered when the command arrives, so it shows what the last
  command left. It first waits for the sky and the HUD's images to load.
  `--size` works for `game` only. The HUD is laid out apart from the running one, so
  hover, keyboard focus and scroll position from `input` do not show. Water and
  grass move by the wall clock, so the pixels of two runs differ there.
- **Scene view.** `viewport-camera`, `view` and `pick` need no panel, and the
  next `viewport` screenshot shows the new camera and view. `pick` renders its
  target first, as a screenshot does. `window` coordinates cover the whole
  view in both targets.
- **Game input.** All input goes to the running game and its HUD.
  `focus-game` succeeds but is not needed. The game view covers the whole
  frame: `game` coordinates are fractions of it and `window` coordinates are
  its pixels. `viewport` input is refused. Connected gamepads are ignored.
- **Recovery files.** It never reads, writes or removes one, and offers none
  to recover. `scene load` therefore drops unsaved edits for good, so
  `scene save` first.
- **Refusals.** `asset open` of a scene over unsaved changes needs
  `--unsaved`, and `asset open` of a prefab over unsaved prefab changes needs
  `prefab save` or `prefab close --discard` first. `asset open` of a shader is
  refused, since it starts the desktop's default app, and so is
  `screenshot --target window`.
- **What it needs.** Without remote control or a usable GPU it stops with an
  error, which `launch` reports as an early exit and the editor's log explains.
  To start it without `calyx_ctl`, set `CALYX_HEADLESS=1` and
  `CALYX_REMOTE_PORT`. A project's own editor binary reads them too.
- **View size.** The scene view and the game view have the size of
  `CALYX_WINDOW`, such as `1920x1080`, or else the project's window size, at
  one pixel per point.

A script gives the same game states on every run of one build on one machine,
with these limits:

- Start each run from a new launch. Time does not go back to zero on `stop`.
- Run one script from one client at a time.
- It covers local games. A connection to another machine keeps real time.
- Objects that have no id in a file, such as the ones the game spawns, get a
  new id on every run.
- Game code that reads the wall clock or a random number, or iterates a
  `HashMap`, can differ.
- `profiler read` keeps running frames until the GPU has reported its
  timings, so how many run varies. Leave it out of a script whose states you
  compare, or `pause` first.
- Water and grass move by the wall clock, so the pixels of two runs differ.

## Controlling the standalone player

`--player` makes every `calyx_ctl` command use the project's player in place
of its editor. Both can run on one project at once:

```
calyx_ctl launch --project ./sandbox --player    # builds and starts the player, waits; prints {port, pid}
calyx_ctl --player input key Enter --hold-frames 3
calyx_ctl --player pause
calyx_ctl --player step --frames 10
calyx_ctl --player object get Tank
calyx_ctl --player screenshot --target game --size 1920x1080 --out logs/shot.png
calyx_ctl --player shutdown
```

`launch --player` builds the one binary of the project's own package, as
[packaging](../design/project/standalone-player.md#the-release-build) does, and
starts it in the calyx-rust checkout. The player inherits the environment of
`launch`, so set [its variables](#measuring-the-standalone-player), such as
`CALYX_SCENE`, there.

The player supports these commands and refuses the others with an
`unsupported` error:

| CLI | On the player |
|---|---|
| `ping`, `info`, `shutdown` | `info` reports `is_simulating` false while the player is paused. `shutdown` closes the window |
| `play`, `pause` | the game runs from the start. `pause` holds time, the network, the scene and its input still, while the window keeps drawing. `play` goes on from there without catching up. `play --scene` is refused: start the player with `CALYX_SCENE` instead |
| `step --frames N` | runs N frames and pauses, also when the game was running. Each frame advances by the time that passed since the one before |
| `wait --frames N`, `wait --simulating BOOL` | paused frames count too |
| `objects`, `object get`, `component get` | read the running scene |
| `input key/click/move/text/raw` | needs no `focus-game`. `game` space is the whole window, and `viewport` space is refused |
| `screenshot --out F [--target game --size WxH]` | the game with its HUD, laid out for the requested size or for the window's. `game` and `window` give the same image, and `viewport` is refused. Size limits and errors are the editor's |
| `profiler read [--frames N] [--out FILE]`, `profiler start`, `profiler stop` | needs a window: a headless player draws no frames and refuses them. Paused frames count too. See [Measuring the standalone player](#measuring-the-standalone-player) |

A capture is rendered apart from the window, so it changes neither the window
nor the HUD's state, and the time it takes does not reach the game. It has its
own HUD state: it shows no hovered or focused element, and no scrolling. The
HUD is scaled as on the player's display. It leaves out the
[profiler view](../design/project/standalone-player.md#profiler-view) and ignores
its [switches](../design/project/standalone-player.md#switches). Water and grass move by the wall
clock, also while the player is paused, so two captures of one paused moment
differ there.

### Without a window

`launch --player --headless` starts the player without a window. It runs the
same game and HUD update as the windowed player. This script plays the
sandbox's arena from launch to shutdown:

```
export CALYX_SCENE=assets/game/scenes/arena.cxscene    # the scene to open, in Bash
calyx_ctl --player launch --project ./sandbox --headless
calyx_ctl --player input key Enter --hold-frames 3     # Play on the main menu
calyx_ctl --player wait --frames 60
calyx_ctl --player input key Enter --hold-frames 3     # Ready in the lobby
calyx_ctl --player wait --frames 150                   # the match starts
calyx_ctl --player input raw '[{"type":"key_down","key":"W"}]'
calyx_ctl --player step --frames 60                    # one second of driving
calyx_ctl --player input raw '[{"type":"key_up","key":"W"}]'
calyx_ctl --player object get Tank                     # the same transform on every run
calyx_ctl --player screenshot --target game --size 1920x1080 --out logs/arena.png
calyx_ctl --player shutdown
```

- Every frame advances the game by exactly 1/60 s, however long it takes to
  run. Frames run only while a `step`, a `wait` or an `input` script waits
  for them, and the game holds still between commands. The first frame of a
  script is the one that delivers its first event.
- `play` is refused, since the game cannot run on its own. `info` reports
  `is_simulating` false between commands.
- A script gives the same game states on every run of one build on one
  machine. This covers local games: a connection to another machine keeps
  real time. Objects that have no id in a file, such as the ones the game
  spawns, get a new id on every run. Game code that reads the wall clock or a random number, or
  iterates a `HashMap`, can still differ. Run one script from one client at a
  time.
- Connected gamepads are ignored and Steam is not started.
- A frame is drawn only for a screenshot, which first waits for the sky and
  the HUD's images to load. The HUD has one pixel per point. Without
  `--size`, a screenshot has the size of `CALYX_WINDOW` or else the
  project's window size. Water and grass still move by the wall clock, so the
  pixels of two runs differ there.
- The player needs a GPU. Without a usable one, without remote control or from
  a release package it stops with an error, which `launch` reports as an
  early exit and the player's log explains. To start it without `calyx_ctl`,
  set `CALYX_HEADLESS=1` and `CALYX_REMOTE_PORT`.
- `CALYX_VSYNC` and `CALYX_PROFILE` have no effect, and the `profiler`
  commands are refused, since the player draws no frames.

### Input while paused, and packages

Input that arrives while the windowed player is paused does not reach the
game, except that a key held down is still down after the pause. A release
package ignores `CALYX_REMOTE_PORT`; see
[Package folder](../design/project/standalone-player.md#package-folder).

## Command reference

Selectors: `object` accepts a game-object UUID or name (ambiguous names are an
error - use the UUID). `component` accepts a type UUID, a fully qualified type
name (`sandbox::health::ComponentHealth`), or the bare type name
(`ComponentHealth`).

| CLI | Protocol | Notes |
|---|---|---|
| `ping`, `info`, `shutdown` | `ping`/`info`/`shutdown` | `info` includes `assemblies_loaded`, `is_simulating`, `object_count`, `loaded_assets` (how many assets the registry's cache holds), and an `input_debug` block |
| `play [--scene PATH]`, `pause`, `stop` | `play`/`pause`/`stop` | same semantics as the top bar's buttons, so a fresh `play` runs the scene open in the editor, unsaved edits included (the project's `startup_scene` is only for the standalone player); `--scene` runs that scene file instead (refused while a simulation exists); `stop` discards simulation edits. Anything that pauses, stops, or replaces the simulation - these commands, a successful `load_scene`, or the top bar and scene loads in the editor UI - cancels an in-flight `step_frames` (that client gets a `cancelled` error) |
| `step --frames N` | `step_frames` | ensures simulation (a fresh start runs the open scene, so `play --scene` first to step a different scene file), advances exactly N editor frames, pauses, then responds; only one step may be in flight at a time, and disconnecting mid-step pauses the simulation |
| `wait --frames N` / `wait --simulating BOOL` | `wait_frames` / client-side polling | |
| `scene load/save/state` | `load_scene`/`save_scene`/`get_scene_state` | paths resolve against the editor's working directory (repo root when using `launch`). `save` registers a new file as an asset at once, so `load` opens it straight away, and refuses a path outside every asset root, which could never be loaded |
| `prefab open PATH`, `prefab save`, `prefab close [--discard]` | `open_prefab`/`save_prefab`/`close_prefab` | prefab mode: `open` sets the scene aside and makes the `.cxprefab` the authoring scene the object, component and transform commands edit; `save` writes the prefab asset only; `close` refuses unsaved changes without `--discard`. `info` reports the open prefab under `prefab`. `play`, `step`, `scene load` and `scene save` are refused while a prefab is open |
| `prefab instantiate PATH [--parent OBJ] [--position X Y Z] [--rotation X Y Z] [--scale X Y Z]`, `prefab update [PATH]` | `instantiate_prefab`/`update_prefab_instances` | `instantiate` adds a linked instance of the prefab as one undo step, under `--parent` or at the scene root, and returns its root `id`, `parent`, `local_transform` and `world_transform`. The options set the instance root's local transform (rotation in XYZ Euler degrees, as `transform`); a part left out keeps the prefab root's value. An unknown `--parent` is `not_found` and adds nothing; `get_object` reports each instance object's `prefab_link`. `update` updates the scene's linked instances of that prefab (of every prefab without a path) from the saved asset as one undo step, keeping root transforms, object ids and overrides, and returns counts (`instances`, `added`, `removed`, `unlinked`, `kept_overrides`). Saving a prefab never updates instances by itself; `update` is refused while a prefab is open or a simulation scene exists |
| `asset open PATH [--unsaved save\|discard\|cancel]` | `open_asset` | opens the asset as a double-click in the content browser does, through the same open-asset dispatch: a scene loads into the scene view, a prefab opens in prefab mode, an animation graph is selected and the Animator tab comes to the front, a shader opens in the OS default app, and any other asset is selected for the inspector. Returns `outcome` (`opened`, `selected` or `prompted`), `selection`, `scene_file`, `scene_dirty` and `prefab`. When the open scene has unsaved changes, a scene open raises the Save / Don't Save / Cancel prompt; `--unsaved save`, `--unsaved discard` or `--unsaved cancel` answers it (`save` is refused for a scene with no file), and without `--unsaved` the prompt stays open in the editor and the outcome is `prompted`, or a [headless editor](#the-editor-without-a-window) refuses the open. Scene and prefab opens are refused (`bad_request`) during play, and scene opens while a prefab is open |
| `asset save PATH` | `save_asset` | writes the loaded asset back to its file, as Save in the asset inspector's menu; refused for an asset that is not loaded |
| `profile create OBJ PATH`, `profile get PATH`, `profile set PATH JSON` | `create_post_process_profile`/`get_post_process_profile`/`set_post_process_profile` | post-processing profiles (`.cxpostfx`, see `docs/design/post-processing/architecture.md`). `create` does what "Create profile" in a volume's inspector does, as one undo step: writes a profile with the volume's look at `PATH` (a `.cxpostfx` file inside an asset root, refused before anything is written otherwise), points the volume at it and removes its effect components; prints the profile's `id`. `get` prints the loaded profile; `set` replaces it as its inspector edits it, so every volume using it renders the change on the next frame, without writing the file (`asset save` writes it). Point a volume at a profile with `component set`, giving its `profile` field the id |
| `objects`, `object get/create/delete` | `list_objects`/`get_object`/... | `get_object` returns local + world transforms, the component list and `disabled_components`, the components the object holds disabled; `delete` clears the editor selection when it removes the selected object or one of its ancestors, and answers once the objects are gone, at the end of the frame or at once in a [headless editor](#the-editor-without-a-window) |
| `object parent OBJ PARENT`, `object parent OBJ --root` | `set_parent` | moves the object, with its descendants, under `PARENT` (after its children) or to the scene root, keeping its world transform, as one undo step; prints the object's `id`, `parent`, `local_transform` and `world_transform`, as `object get` names them. A parent that is the object itself or one of its descendants is `bad_request`, and so is a parent with zero scale on an axis, or one whose non-uniform scale would shear an object turned off its axes, since a local transform holds no shear. A selector that matches nothing is `not_found`. None of these refusals changes the scene. Objects of a linked prefab instance can be moved as in the hierarchy panel: an object moved out from under its instance root stays part of the instance for `prefab update` |
| `component get/set/add/types` | `get_component`/`set_component`/... | `set` replaces the whole component; fields missing from the JSON fall back to serde defaults, so round-trip `get` first and edit. `add` refuses a component the object already has (use `set`) and refuses `ComponentID`. `set` on `ComponentID` may rename but never change `id`, which indexes the object |
| `component enabled/enable/disable OBJ COMPONENT` | `get_component_enabled`/`set_component_enabled` | the scene's enabled state of one component, the switch in the inspector header. `enabled` prints `{"enabled": bool}`. Systems such as camera selection, physics, post-process volume selection, rendering, lights, particles and component hooks skip a disabled component; `get`/`set` never carry the state. Only components that opt in through `Component::can_disable` can be disabled (camera, collider, rigid body, global and local post-process volumes and their post-process effect components, mesh, skinned mesh, every light, particle system, animator, third-person camera, audio source and audio listener); `enable`/`disable` on any other, such as a bone or `ComponentTransform`, is `bad_request` ("X cannot be disabled"), and a component the object lacks is `not_found` |
| `transform OBJ --position X Y Z [--rotation X Y Z] [--scale X Y Z] [--world]` | `set_transform` | rotation is XYZ Euler degrees |
| `select OBJ...`, `pick X Y --space S --target T` | `select`/`pick` | the first object of a `select` is the main one, which the inspector and the gizmo show; pick uses the GPU object-id buffer of the chosen renderer |
| `view lit\|albedo\|normals\|material\|emissive` | `set_scene_view` | what the editor's scene view shows, as its View list: the lit image, or one G-buffer target in its place (see `docs/design/rendering/gbuffer.md`). `screenshot --target viewport` captures it |
| `viewport-camera [--position X Y Z] [--look-at X Y Z]` | `viewport_camera` | places the editor's viewport camera at a world position, facing a world point, upright (pitch within ±89°, as when flying); flying it with the mouse and keys then carries on from there. Prints its `position` and `forward` direction, and without options only prints them. Use it to put the scene view where a camera-dependent effect, such as a local post-process volume, can be checked |
| `focus-game [--release-grab]` | `focus_game` | brings the Game tab to the front, or opens it when it is closed, and grabs gameplay input focus; not needed in a [headless editor](#the-editor-without-a-window) |
| `input key/click/move/text/raw` | `inject_input` | see below |
| `screenshot --target window|game|viewport --out F [--size WxH]` | `screenshot` | PNG. An [editor without a window](#the-editor-without-a-window) differs as described there; in the windowed one, `window` includes the whole UI, `game`/`viewport` are the render textures. `game` works without the Game tab active: once the tab has been shown it is rendered every frame at the tab's size, and before that a game capture renders it on demand at the Scene viewport's size (or the window's). It fails with `bad_request` when the scene has no enabled camera, or when nothing has a size yet, naming `focus-game`. `--size 1920x1080` (protocol `size: [w, h]`, `game` only) renders the game view offscreen at that size, in edit or in play, and paints the scene's HUD over it as the Game tab would at that size, so the capture is what a player sees in a window that size; the Game tab, its HUD and its input are left as they were. Each side must be 2 to 8192 pixels (or the GPU's texture limit), else `bad_request` |
| `profiler read [--frames N] [--out FILE]`, `profiler start`, `profiler stop` | `read_profile`/`set_profiler_capture` | the frame profiler (see below), in the editor and in a player with a window. `read` profiles the next N frames (default 120, at most 600), with capture on for them, and prints their profile once the GPU has reported their timings. `--out` also saves the profile, the printed `data`, to a file. `calyx_ctl` writes it, so a relative path resolves against its own working directory. `start` and `stop` turn capture on and off, as the Profiler panel's Capture checkbox does. A stop does not end the capture that a pending `read` or `CALYX_PROFILE` needs, and `capturing` in the answer tells whether capture is still on |
| `profiler compare BEFORE AFTER` | none | prints what changed between two profiles saved with `profiler read --out`, without a running editor or player. See [Comparing two profiles](#comparing-two-profiles) |
| `package [--build release\|debug] [--out DIR]` | `package` | packages the project's game into a folder that runs on another PC, and prints its `path` once the release build is done, or the build's error (`bad_request`). Refused (`bad_request`) while another package is being made. It waits up to an hour, since the first build compiles the engine. It packages the files on disk, so `scene save` first. `DIR` resolves against the editor's working directory, as scene paths do. See [Making a package](../design/project/standalone-player.md#making-a-package) |
| `raw '<json>'` | any | escape hatch for the full protocol |

Edits to the authoring scene (`object create/delete/parent`,
`component set/add/enable/disable`, `transform`, `prefab instantiate`) are recorded in the editor's undo history like panel edits; edits
made while a simulation scene exists are discarded by `stop` and not recorded.

## PR screenshots

Take PR screenshots of the game in play at 1920x1080, so they show the in-game
camera and HUD at one size. Get the game to the state to show, as in the
[quick start](#quick-start), then:

```
calyx_ctl --headless screenshot --target game --size 1920x1080 --out logs/shot.png
```

A change to an editor panel needs `screenshot --target window` from an editor
with a window.

TAA (`method` of the Anti-Aliasing component) blends the frames of a view that
is drawn every frame. A capture that draws its own single frame shows FXAA
instead: every one with `--size`, from the player, of the Scene view or
without a window. To see TAA, show the Game tab in the windowed editor and
capture `--target game` without `--size`.

## Profiling

`calyx_ctl profiler read --frames N` measures where the next N frames
go, so a change can be measured before and after without a debugger or
hand-placed timers. It prints one JSON object (`calyx_engine::profiler::ProfileReport`):

- `frame`, `cpu`, `gpu`: wall-clock frame time, the main thread's time in its
  top-level scopes (the editor's `update`; eframe's tessellation, painting and
  present are outside it), and the GPU's time in the timed passes, each as
  `avg_ms`, `max_ms` and `last_ms` over the window. `frames` and `gpu_frames`
  count the frames and those whose GPU timings arrived. `frame` also has
  `p95_ms` and `p99_ms`, the times that 95 and 99 percent of the frames took at
  most.
- `threads`: per thread, the main thread first, the tree of CPU scopes, each
  with `name`, `avg_ms`, `max_ms`, `last_ms`, `calls` (average per frame) and
  `children`. A frame in which a scope did not run counts as zero. Scopes cover
  the editor's update phases (`Remote commands`, `Render views`, `Window` with
  one `Panel (<name>)` each, `Game update`, ...), the scene's update
  (`Physics`, `Component updates` with one `Update hook (<type>)` per
  component type), the HUD (`HUD build`, `HUD hook (<type>)`), the
  editor's `Draw collection` under `Render views`, collected once a frame
  for both views, and each renderer's preparation steps under `Render scene
  (<view>)` (`View assets`, `Gizmos`, `Draw list`, `Mesh data`, `Lights`,
  `Materials`, `Shadows`, ...; a renderer drawing without shared draws, such
  as the player's or a thumbnail's, has its own `Draw collection` there).
- `gpu_passes`: per view (`Scene view`, `Game view`, their `... finalize`),
  the timed passes (`Shadows`, `G-buffer`, `SSAO`, `Lighting`, `Forward`,
  `Skybox`, `Particles`, `Resolve` above one sample, `Post-process` with
  one entry per chain pass, `Overlays`), plus `Particle simulation` and
  `UI`, the egui pass. `Shadows` splits into `Cascade 0` to `Cascade 3` and
  `Spot atlas`. `G-buffer` and `Forward` split by shader, named after it
  (`gbuffer` for the PBR meshes, `water_gbuffer`, ...): these are timed
  inside the pass, which needs `TIMESTAMP_QUERY_INSIDE_PASSES`, and are
  approximate, since the GPU overlaps a pass's draws.
- `counters`: what the frames drew and what their scene held, each with `name`,
  `avg`, `max` and `last` over the frames that have it. One that no frame has is
  left out.
  - `Draw calls`, `Triangles` and `Instances` cover everything the scene renderer
    submits for the game view: the meshes in every pass and shadow map, the
    particles and the full-screen passes. A mesh drawn into three shadow maps and
    the G-buffer is four draw calls. The triangles are those of every instance,
    before the GPU clips or culls any. Draws by egui, which include the HUD, are
    not counted, and neither is compute work.
  - `Static batches drawn` and `Static batches culled` are the ones in and out of
    the camera's view. A shadow map can still draw a culled one. `Shadow lights` is
    the number of lights that got a shadow map.
  - `Texture bytes` and `Buffer bytes` are the GPU memory of the whole device, not
    of one view. Textures include render targets and what egui draws with. In the
    editor they include the Scene view's and the thumbnails' too.
  - `Objects` counts as `info` does. `Rigid bodies` and `Colliders` are those in the
    scene's physics. `Live particles` is how many the CPU has started whose lifetime
    has not ended. The GPU moves them, but does not end one early.

  The player counts its game view. The editor counts the view of its Game panel,
  which it renders once the panel has been shown, also when another tab covers it.
  A frame without a game view, such as one that loads a scene, has none of the first
  six counters, rather than zeros.
- `slowest`: the 10 slowest frames of the window, slowest first, each with its
  `index`, `frame_ms`, `cpu_ms`, `gpu_ms`, `threads` and `gpu_passes`. Their
  scopes and passes have `name`, `ms`, `calls` and `children`. `gpu_ms` is
  absent when a frame's GPU timings did not arrive. Frames in which the player
  loads a scene are left out, from the one that changes the scene to the first
  that shows the new one. They still count in `frame`, so its `max_ms` can be
  higher than the first `frame_ms` here.
- `gpu_timing`: `available` and, when something is missing, the `reason`:
  GPU timing needs the adapter's `TIMESTAMP_QUERY` and
  `TIMESTAMP_QUERY_INSIDE_ENCODERS`, and the `UI` pass also
  `TIMESTAMP_QUERY_INSIDE_PASSES`. Without them `gpu` and `gpu_passes` stay
  empty and the CPU numbers still come.

The editor's Profiler panel shows the same report. Its slowest frames go further
back than its window: to the start of recording, or to the last click on Reset.
Click one to see its scopes in place of the averages.

The standalone player shows it over the game with F3, in the
[profiler view](../design/project/standalone-player.md#profiler-view).

Capture off costs
one atomic load per scope; to measure without any scopes, build with
`RUSTFLAGS="--cfg calyx_no_profiling"` (in its own `CARGO_TARGET_DIR`, as it
rebuilds everything). The standalone player answers the same
commands; see below.

### Comparing two profiles

`calyx_ctl profiler compare BEFORE AFTER` prints what changed between two files
that `profiler read --out` saved. It needs no running editor or player. It prints
one JSON object with these fields:

- `frame_avg_ms`, `frame_p95_ms`, `frame_p99_ms`, `cpu_avg_ms` and `gpu_avg_ms`,
  each with `before`, `after` and `change`, which is after minus before. A value
  that a report lacks is `null`, and so is its change. Reports saved before the
  profiler had percentiles lack those.
- `gpu_passes_avg_ms` and `cpu_scopes_avg_ms`: every pass and scope of either
  report, largest change first in either direction. Each has its `path`, such as
  `main / Player update / HUD`, which starts with the thread for a scope. One
  that only one report has counts as zero in the other and has the `status`
  `added` or `removed`. A renamed scope is therefore listed twice.
- `counters_avg`: the averages of the counters, largest change first as a share of
  the larger value, since bytes and draw calls have no common unit. A counter that
  only one report has is marked like a pass. The list is `null` when a report was
  saved before the profiler had counters.
- `frames` and `gpu_frames`: how many frames each report averages. Maximums are
  not compared, since more frames give a higher one.
- `gpu_timing_reason`: why a report lacks GPU timings, only when one does.
  `gpu_passes_avg_ms` is `null` when a report has none at all.

Values have four decimals, and times are in milliseconds. A time includes that of
the scopes nested in it, so a parent and its child often show the same change. One
pair of reports does not tell a change of the build from the spread between runs; see
[Per-pass GPU breakdown](#per-pass-gpu-breakdown).

### Scopes in game code

The engine times every component hook as a whole, as `Update hook (<type>)` and the
like. To split a slow one, open scopes in it:

```rust
use calyx_engine::profile_scope;

fn update(/* ... */) {
    let targets = {
        profile_scope!("Find targets");
        find_targets(scene)
    };
    profile_scope!("Aim");
    aim_at(targets);
}
```

- A scope lasts until the end of the block it is in, and shows under the hook that
  opened it.
- Scopes of one name under the same parent are one entry with their times and calls
  added up. A second argument, `profile_scope!("Aim", object_name)`, makes one entry
  per value, such as `Aim (Sentry)`. It is evaluated only while recording.
- Look at them in the standalone player, with F3 or `calyx_ctl --player profiler
  read`. In the editor the project is a DLL with a copy of the profiler of its own,
  whose capture stays off, so its scopes record nothing there.

### Measuring the standalone player

`calyx_ctl --player profiler read` measures a player with a window. To look at
the numbers while playing, press F3 or run `calyx_ctl --player input key F3`; see
[Profiler view](../design/project/standalone-player.md#profiler-view). These
environment variables, set for its `launch`, prepare it:

- `CALYX_SCENE`: a scene to open in place of the project's `startup_scene`,
  relative to the project directory (`assets/game/scenes/arena.cxscene`).
- `CALYX_VSYNC=0`: present without waiting for vertical sync, so the frame
  time is the player's own and not the display's refresh interval.
- `CALYX_PROFILE=<file>`: for a player that no command measures, profile
  every frame and append a `ProfileReport`,
  the JSON `profiler read` prints, to `<file>` every 600 frames, one per
  line. A thread of its own makes and writes each report, so that the frames
  it covers do not include that work. `CALYX_PROFILE=1` only logs the reports, as
  `calyx_engine::runtime::player::profile_log` `info` records in the player's log
  (`logs/calyx_player_<timestamp>.log`).
- `CALYX_WINDOW=<width>x<height>`: the window's inner size in physical
  pixels, in place of the project's window size in points, so the player
  renders `1920x1080` whatever the display's scale. Check it from another
  process with `GetClientRect` on the player's window, called from a thread
  made per-monitor DPI aware (`SetThreadDpiAwarenessContext(-4)`); a
  DPI-unaware caller reads a scaled size.

To see what the render scale, the shadows or one post-processing effect costs, turn it
down with the [switches](../design/project/standalone-player.md#switches) of the detailed
view and read another profile. A report does not say which switches were changed.

To measure the arena in a playing match, run this in Bash from the repository
root. `launch` builds the release player and starts it with the libraries it
needs:

```
export CALYX_SCENE=assets/game/scenes/arena.cxscene CALYX_VSYNC=0 CALYX_WINDOW=1920x1080
calyx_ctl --player launch --project ./sandbox --release
calyx_ctl --player input key Enter --hold-frames 3     # Play on the main menu
sleep 2
calyx_ctl --player input key Enter --hold-frames 3     # Ready in the lobby
sleep 10                                               # the match starts
calyx_ctl --player profiler read --frames 600 --out logs/arena-profile.json
calyx_ctl --player shutdown
```

The keys go to the player alone, so it needs no focus, but its window must stay
unminimized. A report of the menus or the lobby has a `depth_of_field` chain
pass, their blurred backdrop, and costs the GPU more than the match. Quote
`frame`, `cpu` and `gpu`, and the scopes under `Player update`. Without
`CALYX_WINDOW` the window opens at the project's `[window]` size, in points.

### Per-pass GPU breakdown

To see where the player's GPU time goes, average each entry of
`gpu_passes` over a few `profiler read` reports of a match, nested as the report nests
them: `Game` (shadows, G-buffer, SSAO, lighting, forward, skybox,
particles), `Game finalize` (resolve and the post-processing chain: bloom,
tone mapping, colour grading, ink outlines, fog of war, FXAA or TAA, ...) and `UI`.
`gpu` is their sum per frame. Other editors and players on the machine
share the GPU and inflate every pass, so before comparing two builds:

- run each build from a checkout of its own revision, since the player
  loads shaders from the repository's `assets` at run time;
- alternate the builds run by run, for three rounds or more, and report
  the spread of `gpu` over the rounds, not one run;
- note which other `game.exe` or `calyx_editor.exe` processes ran during
  each run, and discard runs that overlapped a busy one.

For a denser map than the arena, measure a copy dressed to four times its
density: every static mesh leaf of the arena (an object with a mesh, no
children, and no tank, health or sentry component on it or an ancestor)
copied three more times in place, under the same parent, with new ids.
Save it beside the arena in `assets/game/scenes/` with a `.meta` of its own
id, point `CALYX_SCENE` at it, and keep it out of commits. Its copies
overlap, so it overstates overdraw and vertex work against a map whose
dressing is spread out.

## Input injection

Synthetic input is injected through eframe's `raw_input_hook`, so it flows
through egui exactly like OS input and reaches both editor widgets and the
game `Input` path. `inject_input` responds only after the last scheduled event
has been delivered.

- **With a window, call `focus-game` before gameplay input, then `wait --frames 2`.** Game
  input is gated on the Game panel holding focus and being visible; the panel
  rect used to resolve `game`-space coordinates is cached from the previous
  frame, so freshly activated tabs need a frame or two.
- Coordinate spaces: `window` = egui points in window space (what
  `query_panels` reports); `game`/`viewport` = 0..1 normalized inside that
  panel's image. Screenshots are physical pixels: multiply points by
  `pixels_per_point` from `query_panels`.
- The Game tab keeps the chosen aspect ratio (Play initially uses the
  project's window aspect). Its input rect and HUD cover the drawn image,
  excluding any letterbox bars; the render texture uses that rect's size in
  physical pixels. With aspect set to None, the image fills the tab. Resuming
  or stepping an existing play session keeps this selection.
- `input raw` takes an `InputEventSpec` array for scripted sequences, e.g.
  `[{"type":"key_down","key":"W"},{"type":"wait","frames":30},{"type":"key_up","key":"W"}]`.
  Key names are egui names (`W`, `Space`, `Escape`, `ArrowLeft`). `key_down`,
  `key_up` and `key_press` take modifiers:
  `{"type":"key_press","key":"Z","modifiers":{"ctrl":true}}`.
- Pointer events take a frame each, as a real mouse delivers them: a
  `pointer_move`, `pointer_down`, `pointer_up` or `click` that would share a
  frame with an earlier pointer event moves to the next frame, and the cursor
  follows it; `pointer_up` releases one frame after moving to its position.
  So a drag needs no waits. A right-drag (`"button":"middle"` for the middle
  button) that turns an orbit camera:

  ```
  calyx_ctl input raw '[{"type":"pointer_down","x":0.5,"y":0.5,"button":"secondary","space":"game"},{"type":"pointer_move","x":0.55,"y":0.5,"space":"game"},{"type":"pointer_move","x":0.6,"y":0.5,"space":"game"},{"type":"pointer_up","x":0.6,"y":0.5,"button":"secondary","space":"game"}]'
  ```

  Script coordinates default to `window` space. egui starts a drag once the
  pointer is more than 6 points from the press (or the button has been held
  for 0.8 s), and drops the motion before that, so make the first step
  longer than that. Windows PowerShell 5.1 strips the double quotes from a
  native command's arguments, so escape them there:
  `calyx_ctl input raw ($json -replace '"', '\"')`.
- One bucket is allocated per frame a script spans, so a script may not span
  more than 36000 frames (ten minutes at 60 fps). `key_press` schedules its
  release `hold_frames` later but does not advance the cursor, so holds in one
  script overlap; use `wait` to sequence events.
- Keep hands off the real mouse/keyboard while injecting - OS input
  interleaves with synthetic events.

## Timing and determinism

- For repeatable results, run the player [without a window](#without-a-window)
  or [the editor without one](#the-editor-without-a-window): every frame there
  advances the game by exactly 1/60 s.
- The windowed editor runs on wall-clock delta time, so distances travelled per frame
  vary. Use tolerant assertions, or prefer `pause` + `step --frames N` for
  repeatable sequencing.
- Deferred commands (`step`, `inject_input`, `wait`, screenshots) complete on
  later frames; `calyx_ctl` scales its timeout with the frame count.
- A window must stay visible (not minimized) - frames and screenshots stall
  when Windows suppresses presents.

## Pitfalls

- **Only a human can answer a file dialog.** The editor goes on while one is
  open, and so do commands, but it stays on the desktop and no other opens until
  it is closed. Use the path-based `scene load`/`scene save` instead of driving
  the Open scene and Save commands via clicks.
- **Wait for `assemblies_loaded`** (`info`) before loading a scene that uses
  project components; loading earlier silently drops those components.
- **Scene paths**: `scene load` canonicalizes, but prefer paths relative to
  the repo root (the editor's working directory under `launch`).
- **Logs**: the editor writes `logs/calyx_editor_<timestamp>.log` and the
  player `logs/calyx_player_<timestamp>.log` in its working directory, or in
  its [package folder](../design/project/standalone-player.md#package-folder)
  when it runs from one. Remote
  commands are logged at debug level (`CALYX_LOG=calyx_editor=debug`). The
  filter is built in layers, each taking precedence over the one before:
  1. the defaults:
     `calyx_core=info,calyx_scene=info,calyx_render=info,calyx_engine=info,calyx_editor=info,sandbox=info`
     in the editor, and the four engine crates and the game's own crate in the
     player;
  2. `RUST_LOG`;
  3. `CALYX_LOG`.

  A directive naming a target (`calyx_engine=debug`) replaces the earlier
  layers' directive for that target and leaves the other targets alone. A
  bare level (`off`, `warn`) only sets the level of targets no directive
  names, such as `wgpu_core`, so a machine-wide `RUST_LOG=off,...` set for
  other tools does not hide engine records. To silence or quieten a Calyx
  target, name it: `CALYX_LOG=calyx_engine=warn`. That is
  the runtime and remote control only: the base modules, such as `reflect`, log
  as `calyx_core`, the renderer as `calyx_render`, and the other modules, such
  as `assets` and `net`, as `calyx_scene`. An empty variable adds
  nothing; one that does not parse is ignored and logged as a warning. The
  log's first lines name the variables applied.
- **Worktrees on Windows**: building in a git worktree under
  `.claude/worktrees/` can push native build scratch paths past the Windows
  path limit. Set `CARGO_TARGET_DIR` to a short path whose last component is `target`
  (e.g. `C:\Users\<you>\.calyx\target` - the editor test suite asserts the
  directory name) before building there; `calyx_ctl launch` honors it, and
  the editor's assembly build inherits it via the editor exe location.
- **No auth**: the server is localhost-only and trusts every connection. It is
  a development tool.
