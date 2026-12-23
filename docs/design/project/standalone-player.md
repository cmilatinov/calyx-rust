# Standalone Player

A project runs outside the editor through
`calyx_engine::runtime::run_player(project_directory, plugin_main)`, which
owns the standalone window, GPU setup, frame loop, input, HUD and scene
rendering.

Code: `crates/calyx_engine/src/runtime/player.rs` and `console.rs` beside it;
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
  [package folder](#package-folder).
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
  written to the log as well as to stderr.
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

## Package folder

A folder with a `calyx-package.toml` beside the player's executable is a
packaged game:

| Path | Holds |
| --- | --- |
| `<game>.exe` | the project's player binary |
| `calyx-package.toml` | the package manifest |
| `project.toml`, `assets/` | the project file and the project's assets |
| `engine-assets/` | the `assets/` folder of calyx-rust |
| `logs/` | the player's logs, created when it starts |

The player then reads everything from that folder and ignores the project
directory its binary passes, the checkout it was built from and
`CALYX_ENGINE_ASSETS`. The working directory does not matter, and the player
sets no environment variable.

The manifest has one setting, `build`. Both kinds hold the same optimized
executable:

| `build` | Console | Default log level |
| --- | --- | --- |
| `"release"` | none | `info` |
| `"debug"` | its own | `debug` |

For more detail from either kind, name the targets:
`CALYX_LOG=calyx_engine=trace,my_game=trace`. A manifest that cannot be read
stops the player, and the log says why.

One executable serves both kinds because the player binary uses the
`windows` subsystem, for which Windows opens no console, and the player opens
one itself. Outside a package it uses the terminal it was started from, so
`cargo run` prints the log as usual, and opens its own console when there is
no terminal. Without the attribute the binary gets a console in a release
package too. A shell does not wait for a `windows` executable started
directly, only for `cargo run`.

## Adding a player to a project

A project adds a uniquely named Cargo binary and an `eframe` dependency for
the return type. The binary holds only the `windows` subsystem attribute and
the call:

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
