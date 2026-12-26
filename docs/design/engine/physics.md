# Physics

Rapier3D runs each scene's physics at a fixed timestep, repeating exactly from
run to run, with velocities and impulses a game sets on rigid bodies,
collision groups on colliders and queries, and the frame's collision and
contact-force events kept on the scene's physics context.

Code: `crates/calyx_scene/src/physics/` (`context.rs` for `PhysicsContext`,
`query.rs` for `PhysicsQuery` and the hits,
`mesh_shapes.rs`, `events.rs`, `config.rs`, `debug.rs`),
`crates/calyx_scene/src/component/collider.rs`,
`crates/calyx_scene/src/component/rigid_body.rs`.

## Stepping

- `PhysicsContext` steps at a fixed 1/60 s timestep, accumulating the frame's
  scaled delta time. It holds rigid bodies, colliders and the query pipeline.
- `PhysicsConfiguration` (a resource) carries gravity.
- After the steps, `PhysicsContext::update` writes the pose of each body that they
  moved to its object. It leaves a body that did not move alone, so that body
  keeps its exact transform: writing rounds it, and the next `Scene::prepare` reads
  it back. Avoid a body below another one's object. When the upper body moves,
  the lower one stays in place or is carried along, depending on which of them
  the scene stores first.
- Rapier's physics hooks are not used (`&()`).
- Events: `PhysicsContext::events` (`CollisionEvents`) holds the collision
  (started and stopped, with a sensor flag) and contact-force events of the
  last step, resolved to game objects, and is cleared at the start of the next
  physics update.

## Determinism

The same scene, stepped with the same inputs in the same order, reaches
bit-identical body poses on every run of one build on one machine. A seeded
throw, a replay or a test that compares two runs can rely on it.

- The workspace `rapier3d` dependency enables `enhanced-determinism`. Without
  it, parry's `HashMap` is hashbrown's with a randomly seeded hasher, so the
  broad phase reports new contact pairs in a different order in each physics
  world and results diverge from the first contact. With it those maps keep
  insertion order (`indexmap` with a fixed `FxHasher32`), and rapier drains
  its wake-up sets in order.
- The feature also routes simba's float functions through `libm` and leaves
  the CPU's flush-denormals-to-zero flags alone during a step; both can be
  slower than the defaults. It cannot be combined with rapier's
  `simd-stable`, `simd-nightly` or `parallel` features, which the engine does
  not enable.
- A project needs no `rapier3d` dependency of its own for this or for queries: the feature
  comes with `calyx_engine`.
- The scene calls Rapier in the same order on every run: bodies, colliders and
  velocity changes are kept in insertion order, objects are deleted in the
  order they were queued, and component hooks run in the order of their
  types' UUIDs.
- Not covered: different builds, compilers, targets or machines, and a scene
  whose game code calls the physics in a different order (a `HashMap`
  iterated in game code, say).
- `the_same_throw_steps_to_the_same_poses_in_two_fresh_scenes` in
  `physics/tests.rs` throws eight colliding cubes for 20 seeds, twice each,
  and compares every pose after every step.

## Velocity and impulses

A game sets a body's motion through `ComponentRigidBody`'s associated
functions, which take the scene and the game object, as a hook has them in
`ctx.scene` and `ctx.game_object`:

```rust
ComponentRigidBody::set_linear_velocity(ctx.scene, die, vec3(4.0, 0.0, -2.0));
ComponentRigidBody::set_angular_velocity(ctx.scene, die, vec3(0.0, 12.0, 3.0));
ComponentRigidBody::apply_impulse(ctx.scene, die, vec3(0.0, 1.5, 0.0));
ComponentRigidBody::apply_torque_impulse(ctx.scene, die, vec3(0.2, 0.0, 0.0));
let speed = ComponentRigidBody::linear_velocity(ctx.scene, die);
```

- Velocities are in world units and radians per second, in world axes. An
  impulse changes the linear velocity by the impulse over the body's mass, a
  torque impulse the angular velocity by the body's inverse world inertia.
- Each change is queued on `PhysicsContext` and reaches Rapier just before
  the next fixed step, in call order, and wakes the body. An update that runs
  no step keeps the queue.
- A body created this frame has no Rapier body until the next
  `Scene::prepare`; its changes wait for it, so they still reach its first
  step. Its mass, from its colliders and `mass`, is brought up to date before
  an impulse applies.
- `linear_velocity` and `angular_velocity` read the Rapier body, as of the
  last step, and are `None` while it has none.
- A setter returns `false`, and queues nothing, on an object without a rigid
  body. Removing the component drops its queue. Rapier changes only dynamic
  bodies, and the velocity of a kinematic velocity-based one.

## Colliders and their body

`Scene::prepare` attaches each collider to the body on its own object, or else
on the nearest ancestor that has one. It checks this every frame, so a collider
follows its object when that gains a body or moves under another one. The body it
leaves wakes up.

## Mesh colliders

`ColliderShape::ConvexHull` and `ColliderShape::TriangleMesh` take their
geometry from a mesh asset. Use a primitive where one fits: it costs less and
works on every body.

- A mesh shape takes its object's world scale. A primitive ignores scale and
  is sized by its own fields.
- A triangle mesh works only on static and kinematic bodies, or on no body.
  On a dynamic body physics leaves the collider out and logs one warning,
  until the body or the shape changes. A convex hull works on every body.
- An unset mesh, one that does not load, and one that makes no such shape (no
  triangles, or points in a line) leave the collider out too.
- `MeshShapes` keeps the built shapes by mesh, kind and scale, so colliders
  of one mesh at one scale share a shape. Each `Scene::prepare` compares every
  mesh collider's shape with the one it should hold, so a new scale or a
  reloaded mesh reaches Rapier without a component write.
- `cast_shape` and `intersect_shape` cast primitives only. A mesh shape
  passed to them hits nothing.
- A skinned mesh collides in its bind pose.

## Queries

- `PhysicsContext::cast_ray`, `cast_shape` and `intersect_shape` ask the scene
  as of the last `Scene::prepare`.
- Each takes a `PhysicsQuery`, which narrows the colliders it sees by
  collision groups, by one excluded game object and by a function of the
  game object. Set none and the query sees every enabled collider.
- `exclude` leaves out the collider on that object only, not those on its
  children.
- Without groups a query also sees a collider that interacts with nothing.
  `CollisionGroups::ALL` as the query's groups would skip it.
- The hits name the game object holding the collider: `PhysicsRayHit` with
  the distance, point and normal, `PhysicsShapeCastHit` with the time of
  impact and normal. Rapier's filters and collider handles stay inside the
  engine, and so does its body type: `ComponentRigidBody` holds the engine's
  `RigidBodyType`.
- `ColliderShape::contains_point` tests a point against one placed primitive
  without a physics world.

## Collision groups

- Each `ComponentCollider` carries `CollisionGroups`: 32-bit `memberships` and
  `filter` masks, Rapier's `InteractionGroups`.
- The default, every group in both, interacts with everything and is left out
  when a collider is saved, so scenes saved before groups existed load and
  save unchanged.
- A query with groups sees only the colliders they interact with. See
  [Queries](#queries).

The sandbox's groups are in
[Sandbox Gameplay](../sandbox/gameplay.md#collision-groups).
