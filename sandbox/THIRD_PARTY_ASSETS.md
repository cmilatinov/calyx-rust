# Third-Party Sandbox Assets

Every third-party asset committed to the sandbox is listed here with its
source, author, licence and URL. Only assets licensed CC0 or CC-BY are
committed; CC-BY assets carry their credit here. Unity Asset Store packs and
anything under another licence stay out of git.

Sourced models go through `calyx_model_gen` as `import` models
(`asset_sources/models/*.toml`): each parameter file carries its source's
credit, and the generator refuses a licence other than CC0 or CC-BY and a
source this file does not credit.

## tank-game Tank_002 mesh

- Source repository: https://github.com/cmilatinov/tank-game
- Source file: `Assets/Plugins/Tank_Controller/Art/Objects/Tank/Tank_002.fbx`
- Files:
  - `assets/game/meshes/*.obj` (all but `arena_cube.obj`)
  - `assets/game/materials/tank_*.cxmat`
- Notes: exported from the source FBX, which is a test fixture (`crates/calyx_scene/tests/fixtures/models/fbx/`), into OBJ parts for the Calyx mesh loader; the source repository does not include an explicit license file.
- License: not recorded. This entry predates the CC0 / CC-BY rule above; its licence still needs confirming.

## Industrial Sunset (Pure Sky) HDRI

- Source: Poly Haven, https://polyhaven.com/a/industrial_sunset_puresky
- Files:
  - `assets/game/skyboxes/industrial_sunset_puresky_4k.exr`
- License and credit: CC0 1.0 (https://creativecommons.org/publicdomain/zero/1.0/). Original by Sergej Majboroda, sky edits by Jarod Guest.

## USC cannon, rifle and light tank recordings

- Source: USC Cinema / Sunset Editorial Collection (no recordist named), on the
  Internet Archive:
  - "Cannon shot" and "Cocking a rifle; indoors", https://archive.org/details/SSE_Library_GUNS
  - "G15-21 Light Tank", https://archive.org/details/GOLD_TAPE_15_Tanks_Bulldozers
- Files:
  - `assets/game/sounds/cannon_fire.wav`, from the cannon shot
  - `assets/game/sounds/reload.wav`, from the rifle
  - `assets/game/sounds/engine_idle.wav` and `engine_moving.wav`, from the light tank
- License and credit: CC0 1.0 (https://creativecommons.org/publicdomain/zero/1.0/).
- Notes: cut, filtered and mixed with sounds of our own. Every other file in
  `assets/game/sounds/` is synthesized and has no third-party source.
