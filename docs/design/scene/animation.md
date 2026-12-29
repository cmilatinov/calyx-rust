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

Clips are recorded on flat ground and know no targets. Three components
(`crates/calyx_scene/src/component/ik/`) correct the pose of an animator:

| Component | Sits on | Does |
| --- | --- | --- |
| Limb IK | the bone at the end of a limb, such as a hand | brings it to a target object by bending two bones. It can also take the target's rotation, and bend the elbow toward an object |
| Look At IK | the bone that looks, such as a head | turns it to a target object, up to a largest angle and speed. Bones above it can turn along |
| Foot IK | the object with the Animator | puts any number of feet on the colliders below them, keeps each in place while it stands, and lowers the hips when a leg is too short |

- **When.** The animator applies them after it has posed the bones and before it
  skins the meshes, feet first, then heads, then limbs. Update hooks run in the
  order of their type ids, so a hook of their own could come before the pose.
- **Play only.** The pose in the editor stays as animated, so a scene saves none of
  this. The animator has to play a graph.
- **Weight.** Each has a `weight` from 0 to 1 that code can change every frame. To
  bring a hand to something, raise it over a few tenths of a second.
- **Targets.** A target that another component moves in the same frame may be one
  frame old. One that a bone of the same skeleton carries is not: a limb comes after
  the one that carries its target, so a second hand can hold what the first one has.
  Heads come before hands, because they turn the spine that carries the arms. A head whose
  target hangs on a hand with a Limb IK therefore looks at where the clip puts that hand.
- **Twist bones.** Limb IK bends the two bones above it. If a twist bone sits between
  the forearm and the hand, set `lower` to the forearm. Foot IK has no such setting, so
  its feet have to be children of the shins, and those of the thighs.
- **Limits.** Limb IK has two, both off at 180 degrees. `max_bend` is how far the elbow
  or knee bends from straight: the hand stops short of a target that is too near, on the
  way to it. `max_turn` is how far the hand or foot turns from its rest pose, against the
  bone above it, to take the rotation of the target. For an arm that swings something,
  95 and 75 look right. Neither changes a pose that is only animated.
- **Rest pose.** The skeleton's rest pose says what is straight: the soles are flat in
  it, and a head looks along +Z of the animator's object. No bone names are used.
- **Ground.** Foot IK takes the animation for one on flat ground at the height of its
  object, so the game moves the object along the slope or the stairs. It looks for
  colliders up to `step_height` above and below, in the groups of `ground`. The
  colliders of the character itself never count, nor does ground steeper than 60
  degrees.
- **Edges.** `ball_distance` is how far the ball of the foot is ahead of the ankle. With
  one of them over an edge the foot stands on the higher side. A foot in the air rises
  before an edge on its way.
- **Standing.** A foot stands while its sole is animated lower than `lift_height` and
  hardly moves over the ground. When the game moves the object at another speed than
  that of the clip, the feet slide in the clip already, and may not be held.

The Animation category in the Scene view's toolbar shows the limbs, targets, view
directions and where the feet found ground. The scene
`demos/assets/inverse_kinematics/inverse_kinematics_demo.cxscene` has all three on
one person.

### Without a scene

The functions in `crates/calyx_core/src/math/ik.rs` do the same for a game that poses
its own skeleton. They take joints as points in one space of your choice, and use no
scene, skeleton or physics.

- **`Limb::solve`** bends two bones, equal or not, until their end is on a target.
  The middle joint goes to the side that `bend` points to. Toward a target too far
  or too near, the limb is stretched or folded.
- **`Limb::nearest`** says how near the end may come to the root when the middle joint
  bends by at most an angle. Keep the target at least that far away.
- **`Limb::turns`** gives the turns that take the two bones from one pose to
  another. Put each in front of its bone's rotation.
- **`turn_toward`** turns one direction to another, up to a limit.
- **`FootPlacement`** keeps one foot on uneven ground. Each frame it takes the foot
  as it would be on flat ground (`FootStep`) and a function that finds the
  surface at a point (`Ground`). While `down` is set, the foot stays where it
  came down. It lets go when `down` ends or the leg cannot reach, and then waits
  for the next step. A foot swings low just before it lands, so `down` needs more than
  its height: also check that it hardly moves over the ground. In the air it rises before an
  edge that its `velocity` takes it to. `up` need not be the sky: for a run on a wall it points
  away from the wall.
- **`Ground::below_sole`** joins the ground below the ankle and below the ball of the
  foot into one for the whole sole.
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

What Riftrunner, the first game to use them without a scene, needed besides:

- **The ground you see.** Its floor is broken up by a shader, up to 20 cm below the
  flat plane that the runner moves on. Feet looked right only once `Ground` returned
  the height that the shader draws. A test compares the two.
- **A hand that slides.** Measure the wall ahead of the hand, not only beside it, and
  begin to lift the hand before an edge or a gap. After it has lifted, let it wait
  about a quarter of a second, or it twitches at each gap in a row of them.
- **A target that is hit.** Take the target's position after everything that moves it
  in that frame. An enemy that recoils in the frame of the hit is otherwise missed.
- **A target too far.** Lean the body toward it. An arm that stretches to its full
  length looks stiff.
