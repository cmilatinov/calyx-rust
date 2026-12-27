# Tank materials

These materials apply the [tank visual direction](../../../../../docs/design/art/tank-game-direction.md)
to the `Tank_002` meshes: four body colours and two neutral materials. They are ordinary material assets, so two tank instances
can use different colours without changing a shared material at runtime.

Assign one `player_1` through `player_4` material to **Body**, **Turret Pivot**
and **Turret Head**. Assign `tracks_and_gun` to **Tracks Left**, **Tracks
Right** and **Gun**, and `wheels` to **Wheels Left** and **Wheels Right**.
The knockout map has player 1 blue on one side and player 2 coral red on the
other. Players 3 and 4 are for matches with more tanks.

The solid colours are linear RGB, decoded from the guide's sRGB palette.
Every material uses metalness 0, ambient occlusion 1 and outline style 2,
the tanks' own outline layer;
body roughness is 0.9 and neutral roughness is 0.95. The scene's Outline
component defines styles 1 to 3 in the same ink. Changing these references does not change the
model, its transforms, colliders, turret pivot, muzzle or crosshair.
