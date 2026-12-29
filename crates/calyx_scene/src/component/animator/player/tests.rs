use super::*;
use crate::assets::animation::{AnimationKeyFrames, VectorKeyFrame};
use crate::assets::animation_graph::{
    AnimationNode, AnimationParameter, BlendTree, BlendTreeMotion,
};

type Clips = HashMap<Uuid, Arc<Animation>>;

/// A hand-built state machine: states named by [`ExitTimeGraph::state`], transitions
/// between them, and one bool parameter `go` that every conditioned transition checks.
struct ExitTimeGraph {
    clips: Clips,
    graph: AnimationGraph,
    go: Uuid,
}

impl ExitTimeGraph {
    fn new() -> Self {
        let go = Uuid::new_v4();
        let mut graph = AnimationGraph::default();
        graph.parameters.push(AnimationParameter {
            id: go,
            name: "go".to_string(),
            value: AnimationParameterValue::Bool(false),
        });
        Self {
            clips: Clips::new(),
            graph,
            go,
        }
    }

    /// A clip `seconds` long at one tick per second, played at `speed`.
    fn clip(&mut self, seconds: f64, speed: f32) -> AnimationMotion {
        let id = Uuid::new_v4();
        let animation = Animation {
            node_keyframes: HashMap::new(),
            duration: seconds,
            ticks_per_second: 1.0,
        };
        self.clips.insert(id, Arc::new(animation));
        AnimationMotion::AnimationClip(AnimationClip {
            speed,
            animation: AssetRef::from_id(id),
            looped: true,
        })
    }

    /// Adds a state; the first one added is the start state.
    fn state(&mut self, name: &str, motion: AnimationMotion) -> NodeIndex {
        let id = Uuid::new_v4();
        if self.graph.start_node.is_none() {
            self.graph.start_node = Some(id);
        }
        self.graph.add_node(AnimationNode {
            id,
            name: name.to_string(),
            motion,
            position: Default::default(),
        })
    }

    /// Adds a state that plays a [`clip`](Self::clip).
    fn playing(&mut self, name: &str, seconds: f64, speed: f32) -> NodeIndex {
        let motion = self.clip(seconds, speed);
        self.state(name, motion)
    }

    /// Adds an instant transition. `exit_time` sets `has_exit_time`; `conditioned` makes it
    /// wait for `go` to be true.
    fn transition(
        &mut self,
        from: NodeIndex,
        to: NodeIndex,
        exit_time: Option<f32>,
        conditioned: bool,
    ) {
        let conditions = if conditioned {
            vec![AnimationParameterCondition {
                parameter: self.go,
                condition: AnimationCondition::Bool(BoolCondition::True),
            }]
        } else {
            vec![]
        };
        self.graph.add_edge(
            from,
            to,
            AnimationTransition {
                id: Uuid::new_v4(),
                name: String::new(),
                has_exit_time: exit_time.is_some(),
                exit_time: exit_time.unwrap_or(0.0),
                duration: 0.0,
                offset: 0.0,
                conditions,
            },
        );
    }

    fn player(self) -> PlayerUnderTest {
        PlayerUnderTest {
            clips: self.clips,
            graph: self.graph,
            player: AnimationPlayer::default(),
            went_on: false,
            go: self.go,
        }
    }
}

/// Steps a player the way a scene does, in frames of [`PlayerUnderTest::FRAME`] seconds, which
/// binary floats hold exactly.
struct PlayerUnderTest {
    clips: Clips,
    graph: AnimationGraph,
    player: AnimationPlayer,
    /// Whether the last frame began a transition.
    went_on: bool,
    go: Uuid,
}

impl PlayerUnderTest {
    const FRAME: f32 = 0.125;

    fn set_go(&mut self, value: bool) {
        self.player
            .parameters
            .insert(self.go, AnimationParameterValue::Bool(value));
    }

    /// Runs one frame: the state machine sees the time reached so far, then time advances.
    fn frame(&mut self) {
        let entered = self.player.entered;
        self.player.step(&self.graph, &self.clips);
        self.went_on = self.player.entered != entered;
        self.player.advance(Self::FRAME);
    }

