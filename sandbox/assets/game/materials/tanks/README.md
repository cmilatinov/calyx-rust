# Tank materials

These materials apply the [tank visual direction](../../../../../docs/design/art/tank-game-direction.md)
to the existing `Tank_002` meshes. Each map has four body colours and two
neutral materials. They are ordinary material assets, so two tank instances
can use different colours without changing a shared material at runtime.

Assign one `player_1` through `player_4` material to **Body**, **Turret Pivot**
and **Turret Head**. Assign `tracks_and_gun` to **Tracks Left**, **Tracks
Right** and **Gun**, and `wheels` to **Wheels Left** and **Wheels Right**.
Use all six roles from the same map folder. The prefabs and the knockout map use
Sunny Battlefield: player 1 blue, and the other side in player 2 coral red.
The Sunbaked folder provides the same roles for a sandy map.

The solid colours are linear RGB, decoded from the guide's sRGB palette.
Every material uses metalness 0, ambient occlusion 1 and outline style 2,
the tanks' own outline layer;
body roughness is 0.9 and neutral roughness is 0.95. The scene's Outline
component defines styles 1 to 3 in the same ink. Changing these references does not change the
model, its transforms, colliders, turret pivot, muzzle or crosshair.
