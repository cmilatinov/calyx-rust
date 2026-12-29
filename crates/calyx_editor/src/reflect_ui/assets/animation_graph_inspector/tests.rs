use super::*;
use crate::reflect_ui::test_harness::InspectorHarness;
use crate::reflect_ui::type_inspector::InspectorContext;
use calyx_engine::assets::animation_graph::AnimationTransition;

fn node(name: &str, motion: AnimationMotion) -> AnimationNode {
    AnimationNode {
        id: Uuid::new_v4(),
        name: name.into(),
        motion,
        position: Default::default(),
    }
}

fn parameter(name: &str, value: AnimationParameterValue) -> AnimationParameter {
    AnimationParameter {
        id: Uuid::new_v4(),
        name: name.into(),
        value,
    }
}

/// A graph with the states Idle and Run, a transition from one to the other, and a
/// parameter of each kind. Returns the ids of the states and the transition.
fn graph() -> (AnimationGraph, [Uuid; 3]) {
    let mut graph = AnimationGraph::default();
    let idle = graph.add_node(node("Idle", AnimationMotion::default()));
    let run = graph.add_node(node(
        "Run",
        AnimationMotion::BlendTree1D(Default::default()),
    ));
    let transition = AnimationTransition {
        id: Uuid::new_v4(),
        name: "Start".into(),
        has_exit_time: false,
        exit_time: 1.0,
        duration: 0.2,
        offset: 0.0,
        conditions: Vec::new(),
    };
    let ids = [graph[idle].id, graph[run].id, transition.id];
    graph.add_edge(idle, run, transition);
    graph.parameters = vec![
        parameter("Speed", AnimationParameterValue::Float(0.0)),
        parameter("Lives", AnimationParameterValue::Int(0)),
        parameter("Grounded", AnimationParameterValue::Bool(false)),
        parameter("Jump", AnimationParameterValue::Trigger),
    ];
    (graph, ids)
}

#[test]
fn a_graph_shows_its_start_node_and_its_parameters() {
    let (mut graph, [_, run, _]) = graph();
    let mut h = InspectorHarness::new();
    let mut show = |ui: &mut InspectorUi, _: &InspectorContext| {
        AnimationGraphInspector::show_graph(ui, &mut graph);
    };
    h.idle(3, &mut show);
    assert_eq!(h.text_of("/Start Node"), "None");
    h.pick("/Start Node", &run.to_string(), &mut show);
    assert_eq!(h.text_of("/Start Node"), "Run");
    h.pick("/parameters/0/Type", "1", &mut show);
    h.click("/parameters:add", &mut show);
    h.click("/parameters/3:remove", &mut show);
    h.click("/parameters/2/Value", &mut show);

    assert_eq!(graph.start_node, Some(run));
    let names: Vec<_> = graph.parameters.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(names, ["Speed", "Lives", "Grounded", "Untitled Parameter"]);
    assert!(graph.parameters[0].value.is_int());
    let grounded = graph.parameters[2].value;
    assert!(matches!(grounded, AnimationParameterValue::Bool(true)));
}

#[test]
fn a_state_shows_its_name_and_its_clip() {
    let (mut graph, [idle, ..]) = graph();
    let mut h = InspectorHarness::new();
    let mut show = |ui: &mut InspectorUi, ctx: &InspectorContext| {
        AnimationGraphInspector::show_node(ui, ctx.assets.assets(), &mut graph, idle);
    };
    h.idle(3, &mut show);
    assert_eq!(h.text_of("/ID"), idle.to_string());
    assert_eq!(h.text_of("/Animation"), "None");
    assert!(h.shows("/Speed"));
    h.click("/Name", &mut show);
    h.type_text("Rest", &mut show);
    h.click("/Loop", &mut show);
    let AnimationNode { name, motion, .. } = graph.node_weights().next().unwrap();
    assert!(name.contains("Rest"), "the name is {name}");
    let AnimationMotion::AnimationClip(clip) = motion else {
        panic!("it should still be a clip");
    };
    assert!(!clip.looped);
}

