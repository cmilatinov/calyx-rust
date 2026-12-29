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
