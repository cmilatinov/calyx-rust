# Physics

Rapier3D runs each scene's physics at a fixed timestep, with velocities and
impulses a game sets on rigid bodies, collision groups on colliders and
queries, and the frame's collision and contact-force events kept on the
scene's physics context.

Code: `crates/calyx_engine/src/physics/` (`context.rs` for `PhysicsContext`,
`events.rs`, `config.rs`, `debug.rs`),
`crates/calyx_engine/src/component/collider.rs`,
`crates/calyx_engine/src/component/rigid_body.rs`.

## Stepping

- `PhysicsContext` steps at a fixed 1/60 s timestep, accumulating the frame's
  scaled delta time. It holds rigid bodies, colliders and the query pipeline.
- `PhysicsConfiguration` (a resource) carries gravity.
- Rapier's physics hooks are not used (`&()`).
- Events: `PhysicsContext::events` (`CollisionEvents`) holds the collision
  (started and stopped, with a sensor flag) and contact-force events of the
  last step, resolved to game objects, and is cleared at the start of the next
  physics update.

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

## Collision groups

- Each `ComponentCollider` carries `CollisionGroups`: 32-bit `memberships` and
  `filter` masks, Rapier's `InteractionGroups`.
- The default, every group in both, interacts with everything and is left out
  when a collider is saved, so scenes saved before groups existed load and
  save unchanged.
- The queries (`cast_ray`, `cast_shape`, `intersect_shape`) see only the
  colliders a `QueryFilter`'s groups interact with, such as
  `CollisionGroups::query_filter`'s.

The sandbox's groups are in
[Sandbox Gameplay](../sandbox/gameplay.md#collision-groups).