#[test]
fn a_blend_tree_shows_its_parameter_and_its_motions() {
    let (mut graph, [_, run, _]) = graph();
    let speed = graph.parameters[0].id;
    let mut h = InspectorHarness::new();
    let mut show = |ui: &mut InspectorUi, ctx: &InspectorContext| {
        AnimationGraphInspector::show_node(ui, ctx.assets.assets(), &mut graph, run);
    };
    h.idle(3, &mut show);
    h.pick("/Parameter", &speed.to_string(), &mut show);
    h.click("/motions:add", &mut show);
    assert!(h.shows("/motions/0/Animation"));
    h.drag("/motions/0/Threshold", (20.0, 0.0), &mut show);

    let motion = &graph.node_weights().nth(1).unwrap().motion;
    let AnimationMotion::BlendTree1D(tree) = motion else {
        panic!("it should still be a blend tree");
    };
    assert_eq!(tree.parameters, [speed]);
    assert!(tree.motions[0].threshold[0] > 0.0);
}

/// A condition offers the comparisons of its parameter's kind, and becomes one of them
/// when the user picks a parameter.
#[test]
fn a_condition_follows_its_parameter() {
    let (mut graph, [.., transition]) = graph();
    let [speed, lives, grounded, jump] = [0, 1, 2, 3].map(|at| graph.parameters[at].id);
    let mut h = InspectorHarness::new();
    let condition = |graph: &AnimationGraph| {
        let transition = graph.edge_weights().next().unwrap();
        transition.conditions[0].condition
    };
    macro_rules! show {
        () => {
            &mut |ui: &mut InspectorUi, _: &InspectorContext| {
                AnimationGraphInspector::show_transition(ui, &mut graph, transition);
            }
        };
    }
    h.idle(3, show!());
    assert!(h.texts().iter().any(|text| text == "Idle -> Run"));
    h.click("/conditions:add", show!());
    let (parameter, comparison) = ("/conditions/0/parameter", "/conditions/0/condition");
    assert!(!h.shows(comparison), "there is no parameter yet");

    h.pick(parameter, &speed.to_string(), show!());
    h.pick(comparison, "1", show!());
    h.drag("/conditions/0/value", (20.0, 0.0), show!());
    let AnimationCondition::Float(FloatCondition::Greater(value)) = condition(&graph) else {
        panic!("it should compare a number");
    };
    assert!(value > 0.0);

    h.pick(parameter, &lives.to_string(), show!());
    h.pick(comparison, "3", show!());
    let is_not_equal = |it| matches!(it, AnimationCondition::Int(IntCondition::NotEqual(0)));
    assert!(is_not_equal(condition(&graph)));

    h.pick(parameter, &grounded.to_string(), show!());
    h.pick(comparison, "1", show!());
    let is_false = |it| matches!(it, AnimationCondition::Bool(BoolCondition::False));
    assert!(is_false(condition(&graph)));

    h.pick(parameter, &jump.to_string(), show!());
    assert!(matches!(condition(&graph), AnimationCondition::Trigger));
    assert!(!h.shows(comparison));
}

#[test]
fn the_exit_time_can_change_only_while_the_transition_has_one() {
    let (mut graph, [.., transition]) = graph();
    let exit_time = |graph: &AnimationGraph| graph.edge_weights().next().unwrap().exit_time;
    let mut h = InspectorHarness::new();
    let show = |graph: &mut AnimationGraph, ui: &mut InspectorUi| {
        AnimationGraphInspector::show_transition(ui, graph, transition);
    };
    h.idle(3, &mut |ui, _| show(&mut graph, ui));
    h.drag("/Exit Time", (20.0, 0.0), &mut |ui, _| show(&mut graph, ui));
    assert_eq!(exit_time(&graph), 1.0);
    h.click("/Has Exit Time", &mut |ui, _| show(&mut graph, ui));
    h.drag("/Exit Time", (20.0, 0.0), &mut |ui, _| show(&mut graph, ui));
    assert!(exit_time(&graph) > 1.0);
}

#[test]
fn a_transition_starts_its_target_at_the_offset() {
    let (mut graph, [.., transition]) = graph();
    let mut h = InspectorHarness::new();
    let show = |graph: &mut AnimationGraph, ui: &mut InspectorUi| {
        AnimationGraphInspector::show_transition(ui, graph, transition);
    };
    h.idle(3, &mut |ui, _| show(&mut graph, ui));
    h.drag("/Offset", (20.0, 0.0), &mut |ui, _| show(&mut graph, ui));
    let offset = graph.edge_weights().next().unwrap().offset;
    assert!(offset > 0.0 && offset <= 1.0, "the offset is {offset}");
}
