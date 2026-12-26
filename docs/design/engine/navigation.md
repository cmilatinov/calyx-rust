# Navigation

A navigation surface generates a mesh of the ground an agent can walk on from
the colliders in a box. Agents walk across it, and game code finds paths on it.

Code: `crates/calyx_navigation/` (generating a mesh and finding a path, without
scenes), `crates/calyx_scene/src/navigation/` (`surface.rs` for
`ComponentNavMeshSurface`, `build.rs` for the colliders that count,
`context.rs` for the meshes a scene holds, `baked.rs` for those of a packaged
game, `agent.rs` for
`ComponentNavMeshAgent`). The demo is
`demos/assets/navigation/navigation_demo.cxscene`. Its front yard has a static
surface. The one behind has a dynamic surface and a gate above an opening: lower
the gate to y = 1.25 during play, and the agent there takes the other opening.

## Surfaces

`ComponentNavMeshSurface` has a box, the collision groups that count, and the
size of the agent: radius, height, step height and steepest slope.

- One surface serves one agent size. For a small and a large character, add two
  surfaces.
- The box is in world units around the object's position. It does not turn or
  scale with the object.
- The mesh ends the agent's radius before walls, ledges and the sides of the box,
  so its points are where the agent's centre can stand.
- The grid that the mesh is generated on has three cells along the agent's
  radius, so a smaller radius takes longer. The sandbox arena takes about 40 ms
  for a radius of 1.0 and 230 ms for 0.4 in a release build. A box that needs
  too many cells gets no mesh, and the log names the surface.

## What counts

A collider counts when all of this holds:

- it is enabled, and so is its rigid body if it has one;
- it is on a fixed body or on none, so a rolling crate does not change the mesh;
- it belongs to one of the surface's `groups`. The filter mask of the collider
  does not matter;
- its bounds reach into the box.

A primitive has the size its collider component gives it. A mesh collider also
takes the object's scale. Primitives and convex hulls are solid. A triangle mesh
is a surface: only triangles that face up can be walked on, and ground inside a
closed one counts as ground. `ComponentTerrain` has no collider and does not
count.

## When the mesh is generated

- `Scene::start` generates the meshes before any start hook runs. They hold the
  colliders the scene was saved with, and none that a hook spawns.
- `Scene::prepare` does it for a surface that was added since, such as one in a
  prefab spawned during play. That mesh holds the colliders of that moment.
- The mesh of a static surface does not change afterwards. A `dynamic` one
  follows its colliders.
- In edit mode the Scene view shows the mesh of the selected surface.
  `Scene::preview_nav_mesh` generates it on another thread, again after each
  change to the surface or its colliders. A headless editor waits for it, so a
  screenshot always has it. The preview is not saved.

## Baked meshes

[Packaging](../project/standalone-player.md#making-a-package) generates the mesh of
every static surface in every packed scene and stores it in the
[`.cxassets` file](../assets/asset-files.md#cxassets-files). The packaged game loads
it with the scene and does not generate it. Nobody starts a bake by hand, and
packaging writes no mesh into the project.

- The mesh is the one that `Scene::start` generates from the saved scene, so a
  game acts the same in the editor and in a package.
- A surface that fails to generate stops the packaging, with an error that names
  the scene and the surface. A mesh without ground gives a warning in the log.
- Dynamic surfaces are not baked. Neither are surfaces in prefabs, because their
  mesh depends on where they are spawned. The game generates those, and its log
  says so for each static one.
- The log of a packaged game has `Using the baked navigation mesh of` for each
  surface that has one.
- `CALYX_ASSETS` replaces the project's part of the package with a folder. That
  folder has no baked meshes, so the game generates them.

## Dynamic surfaces

Turn on `dynamic` where the level changes during play: a wall is destroyed, a door
closes, or code spawns colliders. A static surface never sees colliders that
code spawns, not even in a start hook.

- On each frame the engine compares the colliders that count with those of the
  last build. Game code reports nothing. Adding, removing, moving, reshaping,
  enabling or disabling one, or changing the surface, generates the whole mesh
  again. A moving dynamic or kinematic body does not, and neither does a move of
  less than 1 cm since the last build: rounding makes fixed bodies creep.
- A build runs on another thread. Until it is done, `Scene::nav_mesh` returns
  the old mesh and agents walk on it. Then they plan again.
- The first change builds at once. After that a surface starts at most one build
  per 0.25 s of game time, and the last one holds the colliders as they came to
  rest. While a door slides, agents may use a mesh that is up to that old.
- With `Resources::waits_for_background_work` the frame waits for the build, so
  every run gives the same result. The headless editor, the headless player and
  `HeadlessSceneRunner` set it.
- The comparison takes about 0.1 ms per frame for the 203 colliders of the
  sandbox arena in a release build. A scene without a dynamic surface skips it.

## Finding a path

`Scene::nav_mesh(object)` returns the mesh of the surface on `object`, and
`NavMesh::find_path(start, target)` a `Path` with its corner points.

- Both ends move to the nearest point of the mesh first.
- `is_partial` says that the path ends short of the target, at the reachable
  point nearest to it. A target further above the ground than a step counts as
  not reached, so give the ground below a floating object.
- The path is straight between its points when seen from above. On uneven ground
  the ground is above or below that line.
- The same mesh and points give the same path on every run.

## Agents

`ComponentNavMeshAgent` walks its object to `target`, an object to follow, or to
a destination from code. `set_destination` clears the target, and `stop` clears
both.

- The object's position is where the agent stands on the ground, and it faces
  along +Z. Put a model whose centre is its origin on a child object.
- The target is put on the ground below it first, so it can be a character's
  centre or a floating object.
- `state()` is `NoDestination`, `Moving`, `Arrived` or `Partial`. `Partial` means
  the target cannot be reached: the agent goes to the nearest reachable point
  and stays there. Without a mesh it stays where it is and warns once.
- An agent beside the mesh goes to the nearest point of the mesh first.
- It keeps to its path exactly. `acceleration` limits how fast it speeds up and
  slows down for the end. At a corner it keeps the part of its speed that points
  the new way. `turn_speed` only turns the object: a slow turn does not slow it
  down.
- `speed` is measured from above, so an agent covers more ground per second on a
  ramp.
- Its height comes from one ray down per step, which sees only the colliders
  that count for the surface. Where the ray meets none, it takes the mesh's.
- It plans again when the target moves, when the surface has a new mesh, and
  when something else moves the object. Following a moving object costs one path
  search per frame.
- It writes the transform in its update hook and does not use physics. A rigid
  body on it should be kinematic. A collider on it without a body counts as an
  obstacle in the mesh.
- With `move_object` off it leaves the object alone. Move the object by
  `desired_velocity()`, which is along the ground, speeds up and slows down as
  the settings say, and is zero at the end.
- Agents do not avoid each other.

The Scene view draws each agent's target in yellow, its remaining path in green,
its desired velocity in blue and its actual velocity in orange. An arrow is as
long as the way covered in a second. The target button in the Scene toolbar hides
them all.
