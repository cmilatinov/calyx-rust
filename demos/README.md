# Calyx Demos

A Calyx project of standalone demo scenes, each one showing off what the
engine renders. It sits next to `sandbox/`, the tank game, and leaves it
alone.

Open it in the editor with

```
calyx_ctl launch --release --project ./demos
```

or `cargo run -p calyx_editor --release -- ./demos`. Play starts the
project's startup scene, the first demo below. To switch demos, open another
scene from the content browser, or with `calyx_ctl scene load <path>`, and
press play.

Run the startup scene in its standalone player with

```
cargo run --release -p demos --bin demos_game
```

The launcher in `src/game.rs` calls the engine's shared
`calyx_engine::runtime::run_player` with this project's root and `plugin_main`.
New projects can use the same entry point with their own uniquely named Cargo
binary; see [standalone player](../docs/design/project/standalone-player.md).
The RPG Poly assets still need the one-time import below.

## Demos

| Demo | Scene | |
| --- | --- | --- |
| ![RPG Poly village](docs/rpg_poly.png) | [`assets/rpg_poly/rpg_poly.cxscene`](assets/rpg_poly/rpg_poly.cxscene) | **RPG Poly village.** The demo village of Unity's [RPG Poly Pack - Lite](https://assetstore.unity.com/packages/3d/environments/landscapes/rpg-poly-pack-lite-148410), object for object from the pack's own scene, with sun shadows, image-based ambient light, SSAO and a post-processing volume. In play the camera flies a loop above the village. **Needs the pack:** see below. |
| ![Heightmap terrain](docs/terrain.png) | [`assets/terrain/terrain_demo.cxscene`](assets/terrain/terrain_demo.cxscene) | **Heightmap terrain.** A 200 x 200 unit valley drawn by the engine's `ComponentTerrain` from a 512 x 512 16-bit heightmap, with a baked color map, sun shadows and fog. In play six rovers (`ComponentTerrainRover`, `src/terrain.rs`) drive circles over it, standing on the ground and leaning with it through `ComponentTerrain::sample_scene`. `tools/terrain_maps.py` regenerates both maps. |
| ![Navigation mesh](docs/navigation.png) | [`assets/navigation/navigation_demo.cxscene`](assets/navigation/navigation_demo.cxscene) | **Navigation mesh.** Ground with walls, crates and a ramp onto a platform, and a `ComponentNavMeshSurface` over it. Select the `Navigation Surface` object to see the mesh in the Scene view, and move a wall to see it change. In play, a `ComponentNavMeshAgent` walks to the `Target` object, and the Scene view shows its path and velocities. The yard behind has a dynamic surface. Move its `Gate` down to y = 1.25 during play before the agent there passes: the mesh changes and the agent takes the other opening. |
| ![Global illumination](docs/global_illumination.png) | [`assets/global_illumination/global_illumination_demo.cxscene`](assets/global_illumination/global_illumination_demo.cxscene) | **Global illumination.** A room lit only by a glowing panel and a spot light on its red wall. A `ComponentGlobalIlluminationVolume` adds the light that bounces off its fixed objects. Disable it on the `Global Illumination Volume` object to see the room without. In play a ball rolls through the light. |
| ![Inverse kinematics](docs/inverse_kinematics.png) | [`assets/inverse_kinematics/inverse_kinematics_demo.cxscene`](assets/inverse_kinematics/inverse_kinematics_demo.cxscene) | **Inverse kinematics.** In play a person walks around a course with a ramp, stairs and loose slabs. Foot IK keeps the feet on them, Look At IK turns the head to a firefly, and Limb IK holds the rail. `ComponentCourseWalker` (`src/inverse_kinematics.rs`) moves the person and the rail's grip. Turn on Gizmos and the Animation category in the Scene view to see the targets and foot contacts. Disable the IK components on `walker`, `head` and `hand_r` to see the clip alone. |

## Importing RPG Poly Pack - Lite

The pack's licence keeps its files out of this public repository, so the
RPG Poly village needs a one-time local import:

1. Download the free pack through the Unity editor's Package Manager
   (My Assets) after adding it to your Unity account from its store page.
2. Run from the repository root:

   ```
   cargo run --release -p calyx_unity_import
   ```

   It needs Blender, which converts the models, and builds the models,
   textures and materials into the gitignored `assets/rpg_poly/vendor/`.

Without it the scene opens with only its sky, and the editor log names the
missing assets. [`THIRD_PARTY_ASSETS.md`](THIRD_PARTY_ASSETS.md) has the
licence details and the full import options.

The flythrough uses the engine's `ComponentCameraPath`: the `Camera` follows the children of the `Camera Path` object. Components a demo needs that the engine does not ship go in `src/`.
