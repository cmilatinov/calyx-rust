# Calyx

<img src="resources/app_icon/calyx.png" alt="The Calyx icon" width="96" align="right">

Calyx is a 3D game engine and editor written in Rust. It draws with
[wgpu](https://wgpu.rs) and steps physics with [Rapier](https://rapier.rs).
A game is a Rust crate that the editor builds and loads as a dynamic library.
The same crate also builds the game's own player.

This repository holds the engine, the editor, a tank game called the sandbox
and a set of demo scenes.

| ![A village seen from above](demos/docs/rpg_poly.png) | ![A heightmap valley](demos/docs/terrain.png) |
| --- | --- |
| ![A room lit by bounced light](demos/docs/global_illumination.png) | ![A person walking over loose slabs](demos/docs/inverse_kinematics.png) |

These are four of the [demo scenes](demos/README.md).

## What it has

- **[Rendering](docs/design/rendering/gbuffer.md).** Deferred PBR lighting,
  [shadows](docs/design/rendering/shadows.md), bounced light from probes and
  [post-processing](docs/design/post-processing/architecture.md).
- **Outdoor scenes.** [Terrain](docs/design/rendering/terrain.md),
  [water](docs/design/rendering/water.md),
  [grass](docs/design/rendering/grass.md) and
  [particles](docs/design/rendering/particles.md) simulated on the GPU.
- **Gameplay.** [Physics](docs/design/engine/physics.md) that repeats exactly
  between runs, [navigation meshes](docs/design/engine/navigation.md),
  [audio](docs/design/engine/audio.md), animation with inverse kinematics and
  a [runtime UI](docs/design/hud-ui/architecture.md).
- **[Multiplayer](docs/design/net/networking.md).** Sessions through a host,
  over UDP or Steam.
- **Editor.** [Prefabs](docs/design/scene/prefab-links.md), reloading of game
  code, [model import](docs/design/assets/model-import.md) and
  [packaging](docs/design/project/standalone-player.md#making-a-package) into a
  folder that runs on another PC.
- **[Remote control](docs/process/agent-loop.md).** `calyx_ctl` drives the
  editor or a game from scripts, with or without a window.

## Getting started

You need [rustup](https://rustup.rs) and a GPU with a Vulkan driver. The first
`cargo` command installs the nightly compiler that `rust-toolchain.toml` names.

Run these from the repository root:

```sh
# Open the sandbox or the demos in the editor
cargo run --release -p calyx_editor -- ./sandbox
cargo run --release -p calyx_editor -- ./demos

# Play the sandbox without the editor
cargo run --release -p sandbox --bin game
```

The demos start with the RPG Poly village, which needs a
[one-time import](demos/README.md#rpg-poly-village). The other demos work
without it.

## Repository

| Folder | Contents |
| --- | --- |
| `crates/` | The engine, the editor and the tools |
| `assets/` | The engine's own shaders and assets |
| `sandbox/` | The tank game |
| `demos/` | The demo scenes |
| `docs/` | Design and process documents |

In a game project, `assets/` holds what the game loads. `asset_sources/` holds
the descriptions and scripts that generated some of those assets.

## Working on Calyx

- [Architecture overview](docs/architecture/overview.md) describes every crate
  and module.
- [AGENTS.md](AGENTS.md) lists all the documents by subject.
- [Roadmap](https://github.com/users/cmilatinov/projects/1) has the planned and
  current work.

Test one crate with `cargo test -p <crate>`. Pull requests run the formatter,
Clippy and all tests.