    /// Runs frames until the state machine has seen `seconds` of time in the current state, or
    /// has left it.
    fn run_to(&mut self, seconds: f32) {
        self.went_on = false;
        while self.player.state_time <= seconds && !self.went_on {
            self.frame();
        }
    }

    fn state(&self) -> &str {
        &self.graph[self.player.state().unwrap()].name
    }
}

#[test]
fn exit_time_transition_waits_for_the_exit_time() {
    let mut graph = ExitTimeGraph::new();
    let a = graph.playing("A", 1.0, 1.0);
    let b = graph.playing("B", 1.0, 1.0);
    graph.transition(a, b, Some(0.75), true);
    let mut player = graph.player();
    player.set_go(true);

    player.run_to(0.625);
    assert!(!player.went_on, "started before the exit time");

    player.run_to(0.75);
    assert!(player.went_on, "did not start at the exit time");
    player.frame();
    assert_eq!(player.state(), "B");
}

#[test]
fn exit_time_transition_still_needs_its_conditions() {
    let mut graph = ExitTimeGraph::new();
    let a = graph.playing("A", 1.0, 1.0);
    let b = graph.playing("B", 1.0, 1.0);
    graph.transition(a, b, Some(0.75), true);
    let mut player = graph.player();

    player.run_to(0.875);
    assert!(!player.went_on);
    assert_eq!(player.state(), "A");
}

#[test]
fn exit_time_transition_without_conditions_flows_on_when_the_clip_ends() {
    // A clip of 2 ticks at speed 2 lasts one second.
    let mut graph = ExitTimeGraph::new();
    let a = graph.playing("A", 2.0, 2.0);
    let b = graph.playing("B", 1.0, 1.0);
    graph.transition(a, b, Some(1.0), false);
    let mut player = graph.player();

    player.run_to(0.875);
    assert!(!player.went_on);

    player.run_to(1.0);
    assert!(player.went_on);
    player.frame();
    assert_eq!(player.state(), "B");
}

#[test]
fn graph_without_parameters_flows_on_at_the_exit_time() {
    let mut graph = ExitTimeGraph::new();
    graph.graph.parameters.clear();
    let a = graph.playing("A", 1.0, 1.0);
    let b = graph.playing("B", 1.0, 1.0);
    graph.transition(a, b, Some(1.0), false);
    let mut player = graph.player();

    player.run_to(1.0);
    player.frame();
    assert_eq!(player.state(), "B");
    player.frame();
    assert_eq!(player.state(), "B", "returned to the start state");
}

#[test]
fn exit_time_below_one_fires_at_that_point_of_the_loop_the_conditions_pass_in() {
    let mut graph = ExitTimeGraph::new();
    let a = graph.playing("A", 1.0, 1.0);
    let b = graph.playing("B", 1.0, 1.0);
    graph.transition(a, b, Some(0.75), true);
    let mut player = graph.player();

    // The conditions pass a quarter into the second loop: wait for 75% of that loop.
    player.run_to(1.125);
    player.set_go(true);
    player.run_to(1.625);
    assert!(!player.went_on, "started before 75% of the loop");
    player.run_to(1.75);
    assert!(player.went_on, "did not start at 75% of the loop");
}

#[test]
fn exit_time_below_one_fires_at_once_when_the_conditions_pass_past_it() {
    let mut graph = ExitTimeGraph::new();
    let a = graph.playing("A", 1.0, 1.0);
    let b = graph.playing("B", 1.0, 1.0);
    graph.transition(a, b, Some(0.75), true);
    let mut player = graph.player();

    player.run_to(1.75);
    player.set_go(true);
    player.frame();
    assert!(player.went_on);
}

#[test]
fn exit_time_above_one_counts_loops() {
    let mut graph = ExitTimeGraph::new();
    let a = graph.playing("A", 1.0, 1.0);
    let b = graph.playing("B", 1.0, 1.0);
    graph.transition(a, b, Some(1.5), true);
    let mut player = graph.player();
    player.set_go(true);

    player.run_to(1.375);
    assert!(!player.went_on, "started before 1.5 loops");
    player.run_to(1.5);
    assert!(player.went_on, "did not start at 1.5 loops");
}

