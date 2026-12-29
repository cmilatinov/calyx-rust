# Animation

An animation graph is a state machine: each state plays a clip or a blend tree,
and transitions lead from state to state. `ComponentAnimator` runs one for the
skinned meshes under its object.

Code: `crates/calyx_scene/src/component/animator.rs`, with the state machine in
`animator/player.rs` and the assets in `assets/animation.rs` and
`assets/animation_graph.rs`.

## Transitions

- The target state is entered, and plays from the transition's `offset`, as soon
  as the transition begins. For `duration` seconds the pose goes over into it.
- The pose goes over by inertialization: at the start, the player takes how far
  each bone is from where the new state has it, and how fast it moves against
  that. Both die away over the new state's motion. Only the new state is played,
  and neither the pose nor its speed jumps.
- So a transition can start in the middle of another. By themselves transitions
  wait until the one before is over. An exit time that passes meanwhile counts.
- `cross_fade` goes to any state by name at any time, without a transition in
  the graph. It is for what game code decides, such as which attack comes next.
- A duration of 0 jumps.
- `ComponentNetworkAnimator` sends parameters only. Other peers do not see a
  `cross_fade`.

## Clips

A clip plays in a loop unless `looped` is off. Then it holds its last frame, and
the state stays past its exit time. Use it for whatever ends, such as an attack.

## Without a scene

`AnimationPlayer` is the state machine alone. It takes its clips from
`Registries` or from a map that the game made, and gives the transform of each
bone by name:

```rust
player.step(&graph, &clips);
let bone = player.bone_transform(&graph, &clips, &mut skeleton, "Hips", &bind_pose);
player.advance(seconds);
```

`SkeletonMotion` remembers how the bones moved, so that a transition can go on
from there. Keep one for each skeleton, and read all its bones each frame, also
the bones that you do not draw.

## Inverse kinematics

Clips are recorded on flat ground and know no targets. The functions in
`crates/calyx_core/src/math/ik.rs` correct a pose. They take joints as points in
one space of your choice, and use no scene, skeleton or physics.

- **`Limb::solve`** bends two bones, equal or not, until their end is on a target.
  The middle joint goes to the side that `bend` points to. Toward a target too far
  or too near, the limb is stretched or folded.
- **`Limb::turns`** gives the turns that take the two bones from one pose to
  another. Put each in front of its bone's rotation.
- **`turn_toward`** turns one direction to another, up to a limit.
- **`FootPlacement`** keeps one foot on uneven ground. Each frame it takes the foot
  as it would be on flat ground (`FootStep`) and a function that finds the
  surface at a point (`Ground`). While `down` is set, the foot stays where it
  came down. It lets go when `down` ends or the leg cannot reach, and then waits
  for the next step. `up` need not be the sky: for a run on a wall it points
  away from the wall.
- **`drop_to_reach`** says how far the hips have to go down so that a leg reaches
  a foot.

```rust
use calyx_engine::math::ik::Limb;

let arm = Limb { root: shoulder, middle: elbow, end: wrist };
let bent = Limb::solve(&arm.root, arm.lengths(), &handle, &Vec3::new(0.0, -1.0, 0.0));
let [upper, lower] = arm.turns(&bent);
upper_arm_rotation = upper * upper_arm_rotation;
forearm_rotation = lower * forearm_rotation;
```
