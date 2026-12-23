# Standalone Player

A project runs outside the editor through
`calyx_engine::runtime::run_player(project_directory, plugin_main)`, which
owns the standalone window, GPU setup, frame loop, input, HUD and scene
rendering.

Code: `crates/calyx_engine/src/runtime/player.rs`; the project file is read
through `calyx_project::Project`.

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
  [Engine assets](project-assembly.md#engine-assets). A player copied to a
  machine without the calyx-rust checkout it was built from needs
  `CALYX_ENGINE_ASSETS`, or `assets/` from that checkout in its working
  directory.
- It clears the game view to the main camera's `clear_color` each frame, as
  the editor's Game panel does, so a scene without a sky light shows that
  color. Both get it from `ComponentCamera::camera`, whose render `Camera`
  carries it.
- Player logs use `calyx_player_*.log` in the working directory's `logs/`
  folder.
- Game code reaches the player through `runtime::HostCommand`; the player
  closes its window on `Quit`.

## Title and executable name

Edit > Project Settings in the editor sets both, with the icon, window size
and startup scene.

- `title` under `[runtime.window]` is the window's title. Unset, it is the
  project's `name`.
- `executable_name` at the top level never holds an extension. Unset, it is
  the title in Pascal case without the characters Windows forbids: "My Game"
  gives `MyGame`. Nothing builds an executable with this name yet.

## Adding a player to a project

A project adds a uniquely named Cargo binary and an `eframe` dependency for
the return type. Its entry point calls
`run_player(env!("CARGO_MANIFEST_DIR"), project_crate::plugin_main)` and
returns `eframe::Result<()>`; see `sandbox/src/game.rs` and
`demos/src/game.rs`.

Run the sandbox with `cargo run --release -p sandbox --bin game`, or the demo
collection with `cargo run --release -p demos --bin demos_game`. Measuring the
player is in [Agent Editor Loop](../../process/agent-loop.md#measuring-the-standalone-player).