#[test]
fn exit_time_above_one_fires_at_its_fraction_of_each_later_loop() {
    let mut graph = ExitTimeGraph::new();
    let a = graph.playing("A", 1.0, 1.0);
    let b = graph.playing("B", 1.0, 1.0);
    graph.transition(a, b, Some(1.5), true);
    let mut player = graph.player();

    // The conditions pass a quarter into the third loop: wait for half of that loop.
    player.run_to(2.125);
    player.set_go(true);
    player.run_to(2.375);
    assert!(!player.went_on, "started before half of the loop");
    player.run_to(2.5);
    assert!(player.went_on, "did not start at half of the loop");
}

#[test]
fn exit_time_stepped_over_at_a_loop_boundary_still_fires() {
    // Frames see 0.875 and then 1.0 (fraction 0): no frame lands past 0.95 in a loop.
    let mut graph = ExitTimeGraph::new();
    let a = graph.playing("A", 1.0, 1.0);
    let b = graph.playing("B", 1.0, 1.0);
    graph.transition(a, b, Some(0.95), false);
    let mut player = graph.player();

    player.run_to(0.875);
    assert!(!player.went_on, "started before the exit time");
    player.run_to(1.0);
    assert!(player.went_on, "missed the exit time it stepped over");
}

#[test]
fn exit_time_above_one_stepped_over_at_a_loop_boundary_still_fires() {
    // A clip of 1 tick at speed 4 lasts a quarter second, so each frame is half a loop and
    // frames only ever land on fractions 0 and 0.5.
    let mut graph = ExitTimeGraph::new();
    let a = graph.playing("A", 1.0, 4.0);
    let b = graph.playing("B", 1.0, 1.0);
    graph.transition(a, b, Some(1.95), true);
    let mut player = graph.player();
    player.set_go(true);

    player.run_to(0.375);
    assert!(!player.went_on, "started before 1.95 loops");
    player.run_to(0.5);
    assert!(player.went_on, "missed the exit time it stepped over");
}

#[test]
fn transition_without_exit_time_fires_when_its_conditions_pass() {
    let mut graph = ExitTimeGraph::new();
    let a = graph.playing("A", 1.0, 1.0);
    let b = graph.playing("B", 1.0, 1.0);
    graph.transition(a, b, None, true);
    let mut player = graph.player();

    player.run_to(0.25);
    assert!(!player.went_on);
    player.set_go(true);
    player.frame();
    assert!(player.went_on);
}

#[test]
fn a_trigger_sets_off_one_transition() {
    let mut graph = ExitTimeGraph::new();
    graph.graph.parameters[0].value = AnimationParameterValue::Trigger;
    let a = graph.playing("A", 1.0, 1.0);
    let b = graph.playing("B", 1.0, 1.0);
    graph.transition(a, b, None, true);
    graph.transition(b, a, None, true);
    for transition in graph.graph.edge_weights_mut() {
        transition.conditions[0].condition = AnimationCondition::Trigger;
    }
    let mut player = graph.player();

    player.run_to(0.25);
    assert_eq!(player.state(), "A", "nothing set the trigger");
    for state in ["B", "A"] {
        let go = AnimationParameterValue::Trigger;
        player
            .player
            .set_parameter_with(&player.graph, "go", |_| go);
        player.frame();
        assert!(player.went_on);
        for _ in 0..4 {
            player.frame();
        }
        assert_eq!(player.state(), state);
        assert!(!player.went_on, "the trigger is used up");
    }
}

#[test]
fn a_parameter_set_before_the_first_frame_keeps_its_value() {
    let mut graph = ExitTimeGraph::new();
    graph.playing("A", 1.0, 1.0);
    let mut player = graph.player();
    player.set_go(true);
    player.frame();
    assert_eq!(player.state(), "A");
    let value = player.player.parameters[&player.go];
    assert!(matches!(value, AnimationParameterValue::Bool(true)));
}

