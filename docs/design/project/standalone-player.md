# Standalone Player

A project runs outside the editor through
`calyx_engine::runtime::run_player(project_directory, plugin_main)`, which
owns the standalone window, GPU setup, frame loop, input, HUD and scene
rendering.

Code: `crates/calyx_engine/src/runtime/player.rs` with `console.rs` and
`crash_log.rs` beside it;
`crates/calyx_scene/src/steam.rs` holds the Steam connection;
the project file is read through `calyx_project::Project` and the package
manifest through `calyx_project::package`.

## What it does

- It reads the project's startup scene and window settings from
  `project.toml`, registers the linked project's component types before
  loading the scene, and runs until the window closes.
- The player binary links the project crate as an `rlib` (the project's
  `[lib]` builds both `cdylib` and `rlib`), so player and game code share one
  engine build and the [project assembly](project-assembly.md) DLL rules do
  not arise.
- It uses the same asset loader as the editor, so the project needs its
  assets locally, including any licensed imports. It finds the engine's own
  assets the same way too, without relying on the working directory: see
  [Engine assets](project-assembly.md#engine-assets). A player on a
  machine without the calyx-rust checkout it was built from runs from a
  [package folder](#package-folder), whose assets are in one file.
- It clears the game view to the main camera's `clear_color` each frame, as
  the editor's Game panel does, so a scene without a sky light shows that
  color. Both get it from `ComponentCamera::camera`, whose render `Camera`
  carries it.
- It logs to `logs/calyx_player_*.log` in the working directory, or in the
  package folder when it runs from one. The default filter is `info` for the
  engine and for every linked crate that declares a reflected type, so the
  game's own crate is in it.
  `RUST_LOG` and `CALYX_LOG` [layer over it](../../process/agent-loop.md#pitfalls).
- An error that stops it, a failed GPU device included, and every panic are
  written to the log as well as to stderr. A packaged game that opens a window
  also shows the error in a message box, but not a panic. A panic is logged with its
  backtrace, which has names only on a PC with the `.pdb` file of that build.
- Game code reaches the player through `runtime::HostCommand`; the player
  closes its window on `Quit`, and on `Fullscreen` the window fills the screen
  or is a window again.
- It renders at the window's size once that has stayed the same for 150
  milliseconds. While the user drags the window's edge, the game renders at the
  last such size and shows stretched over the window, with the proportions of
  the window. This saves making new render targets on every frame
  of the drag. A vignette and particles that face a direction are stretched
  until the size settles.
- The last line of its log is `The player closed` when it closed normally. A log
  that ends with neither that nor an error is from a player that was killed or
  crashed outside Rust code.
- On Windows the log of a packaged game also says how it ended when that was not
  normal: the exit code, and for a crash outside Rust code the module and the
  offset in it. The stack of a crash or a panic is listed in the same way, to look up in
  the `.pdb` file of that build, which a package does not contain. An abort or a damaged
  heap leaves only the exit code, and Windows' event log names the module, under
  `Application Error`. A copy goes to `%LOCALAPPDATA%\<executable>\crashes`, since a
  new package removes the `logs/` of the last one. The game starts its executable a
  second time for this, and that process waits for the game to end. It misses the
  end when both processes are killed together.
- Its window opens before the game loads, and a scene's assets load before
  its first frame; see [Loading a scene](#loading-a-scene).
- F3 shows where its frames go; see [Profiler view](#profiler-view).
- With `CALYX_REMOTE_PORT` set, `calyx_ctl --player` can control it; see
  [Controlling the standalone player](../../process/agent-loop.md#controlling-the-standalone-player).
- With `CALYX_HEADLESS=1` as well, it opens no window and only remote
  commands advance the game; see
  [Without a window](../../process/agent-loop.md#without-a-window). It opens
  no console either.

## Loading a scene

Code: `startup.rs`, `scene_assets.rs` and `game.rs` in
`crates/calyx_engine/src/runtime/player/`.

The window opens first and shows a plain dark color. The project's asset
list, the startup scene and the renderer's shaders load on a thread of their
own, and the scene's start hooks run when that is done.

The player then loads the scene's assets on the asset registry's background
threads and shows the scene once all of them are in. This happens whenever
the current scene changes, so it covers the startup scene and one loaded
during play. The first frame has the scene's meshes, textures and
[sky](../rendering/skies.md#lighting-maps).

- The assets are the ones the scene's components name by id, disabled
  components included, and the ones that a material, prefab, animation graph
  or post-processing profile among them names in turn. An asset that game
  code or a HUD loads by name loads when it is first used.
- An asset that is missing or fails to load is logged, and the scene starts
  without it.
- The scene does not update while its assets load. Time and the network go
  on frame by frame, so a session stays connected, spawns and destroys from
  other peers reach the scene, and game messages wait until the game reads
  them. The first update is one frame long.
- Remote commands wait until the scene runs, and frames that only wait for
  assets do not count for `step` or `wait`.
- The [headless player](../../process/agent-loop.md#without-a-window) has no
  window to keep answering. It waits for the assets inside the frame, so the
  load takes no game time and a script gives the same states on every run.

An error in loading the game closes the window and stops the player.

The editor does not wait: it draws a scene without its sky until the sky has
loaded.

## Profiler view

Code: `crates/calyx_engine/src/runtime/player/overlay.rs`, which shows
`runtime/profile_view.rs`. The editor's Profiler panel shows the same.

F3 goes from no view to the compact one, to the detailed one, and back. F4 holds
the numbers still while the game and the recording go on. A second F4 lets them
change again. A release package has no view, and F3 does nothing there. Every
other player with a window has it, a debug package too.

- **Compact**, at the bottom right: the frame rate, the times of the frame, the
  main thread and the GPU, the 95th and 99th percentile, and a graph of the last
  120 frames. The line under the graph has the size the game renders at, whether
  the engine was built with optimizations, and whether vertical sync is on. When
  the GPU cannot time its passes, the next line says why.
- **Detailed**, along the right side: the same, then the [switches](#switches), the
  averages of the [counters](../../process/agent-loop.md#profiling), the 10 slowest
  frames and the tree of CPU scopes and GPU passes. In a wide window the counters lie
  beside the slowest frames. Where the scopes get too little room under the rest, the
  whole view scrolls. A counter that no frame has shows a dash. The
  GPU memory is that of the whole game, not only of the scene. A click on a
  slow frame shows its scopes in place of the averages. A click on a scope hides or
  shows what is in it. Reset forgets the slowest frames.

The numbers change four times a second. They mean what
[the profile's fields](../../process/agent-loop.md#profiling) mean:

- The time of a frame covers more than the CPU scopes do. The window library
  paints and presents the frame after `Player update` ends, and with vertical
  sync it waits for the display there. The CPU and the GPU can then both take less
  time than the frame. Set
  [`CALYX_VSYNC=0`](../../process/agent-loop.md#measuring-the-standalone-player)
  before the start to leave that wait out.
- `Profiler overlay` is the view's own CPU time. Its GPU time is in the pass `UI`,
  with the HUD's.
- The slowest frames go back to when recording started, which is when the view
  opened unless something else was already recording. Frames that load a scene are
  not among them.

The view records only while it is open, but closing it does not stop what
`CALYX_PROFILE` or a `profiler` command records.

The detailed view takes the clicks, the drags that begin on it and the wheel over
it, so the game and its HUD do not get them. The keyboard, the gamepad and the
mouse beside the view stay the game's, and the game still knows where the pointer
is. The compact view takes nothing. F3 and F4 reach the game too, in case it binds
them. The view also works while the game is paused through
[remote control](../../process/agent-loop.md#controlling-the-standalone-player)
and while a scene loads.

### Switches

Code: `crates/calyx_engine/src/runtime/player/switches.rs`.

A pass time does not tell what limits a frame. Turning one thing down and watching
the frame time does. The detailed view changes these while the game runs:

- **Render scale**: the game renders at 100, 75 or 50 percent of the window's width
  and height, and shows stretched over the window. The HUD and the view keep their
  full resolution, and the mouse aims as before. The line under the graph has the
  size the game renders at.
- **Shadows**: off, no light gets a shadow, no shadow pass runs and the shadow maps
  are freed.
- **Effects**: one switch for each post-processing effect that the scene has active
  in the view, the project's own included. An effect that is off runs no pass. Colour
  Grading and Vignette share one, which runs while either is on. Without Tone Mapping
  the bright parts of the image are cut off at white, and the exposure has no effect.

The switches apply on top of the scene and change nothing in it. Nothing saves them,
so the next start has everything on. Until then they stay as they are, also when the
scene changes and while the view is closed, so `calyx_ctl --player profiler read` can
measure without the view. The compact view lists what is changed, the detailed one
shows `Switches (changed)`, and Reset all puts everything back.

`calyx_ctl --player screenshot` ignores the switches: it renders the game as its scene
asks. Capture the window itself to see them. Vertical sync is no switch, since it is
fixed when the window opens; set `CALYX_VSYNC` before the start.

## Title and executable name

The editor's [settings](#the-settings-dialog) set both, with the icon, window size,
startup scene, [maximum sky size](#maximum-sky-size),
[volumes](../engine/audio.md#volumes) and [packaged assets](#unused-assets).

- `title` under `[runtime.window]` is the window's title. Unset, it is the
  project's `name`.
- `executable_name` at the top level never holds an extension. Unset, it is
  the title in Pascal case without the characters Windows forbids: "My Game"
  gives `MyGame`. [Packaging](#making-a-package) names the executable after it.

## Unused assets

[Packaging](#making-a-package) leaves out the engine's assets that the game does
not use, and keeps all of the project's. Two settings at the top level of
`project.toml`, both on the Package page of the editor's settings, change that:

```toml
extra_assets = ["models/die", "cards/", "engine/meshes/teapot"]
leave_out_unused_assets = true
```

- `extra_assets` names assets that only code loads, which the packager cannot
  see. Each is packed with everything it uses. A name is the asset's path in
  its asset folder without the extension, as `AssetRegistry::load` takes it. One
  that ends in `/` is a folder and means everything below it. A name that no
  asset has stops the packaging with an error.
- `leave_out_unused_assets` leaves out the project's unused assets too. List
  what the game's code loads by name first, such as the images of its HUD and
  the scenes and prefabs it opens later.

[Which assets are packed](../assets/asset-files.md#which-assets-are-packed) has
the full rule. The dialog and the editor's log list every asset left out. When
the game asks for one of them, its log has an error with the asset's name.

## Maximum sky size

`max_sky_width` at the top level of `project.toml` makes
[packaging](#making-a-package) scale every wider sky, the engine's included,
down to that width in pixels, keeping its proportions. It is unset by default,
and then skies keep their size. The Package page of the editor's settings shows
it as "Maximum sky size".

- Skies are often the largest files in a package. Half the width is about a
  quarter of the size and of the GPU memory, and looks blurrier; see
  [Sharpness](../rendering/skies.md#sharpness).
- Only the package changes. The files in the project keep their size, and so
  does the sky in the editor and in a player outside a package.
- Each pixel becomes the average light of the area it covers. The left and
  right edges still meet, since no area reaches over them.

## Steam

A game connects to Steam when two things are set:

1. The engine's Cargo feature `steam`, which is off by default. A project
   turns it on in its own `Cargo.toml` and in its
   [editor package](project-assembly.md#a-project-outside-the-workspace),
   since both must link the same engine build:

   ```toml
   # Cargo.toml and editor/Cargo.toml
   calyx_engine = { path = "../calyx-rust/crates/calyx_engine", features = ["steam"] }
   ```

   Give the path from each manifest's own folder.
2. `steam_app_id` at the top level of `project.toml`. Valve's test ID is
   `480`. The editor's settings do not show it, and saving them keeps it.

The player starts Steam before eframe creates the GPU device, because Steam's
overlay hooks the device as it is created. It handles Steam's callbacks once
a frame, before the game updates. Steam sees the app ID from the project
file, so no `steam_appid.txt` is needed.

Game code reads the connection from `Resources::steam`: `is_available()`, and
`player_name()` for the player's Steam name. Both exist without the feature,
and then report no Steam. [Steam sessions](../net/networking.md#steam-sessions)
covers lobbies, invites and playing over Steam. When Steam does not start, the log has a warning
with the reason and the game runs without it. An app ID without the feature
gives such a warning too.

The editor never starts Steam, so Steam is unavailable in play mode. Neither does
the [headless player](../../process/agent-loop.md#without-a-window).

On Linux the overlay is only in a game that Steam itself started. Another one, such
as from `cargo run`, connects to Steam and has everything but the overlay.

With the feature on, the player needs `steam_api64.dll` to start, and the
editor needs it to load the project assembly of a game that uses Steam or
the network. `cargo run` and `calyx_ctl launch` add its folder to the
library search path. [Packaging](#making-a-package) puts it
beside the executable.

## Package folder

A folder with a `calyx-package.toml` beside the player's executable is a
packaged game:

| Path | Holds |
| --- | --- |
| `<game>.exe` | the project's player binary |
| `steam_api64.dll` | Steam's library, only for a game with [Steam support](#steam) |
| `calyx-package.toml` | the package manifest |
| `project.toml` | the project file |
| `assets.cxassets` | the assets of the project and those of the engine it uses, in one [`.cxassets` file](../assets/asset-files.md#cxassets-files) |
| `icon.<extension>` | the window icon, only when it is not among the project's textures |
| `logs/` | the player's logs, created when it starts |

The player then reads everything from that folder and ignores the project
directory its binary passes and the checkout it was built from. The working
directory does not matter.

Two environment variables make a package of either kind read a folder in place
of a part of its `.cxassets` file, to try a change without packaging again:

- `CALYX_ASSETS=<folder>` replaces the project's assets. Name the project's
  `assets` folder or a copy of it.
- `CALYX_ENGINE_ASSETS=<folder>` replaces the engine's. Name the `assets`
  folder of calyx-rust.

Each works without the other. As in the editor, changes in the folder reload
while the game runs, and an asset without a `.meta` gets one. A folder that does
not exist stops the player with an error. A player outside a package ignores
`CALYX_ASSETS`.

A `.cxassets` file that is missing, damaged or in another format stops the
player before its window opens, with an error that names the file.

The manifest has one setting, `build`. Both kinds hold the same optimized
executable:

| `build` | Console | Default log level | [Profiler view](#profiler-view) | Remote control |
| --- | --- | --- | --- | --- |
| `"release"` | none | `info` | none | ignores `CALYX_REMOTE_PORT` and logs a warning, and stops with an error when `CALYX_HEADLESS` is set |
| `"debug"` | its own | `debug` | F3 | with `CALYX_REMOTE_PORT` set |

A packaged player writes its discovery file in the package folder, so
`calyx_ctl --player --project <folder>` finds it.

For more detail from either kind, name the targets:
`CALYX_LOG=calyx_scene=trace,calyx_render=trace,my_game=trace`. A manifest that cannot be read
stops the player, and the log says why.

One executable serves both kinds because the player binary uses the
`windows` subsystem, for which Windows opens no console, and the player opens
one itself. Outside a package it uses the terminal it was started from, so
`cargo run` prints the log as usual, and opens its own console when there is
no terminal. Without the attribute the binary gets a console in a release
package too. A shell does not wait for a `windows` executable started
directly, only for `cargo run`.

## Making a package

The Package page of the editor's [settings](#the-settings-dialog) packages the
project for Windows x64, on Windows or [on Linux](#packaging-on-linux).
Ctrl+Shift+B opens it.

`calyx_ctl package` has a running editor do the same. `--build debug` makes a
debug package and `--out` names the folder, which is `dist/<game>-release` or
`-debug` in the project by default. The command waits for the build and prints
the folder, or the error. The editor makes one package at a time, so the
command is refused during another one.

`package_project` in `crates/calyx_editor/src/packager.rs` does the work. It
blocks for minutes, so callers run it on the background executor. It reads
the project's files from disk, so unsaved edits are not in the package.

What goes in:

- The assets of the project and those of the engine that the game
  [uses](#unused-assets) go into `assets.cxassets`, with the other files they
  use. [`.cxassets` files](../assets/asset-files.md#cxassets-files)
  says which files those are. Nothing else in the project is packed: a Rust
  source or a `.pdn` among the assets stays out.
- The meshes of static navigation surfaces are generated and packed with their
  scenes. A surface that fails to generate
  [stops the packaging](../engine/navigation.md#baked-meshes).
- Every model is imported for this. As in the editor, that writes `.meta` files
  in the project's and the engine's folders: an asset without one gets one, and
  a model whose sub-assets are out of date in its `.meta` gets it rewritten.
- The startup scene must be a scene in the project's assets. A project without
  one, or with one elsewhere, is refused.
- A window icon that is not a texture in the project's assets is copied to the
  package's root as `icon.<extension>`, and the packaged `project.toml` names
  the copy. An icon that does not exist, or that is not a readable image, is
  refused before the build.
- `steam_api64.dll` is copied when the player binary links it, which the
  `steam` feature decides and the app ID does not. It comes from the build
  output of `steamworks-sys`, so its version matches the bindings.

What it does to the output folder:

- It replaces a missing or empty folder, or a package. Any other folder is
  refused, as is one inside the project's assets.
- It assembles the package in a folder beside the output and renames it into
  place when it is complete, so an error leaves the previous package as it
  was. Replacing a package removes everything in it, its `logs/` included.
- Windows cannot rename the folder of a running game, so close the game
  before packaging over it.

### The settings dialog

Code: `crates/calyx_editor/src/window/settings.rs` and `packaging.rs`.

- It opens from the top bar, with Ctrl+Comma or from the command search. The
  pages are Project, Window, Package and Editor.
- It edits a copy of the project. Save writes it to `project.toml` and keeps
  the settings that the dialog does not show. Cancel and Escape change nothing.
- The Package page also has the output folder, Release or Debug, and "Create
  zip". The target platform is always Windows. The output folder is the default
  one until the user names another, relative to the project or absolute.
- "Save and package" is disabled while no startup scene is set and while another
  package is being made, by `calyx_ctl` included. The dialog says which.
- It saves the settings to `project.toml`, then the open scene or prefab as the
  Save command does. A scene with no file asks for one, and cancelling that
  cancels the package. During play this saves the scene being edited, not the
  playing copy. With a prefab open, unsaved edits of the scene behind it are
  not saved.
- When the package is done, the dialog lists the
  [assets it left out](#unused-assets).
- The editor stays usable during the build. Closing the dialog leaves the
  package going, and opening it again shows the progress or the result.
- "Create zip" writes `<package folder>.zip` beside the package, holding the
  folder itself without the `logs/` at its top. The zip replaces a previous
  one only when it is complete. When it fails, the package is still there.
- The output folder and build kind saved last are remembered per
  project path in `options.json` in the editor's per-user folder, not in the
  project. The editor writes the options that it changed itself within 30
  seconds and when it closes, so two open editors keep each other's.
- The Editor page turns vertical sync off for the editor's own window, from its
  next start. It is on by default. The choice is in `options.json` too, and the
  player does not read it: that has `CALYX_VSYNC`.

### The release build

The player binary is the only binary of the project's own package, taken from
`cargo metadata`. A project with none, or with several, is refused with what
to change.

The workspace links `std` as a DLL, which a player's PC does not have. The
packager's build (`packager/player_build.rs`) passes
`target.x86_64-pc-windows-msvc.rustflags` through `--config` with
`-Cprefer-dynamic=no` and `-Ctarget-feature=+crt-static`. Cargo joins those to
the flags in `.cargo/config.toml` and puts them last, so they win and the
project's other flags stay. A `RUSTFLAGS` variable would replace both lists,
so the packager removes it from cargo's environment.

The build uses `calyx-package/` in the project's target directory, so it
neither rebuilds nor waits for the editor's builds.

### Packaging on Linux

The package is the same one, for Windows. The build goes through
[`cargo-xwin`](https://github.com/rust-cross/cargo-xwin), which links with
Microsoft's C runtime and Windows SDK. It downloads them, about 1 GB, on its
first use, under Microsoft's license. It needs clang and lld, and:

```sh
cargo install cargo-xwin
rustup target add x86_64-pc-windows-msvc
```

`cargo-xwin` hands its flags to Cargo in an environment variable, which Cargo
puts between those of `.cargo/config.toml` and the packager's, so the packager's
still win. Its linker, `lld-link`, takes the place of the one named in
`.cargo/config.toml`.

### The executable's icon

The executable carries the project's window icon, or the Calyx icon when the
project sets none, at 16, 24, 32, 48, 64 and 256 px. An image that is not
square keeps its proportions, with transparent space around it. A project
needs no build script for this.

`packager/icon.rs` writes the icon as a Windows resource file (`.res`), and
the build passes it to the player binary's link through `cargo rustc`. Two
things follow:

- Cargo does not track the contents of a file named in a linker argument. The
  file's name is therefore a hash of its contents, so another icon changes the
  arguments. Cargo then relinks the player and rebuilds no dependency.
- A project whose own `build.rs` also embeds an icon fails to link, since both
  use the same resource number. The error says to remove that icon.

Only packages get the icon. A player built with `cargo build` shows the icon
on its window and has none on its executable.

## Adding a player to a project

A project adds a uniquely named Cargo binary and an `eframe` dependency for
the return type. It must be the only binary of the project's own package, or
packaging refuses the project. The binary holds only the `windows` subsystem
attribute and the call:

```rust
#![windows_subsystem = "windows"]

fn main() -> eframe::Result<()> {
    calyx_engine::runtime::run_player(env!("CARGO_MANIFEST_DIR"), project_crate::plugin_main)
}
```

`Project::generate` writes it for a new project, from
`crates/calyx_project/assets/game.template`.

Run the sandbox with `cargo run --release -p sandbox --bin game`, or the demo
collection with `cargo run --release -p demos --bin demos_game`. Measuring the
player is in [Agent Editor Loop](../../process/agent-loop.md#measuring-the-standalone-player).
