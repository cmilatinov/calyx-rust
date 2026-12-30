# Calyx demos

A Calyx project with five scenes. Each shows a part of the engine.

| Demo | Scene in `assets/` | Shows |
| --- | --- | --- |
| [RPG Poly village](#rpg-poly-village) | `rpg_poly/rpg_poly.cxscene` | A large scene with shadows, SSAO and post-processing. Needs an import. |
| [Heightmap terrain](#heightmap-terrain) | `terrain/terrain_demo.cxscene` | Terrain and objects that drive over it |
| [Navigation mesh](#navigation-mesh) | `navigation/navigation_demo.cxscene` | Agents that find their way |
| [Global illumination](#global-illumination) | `global_illumination/global_illumination_demo.cxscene` | Bounced light |
| [Inverse kinematics](#inverse-kinematics) | `inverse_kinematics/inverse_kinematics_demo.cxscene` | Feet, hands and a head that follow the world |

## Running

Open the project in the editor, from the repository root:

```sh
cargo run --release -p calyx_editor -- ./demos
```

Open a scene from the content browser and press play. The project starts with
the RPG Poly village. To run that scene without the editor:

```sh
cargo run --release -p demos --bin demos_game
```

## RPG Poly village

![RPG Poly village](docs/rpg_poly.png)

The demo village of Unity's
[RPG Poly Pack - Lite](https://assetstore.unity.com/packages/3d/environments/landscapes/rpg-poly-pack-lite-148410),
rebuilt object for object from the pack's own scene. It has sun shadows,
image-based ambient light, SSAO and a post-processing volume. In play, the
camera flies a loop above the village with `ComponentCameraPath`.

The pack's licence keeps its files out of this public repository, so import
them once:

1. Add the free pack to your Unity account from its store page, then download
   it in the Unity editor's Package Manager, under My Assets.
2. Install Blender, which converts the models.
3. Run `cargo run --release -p calyx_unity_import` from the repository root. It
   writes to `assets/rpg_poly/vendor/`, which git ignores.

Without the import, the scene shows only its sky and the editor's log names the
missing assets. [Third-party assets](THIRD_PARTY_ASSETS.md) has the licence
details and the import options.

## Heightmap terrain

![Heightmap terrain](docs/terrain.png)

A valley of 200 x 200 units, drawn by `ComponentTerrain` from a 512 x 512
16-bit heightmap with a baked color map. In play, six rovers drive in circles
and lean with the ground. Their code is in `src/terrain.rs`.
`tools/terrain_maps.py` makes both maps.

## Navigation mesh

![Navigation mesh](docs/navigation.png)

Ground with walls, crates and a ramp onto a platform. Select
`Navigation Surface` to see the mesh in the Scene view, and move a wall to see
the mesh change.

In play, an agent walks to the `Target` object, and the Scene view shows its
path. The yard behind has a dynamic surface. Move its `Gate` down to y = 1.25
before the agent there passes, and the agent takes the other opening.

## Global illumination

![Global illumination](docs/global_illumination.png)

A room lit only by a glowing panel and a spot light on its red wall. A
`ComponentGlobalIlluminationVolume` adds the light that bounces off its fixed
objects. Disable it on the `Global Illumination Volume` object to see the room
without. In play, a ball rolls through the light.

## Inverse kinematics

![Inverse kinematics](docs/inverse_kinematics.png)

In play, a person walks a course with a ramp, stairs and loose slabs. Foot IK
keeps the feet on them, Look At IK turns the head to a firefly, and Limb IK
holds the rail. `src/inverse_kinematics.rs` moves the person and the rail's
grip.

Turn on Gizmos and the Animation category in the Scene view to see the targets
and foot contacts. Disable the IK components on `walker`, `head` and `hand_r`
to see the clip alone.

## Files

- `src/` has the components that a demo needs and the engine does not ship.
- `asset_sources/` has the description that `calyx_gen` made the walker from.