#[test]
fn exit_time_counts_from_when_the_state_was_entered() {
    let mut graph = ExitTimeGraph::new();
    let a = graph.playing("A", 1.0, 1.0);
    let b = graph.playing("B", 1.0, 1.0);
    let c = graph.playing("C", 1.0, 1.0);
    graph.transition(a, b, None, true);
    graph.transition(b, c, Some(0.5), false);
    let mut player = graph.player();

    player.run_to(0.625);
    player.set_go(true);
    player.frame();
    player.frame();
    assert_eq!(player.state(), "B");

    player.run_to(0.375);
    assert!(!player.went_on, "B's exit time counted A's time");
    player.run_to(0.5);
    assert!(player.went_on);
}

#[test]
fn blend_tree_state_length_is_the_blend_weighted_clip_length() {
    // Halfway between a 1 s clip and a 3 s clip, both weigh half: the state lasts 2 s.
    let mut graph = ExitTimeGraph::new();
    let blend = Uuid::new_v4();
    graph.graph.parameters.push(AnimationParameter {
        id: blend,
        name: "blend".to_string(),
        value: AnimationParameterValue::Float(0.5),
    });
    let tree = BlendTree::<1> {
        parameters: vec![blend],
        motions: vec![
            BlendTreeMotion {
                threshold: [0.0],
                motion: graph.clip(1.0, 1.0),
            },
            BlendTreeMotion {
                threshold: [1.0],
                motion: graph.clip(3.0, 1.0),
            },
        ],
    };
    let a = graph.state("A", AnimationMotion::BlendTree1D(tree));
    let b = graph.playing("B", 1.0, 1.0);
    graph.transition(a, b, Some(0.5), false);
    let mut player = graph.player();

    player.run_to(0.875);
    assert!(!player.went_on, "used a length under 2 s");
    player.run_to(1.0);
    assert!(player.went_on, "used a length over 2 s");
}

#[test]
fn a_state_whose_clip_does_not_loop_stays_past_its_exit_time() {
    let mut graph = ExitTimeGraph::new();
    let mut motion = graph.clip(1.0, 1.0);
    let AnimationMotion::AnimationClip(clip) = &mut motion else {
        unreachable!()
    };
    clip.looped = false;
    let a = graph.state("A", motion);
    let b = graph.playing("B", 1.0, 1.0);
    graph.transition(a, b, Some(0.75), true);
    let mut player = graph.player();

    player.run_to(1.25);
    player.set_go(true);
    player.frame();
    assert_eq!(player.state(), "B", "waited for a loop that does not come");
}

/// States that move one bone along x: `Low` stays at 0, `High` at 1, `Rise` goes from 0 to 1 in
/// a second and then stays, `Run` does so in a loop and `Back` is `Run` backwards.
struct Moving {
    clips: Clips,
    graph: AnimationGraph,
    player: AnimationPlayer,
    skeleton: SkeletonMotion,
}

impl Moving {
    const FRAME: f32 = 1.0 / 64.0;

    fn new() -> Self {
        let mut graph = AnimationGraph::default();
        let mut clips = Clips::new();
        let states = [
            ("Low", [0.0, 0.0], true),
            ("High", [1.0, 1.0], true),
            ("Rise", [0.0, 1.0], false),
            ("Run", [0.0, 1.0], true),
            ("Back", [0.0, 1.0], true),
        ];
        for (name, ends, looped) in states {
            let [from, to] = ends.map(|x| Vec3::new(x, 0.0, 0.0));
            let keys = AnimationKeyFrames {
                positions: [(0.0, from), (1.0, to)]
                    .map(|(time, value)| VectorKeyFrame { value, time })
                    .into(),
                rotations: vec![],
                scaling: vec![],
            };
            let id = Uuid::new_v4();
            let animation = Animation {
                node_keyframes: HashMap::from([("bone".to_string(), keys)]),
                duration: 1.0,
                ticks_per_second: 1.0,
            };
            clips.insert(id, Arc::new(animation));
            graph.add_node(AnimationNode {
                id,
                name: name.to_string(),
                motion: AnimationMotion::AnimationClip(AnimationClip {
                    speed: if name == "Back" { -1.0 } else { 1.0 },
                    animation: AssetRef::from_id(id),
                    looped,
                }),
                position: Default::default(),
            });
        }
        Self {
            clips,
            graph,
            player: AnimationPlayer::default(),
            skeleton: SkeletonMotion::default(),
        }
    }

    fn go(&mut self, state: &str, duration: f32, offset: f32) {
        assert!(self
            .player
            .cross_fade(&self.graph, &self.clips, state, duration, offset));
    }

    /// Where the bone is in each frame of the next `seconds`.
    fn play(&mut self, seconds: f32) -> Vec<f32> {
        (0..(seconds / Self::FRAME) as usize)
            .map(|_| {
                self.player.step(&self.graph, &self.clips);
                let bone = self.player.bone_transform(
                    &self.graph,
                    &self.clips,
                    &mut self.skeleton,
                    "bone",
                    &Transform::default(),
                );
                self.player.advance(Self::FRAME);
                bone.unwrap().position.x
            })
            .collect()
    }
}

/// The largest change of speed between two frames of `path`, per second.
fn hardest_jolt(path: &[f32]) -> f32 {
    path.windows(3)
        .map(|it| (it[2] - 2.0 * it[1] + it[0]).abs() / Moving::FRAME)
        .fold(0.0, f32::max)
}

#[test]
fn a_transition_moves_the_pose_over_within_its_duration() {
    let mut moving = Moving::new();
    moving.go("Low", 0.0, 0.0);
    let mut path = moving.play(0.25);
    moving.go("High", 0.5, 0.0);
    path.extend(moving.play(0.5));
    assert!(moving.play(0.25).iter().all(|x| (x - 1.0).abs() < 1e-6));

    assert!(path.iter().all(|x| (-1e-6..=1.0 + 1e-6).contains(x)));
    assert!(path.windows(2).all(|it| it[1] >= it[0] - 1e-6));
    assert!(path.windows(2).all(|it| it[1] - it[0] < 0.1), "{path:?}");
    assert!((path[32] - 0.5).abs() < 0.05, "halfway at half the time");
}

#[test]
fn a_transition_keeps_the_speed_the_bone_had() {
    let mut moving = Moving::new();
    moving.go("Rise", 0.0, 0.0);
    let mut path = moving.play(0.5);
    moving.go("Low", 0.5, 0.0);
    path.extend(moving.play(0.5));
    // It moved by one a second. A blend that dropped that speed would jolt by one in a frame.
    assert!(hardest_jolt(&path) < 0.4, "{path:?}");
}

#[test]
fn a_transition_out_of_rest_gathers_speed() {
    // Both states have the bone at the same place, but one at rest and the other on its way.
    let mut moving = Moving::new();
    moving.go("Low", 0.0, 0.0);
    let mut path = moving.play(0.25);
    moving.go("Run", 0.5, 0.0);
    path.extend(moving.play(0.75));
    assert!(hardest_jolt(&path) < 0.6, "{path:?}");
}

#[test]
fn a_transition_goes_on_from_the_middle_of_another() {
    let mut moving = Moving::new();
    moving.go("Low", 0.0, 0.0);
    let mut path = moving.play(0.25);
    for state in ["High", "Low", "Rise"] {
        moving.go(state, 0.5, 0.0);
        path.extend(moving.play(0.25));
    }
    path.extend(moving.play(0.5));
    // It moves by up to three a second, which a blend that starts again would drop in a frame.
    assert!(hardest_jolt(&path) < 1.0, "{path:?}");
}

#[test]
fn where_a_loop_starts_again_is_no_speed() {
    // Left in each of the frames around the one in which the clip goes from 1 back to 0.
    for frames in 62..=67 {
        for state in ["Run", "Back"] {
            let mut moving = Moving::new();
            moving.go(state, 0.0, 0.0);
            moving.play(frames as f32 * Moving::FRAME);
            moving.go("Low", 0.5, 0.0);
            let path = moving.play(0.5);
            let far = path.iter().all(|x| (-0.2..=1.2).contains(x));
            assert!(far, "{state} left after {frames} frames: {path:?}");
        }
    }
    // Entered where it is about to. The clip itself then goes from one end to the other.
    for (state, offset) in [("Back", 0.0), ("Run", 0.999), ("Run", 1.0)] {
        let mut moving = Moving::new();
        moving.go("Low", 0.0, 0.0);
        moving.play(0.25);
        moving.go(state, 0.5, offset);
        let path = moving.play(0.5);
        let far = path.iter().all(|x| (-1.2..=1.2).contains(x));
        assert!(far, "{state} entered at {offset}: {path:?}");
    }
}

#[test]
fn without_a_duration_the_pose_jumps_and_the_jump_is_no_speed() {
    let mut moving = Moving::new();
    moving.go("Low", 0.0, 0.0);
    moving.play(0.25);
    moving.go("High", 0.0, 0.0);
    assert_eq!(moving.play(Moving::FRAME), [1.0]);
    moving.go("Low", 0.5, 0.0);
    let path = moving.play(0.5);
    assert!(path.iter().all(|x| *x <= 1.0 + 1e-6), "{path:?}");
}

#[test]
fn a_clip_that_does_not_loop_holds_its_last_frame() {
    let mut moving = Moving::new();
    moving.go("Rise", 0.0, 0.0);
    assert_eq!(moving.play(1.5).last(), Some(&1.0));
    moving.go("Run", 0.0, 0.0);
    let last = *moving.play(1.5).last().unwrap();
    assert!((last - 0.5).abs() < 0.05, "a looped one starts again");
}

#[test]
fn a_state_begins_at_the_offset_of_its_transition() {
    let mut moving = Moving::new();
    moving.go("Rise", 0.0, 0.5);
    assert_eq!(moving.play(Moving::FRAME), [0.5]);
    let time = moving.player.normalized_time(&moving.graph, &moving.clips);
    assert_eq!(time, Some(0.5 + Moving::FRAME));
}

#[test]
fn a_cross_fade_to_no_state_changes_nothing() {
    let mut moving = Moving::new();
    moving.go("Low", 0.0, 0.0);
    let state = moving.player.state();
    let Moving {
        player,
        graph,
        clips,
        ..
    } = &mut moving;
    assert!(!player.cross_fade(graph, clips, "Fly", 0.5, 0.0));
    assert_eq!(player.state(), state);
}

#[test]
fn no_transition_starts_by_itself_while_one_is_under_way() {
    let mut graph = ExitTimeGraph::new();
    let a = graph.playing("A", 1.0, 1.0);
    let b = graph.playing("B", 1.0, 1.0);
    let c = graph.playing("C", 1.0, 1.0);
    graph.transition(a, b, None, false);
    graph.transition(b, c, Some(0.25), false);
    let first = graph.graph.edge_indices().next().unwrap();
    graph.graph[first].duration = 0.5;
    let mut player = graph.player();

    player.frame();
    assert_eq!(player.state(), "B", "a transition enters its state at once");
    player.run_to(0.25);
    assert_eq!(player.state(), "B");
    assert!(player.player.is_fading());
    player.run_to(0.5);
    assert_eq!(player.state(), "C", "missed the exit time during the fade");
}

#[test]
fn a_bone_without_a_channel_and_an_empty_blend_tree_keep_the_bind_pose() {
    let bind_pose = Transform::from_xyz(1.0, 2.0, 3.0);
    let mut moving = Moving::new();
    moving.graph.add_node(AnimationNode {
        id: Uuid::new_v4(),
        name: "Empty".to_string(),
        motion: AnimationMotion::BlendTree1D(BlendTree::<1>::default()),
        position: Default::default(),
    });
    for (state, bone) in [("Low", "other"), ("Empty", "bone")] {
        moving.go(state, 0.0, 0.0);
        let held = moving.player.bone_transform(
            &moving.graph,
            &moving.clips,
            &mut SkeletonMotion::default(),
            bone,
            &bind_pose,
        );
        let held = held.unwrap();
        assert_eq!(held.position, bind_pose.position);
        assert_eq!(held.rotation, bind_pose.rotation);
        assert_eq!(held.scale, bind_pose.scale);
    }
}
