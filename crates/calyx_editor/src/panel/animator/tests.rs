use super::graph_view::transition_lines;
use super::parameters::{part, ADD};
use super::{
    length, state_id, sub, GraphView, PanelAnimator, GRAPH, NEW_ANIMATION, NEW_BLEND_TREE,
    NEW_TRANSITION, REMOVE,
};
use crate::selection::{Selection, SelectionType};
use crate::ui::test_screen::{empty_project, rect, texts, TestScreen};
use crate::ui::theme::graph::{STATE_WIDTH, TRANSITION_GAP};
use crate::ui::Held;
use crate::EditorAppState;
use calyx_engine::assets::animation_graph::{
    AnimationGraph, AnimationMotion, AnimationNode, AnimationParameterValue,
};
use calyx_engine::assets::AssetHandle;
use calyx_engine::component::ComponentAnimator;
use calyx_engine::scene::GameObject;
use calyx_engine::test_support::TestAssets;
use calyx_engine::ui::{PaintCommand, UiFrame, UiInput, UiKey, UiPoint, UiRect, UiSize};
use uuid::Uuid;

/// The panel with a graph of two states.
struct Test {
    screen: TestScreen,
    panel: PanelAnimator,
    state: Box<EditorAppState>,
    graph: AssetHandle<AnimationGraph>,
    idle: Uuid,
    walk: Uuid,
    _assets: TestAssets,
}

fn node(name: &str, x: f32) -> AnimationNode {
    AnimationNode {
        id: Uuid::new_v4(),
        name: name.to_owned(),
        motion: AnimationMotion::default(),
        position: UiPoint::new(x, 50.0),
    }
}

impl Test {
    fn new() -> Self {
        let (assets, state) = empty_project();
        let mut graph = AnimationGraph::default();
        let (idle, walk) = (node("Idle", 0.0), node("Walk", 300.0));
        let ids = (idle.id, walk.id);
        graph.add_node(idle);
        graph.add_node(walk);
        let graph = AssetHandle::new(graph);
        let mut test = Self {
            screen: TestScreen::new(900.0, 500.0),
            panel: PanelAnimator {
                graph: Some(graph.clone()),
                ..Default::default()
            },
            state,
            graph,
            idle: ids.0,
            walk: ids.1,
            _assets: assets,
        };
        test.show();
        test
    }

    fn show(&mut self) -> UiFrame {
        self.screen.show(&mut self.panel, &mut self.state)
    }

    fn click(&mut self, id: &str) {
        self.screen.click(&mut self.panel, &mut self.state, id);
    }

    fn right_click(&mut self, id: &str) {
        self.screen
            .right_click(&mut self.panel, &mut self.state, id);
        self.show();
    }

    fn frame(&mut self, input: UiInput, held: Held) -> UiFrame {
        self.screen
            .frame(&mut self.panel, &mut self.state, input, held)
    }

    fn place(&mut self, id: &str) -> UiPoint {
        rect(&self.show(), id).unwrap().center()
    }

    fn click_at(&mut self, at: UiPoint) {
        for pointer_down in [false, true, false] {
            self.frame(at_pointer(at, pointer_down), Held::default());
        }
    }

    /// Drags with the primary button from `start` by `x` and `y`.
    fn drag(&mut self, start: UiPoint, x: f32, y: f32) {
        let end = UiPoint::new(start.x + x, start.y + y);
        for (at, is_down) in [(start, false), (start, true), (end, true), (end, false)] {
            self.frame(at_pointer(at, is_down), Held::default());
        }
    }

    fn delete(&mut self) {
        self.screen
            .key(&mut self.panel, &mut self.state, UiKey::Delete);
    }

    fn position(&self, id: Uuid) -> UiPoint {
        let graph = self.graph.read();
        let mut nodes = graph.node_weights();
        nodes.find(|node| node.id == id).unwrap().position
    }

    fn view(&self) -> GraphView {
        self.panel.view.unwrap()
    }

    fn connect(&mut self, from: Uuid, to: Uuid) -> Uuid {
        self.right_click(&state_id(from));
        self.click(NEW_TRANSITION);
        self.click(&state_id(to));
        let graph = self.graph.read();
        graph.edge_weights().last().unwrap().id
    }

    fn is_selected(&self, ty: fn(Uuid) -> SelectionType, id: Uuid) -> bool {
        self.state
            .session
            .selection
            .contains(ty(self.graph.id()), id)
    }

    /// Selects a new object with an animator.
    fn select_animator(&mut self) -> GameObject {
        let scene = self.state.session.game.scenes.current_scene_mut();
        let object = scene.create(None, None);
        scene.add_component(object, ComponentAnimator::default());
        let id = scene.uuid(object);
        self.state.session.selection = Selection::from_id(SelectionType::GameObject, id);
        object
    }
}

fn at_pointer(at: UiPoint, pointer_down: bool) -> UiInput {
    UiInput {
        pointer_position: Some(at),
        pointer_down,
        ..Default::default()
    }
}

fn assert_near(a: UiPoint, b: UiPoint) {
    assert!(length(sub(a, b)) < 0.01, "{a:?} is not {b:?}");
}

#[test]
fn a_right_click_on_the_graph_makes_states_there() {
    let mut test = Test::new();
    let at = test.place(GRAPH);
    let place = test.view().to_graph(test.panel.area, at);
    for (item, name, aside) in [
        (NEW_ANIMATION, "Animation", 80.0),
        (NEW_BLEND_TREE, "Blend Tree", -80.0),
    ] {
        test.panel.view.as_mut().unwrap().center = place;
        // Away from the state that is there.
        test.panel
            .view
            .as_mut()
            .unwrap()
            .pan(UiPoint::new(0.0, aside));
        let place = test.view().to_graph(test.panel.area, at);
        test.right_click(GRAPH);
        test.click(item);
        let graph = test.graph.read();
        let made = graph.node_weights().last().unwrap();
        assert_eq!(made.name, name);
        assert_near(made.position, place);
        let is_clip = matches!(made.motion, AnimationMotion::AnimationClip(_));
        assert_eq!(is_clip, item == NEW_ANIMATION);
    }
    assert!(test.panel.menu.is_none(), "a pick closes the menu");
}

#[test]
fn a_click_selects_a_state_and_the_next_one_its_graph() {
    let mut test = Test::new();
    let idle = test.idle;
    test.click(&state_id(idle));
    assert!(test.is_selected(SelectionType::AnimationNode, idle));
    assert!(test.show().paint_commands.len() > 1);
    test.click(&state_id(idle));
    let selection = &test.state.session.selection;
    assert!(selection.contains(SelectionType::Asset, test.graph.id()));
}

#[test]
fn a_drag_moves_a_state_and_selects_nothing() {
    let mut test = Test::new();
    let (idle, walk) = (test.idle, test.walk);
    test.panel.view.as_mut().unwrap().zoom = 0.5;
    let start = test.place(&state_id(idle));
    test.drag(start, 30.0, -20.0);
    assert_near(test.position(idle), UiPoint::new(60.0, 10.0));
    assert_near(test.position(walk), UiPoint::new(300.0, 50.0));
    assert!(test.state.session.selection.is(SelectionType::None));

    // A hand that shakes during a click does not move it.
    let start = test.place(&state_id(idle));
    test.drag(start, 2.0, 1.0);
    assert_near(test.position(idle), UiPoint::new(60.0, 10.0));
    assert!(test.is_selected(SelectionType::AnimationNode, idle));
}

#[test]
fn a_transition_is_made_between_two_states_and_selected_by_its_line() {
    let mut test = Test::new();
    let (idle, walk) = (test.idle, test.walk);
    let first = test.connect(idle, walk);
    let second = test.connect(walk, idle);
    let graph = test.graph.clone();
    assert_eq!(graph.read().edge_count(), 2);
    assert!(test.state.session.selection.is(SelectionType::None));

    let (idle, walk) = (test.place(&state_id(idle)), test.place(&state_id(walk)));
    let middle = UiPoint::new((idle.x + walk.x) / 2.0, idle.y);
    // The two lie side by side.
    let mut hit = Vec::new();
    for aside in [-8.0, 8.0] {
        test.click_at(UiPoint::new(middle.x, middle.y + aside));
        let selection = &test.state.session.selection;
        let ty = SelectionType::AnimationTransition(graph.id());
        hit.extend(selection.first(ty));
    }
    hit.sort();
    let mut made = vec![first, second];
    made.sort();
    assert_eq!(hit, made);

    test.click_at(UiPoint::new(middle.x, middle.y + 8.0));
    assert!(test.state.session.selection.is(SelectionType::Asset));
    test.click_at(UiPoint::new(middle.x, middle.y + 60.0));
    assert!(test.state.session.selection.is(SelectionType::Asset));
}

#[test]
fn a_new_transition_needs_another_state_and_ends_with_a_click_beside_them() {
    let mut test = Test::new();
    let (idle, walk) = (test.idle, test.walk);
    test.right_click(&state_id(idle));
    test.click(NEW_TRANSITION);
    test.click(&state_id(idle));
    assert_eq!(test.panel.new_transition, Some(idle));
    let graph = test.place(GRAPH);
    test.click_at(UiPoint::new(graph.x, graph.y + 150.0));
    assert_eq!(test.panel.new_transition, None);
    test.click(&state_id(walk));
    assert_eq!(test.graph.read().edge_count(), 0);
}

#[test]
fn a_removed_state_takes_its_transitions_and_its_selection_with_it() {
    let mut test = Test::new();
    let (idle, walk) = (test.idle, test.walk);
    test.connect(idle, walk);
    test.click(&state_id(idle));
    test.right_click(&state_id(idle));
    test.click(REMOVE);
    let graph = test.graph.read();
    assert_eq!((graph.node_count(), graph.edge_count()), (1, 0));
    assert!(test.state.session.selection.is(SelectionType::Asset));
}

#[test]
fn a_transition_is_removed_by_its_menu_or_with_delete() {
    for by_menu in [true, false] {
        let mut test = Test::new();
        let (idle, walk) = (test.idle, test.walk);
        test.connect(idle, walk);
        let kept = test.connect(walk, idle);
        let (from, to) = (test.place(&state_id(idle)), test.place(&state_id(walk)));
        let line = UiPoint::new((from.x + to.x) / 2.0, from.y - 8.0);
        test.click_at(line);
        let removed = SelectionType::AnimationTransition(test.graph.id());
        let removed = test.state.session.selection.first(removed).unwrap();
        assert_ne!(removed, kept);
        if by_menu {
            for secondary_down in [false, true, false] {
                let input = UiInput {
                    secondary_down,
                    ..at_pointer(line, false)
                };
                test.frame(input, Held::default());
            }
            test.click(REMOVE);
        } else {
            // A field that is edited keeps the key.
            test.click(ADD);
            let parameter = test.graph.read().parameters[0].id;
            test.click(&part(parameter, "name"));
            test.delete();
            assert_eq!(test.graph.read().edge_count(), 2);
            test.click_at(line);
            test.click_at(line);
            test.delete();
        }
        let graph = test.graph.read();
        let left: Vec<_> = graph.edge_weights().map(|edge| edge.id).collect();
        assert_eq!((graph.node_count(), left), (2, vec![kept]));
        assert!(test.state.session.selection.is(SelectionType::Asset));
    }
}

#[test]
fn delete_removes_the_selected_state() {
    let mut test = Test::new();
    let (idle, walk) = (test.idle, test.walk);
    test.connect(idle, walk);
    test.click(&state_id(idle));
    test.delete();
    let graph = test.graph.read();
    assert_eq!((graph.node_count(), graph.edge_count()), (1, 0));
}

/// A transition past a state between its two states lies on those from state to state.
#[test]
fn transitions_on_the_same_line_can_each_be_seen_and_clicked() {
    let mut test = Test::new();
    let (idle, walk) = (test.idle, test.walk);
    let run = node("Run", 600.0);
    let run_id = run.id;
    test.graph.write().add_node(run);
    test.panel.view = None;
    test.show();
    let mut made = [(idle, walk), (walk, run_id), (run_id, idle)].map(|(from, to)| {
        let id = test.connect(from, to);
        test.panel.new_transition = None;
        id
    });

    let lines = transition_lines(&test.graph.read());
    let head = |id: Uuid| lines.iter().find(|line| line.id == id).unwrap().head;
    assert!((head(made[0]).y - head(made[2]).y).abs() >= TRANSITION_GAP);
    assert_eq!(head(made[0]).y, head(made[1]).y);
    // The state in the middle does not cover the arrow.
    assert!((head(made[2]).x - 300.0).abs() > STATE_WIDTH / 2.0);

    let mut hit = made.map(|id| {
        let at = test.view().to_panel(test.panel.area, head(id));
        test.click_at(at);
        let ty = SelectionType::AnimationTransition(test.graph.id());
        let hit = test.state.session.selection.first(ty);
        hit.expect("the line is under the pointer")
    });
    assert_eq!(hit, made);
    hit.sort();
    made.sort();
    assert_eq!(hit, made);
}

#[test]
fn drags_and_the_wheel_move_the_view_and_zoom_keeps_what_is_under_the_pointer() {
    let mut test = Test::new();
    let start = test.place(GRAPH);
    let start = UiPoint::new(start.x, start.y + 100.0);
    let before = test.view();
    test.drag(start, 40.0, 25.0);
    let moved = sub(before.center, test.view().center).scaled(before.zoom);
    assert_near(moved, UiPoint::new(40.0, 25.0));

    let before = test.view();
    let wheel = UiInput {
        scroll: -30.0,
        ..at_pointer(start, false)
    };
    let held = Held {
        scroll_x: 10.0,
        ..Default::default()
    };
    test.frame(at_pointer(start, false), Held::default());
    test.frame(wheel.clone(), held);
    let moved = sub(before.center, test.view().center).scaled(before.zoom);
    assert_near(moved, UiPoint::new(10.0, -30.0));

    let zoom = |zoom| Held {
        zoom,
        ..Default::default()
    };
    let area = test.panel.area;
    let under = test.view().to_graph(area, start);
    test.frame(at_pointer(start, false), zoom(0.5));
    assert!(test.view().zoom < 0.6);
    assert_near(test.view().to_graph(area, start), under);
    test.frame(at_pointer(start, false), zoom(10.0));
    assert_eq!(test.view().zoom, 1.0);

    // Over the parameters the wheel is not the graph's.
    let before = test.view();
    let aside = test.place(ADD);
    test.frame(at_pointer(aside, false), Held::default());
    let wheel = UiInput {
        scroll: -30.0,
        ..at_pointer(aside, false)
    };
    test.frame(wheel, held);
    assert_eq!(test.view(), before);
}

#[test]
fn a_drag_with_another_button_moves_the_view_and_opens_no_menu() {
    let mut test = Test::new();
    let start = test.place(&state_id(test.idle));
    let end = UiPoint::new(start.x + 40.0, start.y);
    for middle_down in [false, true] {
        let before = test.view();
        for (at, is_down) in [(start, false), (start, true), (end, true), (end, false)] {
            let input = UiInput {
                secondary_down: is_down && !middle_down,
                ..at_pointer(at, false)
            };
            let held = Held {
                middle_down: is_down && middle_down,
                ..Default::default()
            };
            test.frame(input, held);
        }
        let moved = sub(before.center, test.view().center).scaled(before.zoom);
        assert_near(moved, UiPoint::new(40.0, 0.0));
        assert!(test.panel.menu.is_none());
        test.panel.view = Some(before);
    }
}

#[test]
fn a_graph_shows_all_its_states_first() {
    let graph = Test::new().graph;
    let area = UiRect::from_min_size(UiPoint::new(10.0, 20.0), UiSize::new(250.0, 200.0));
    let view = GraphView::of_all(&graph.read(), area);
    assert!(view.zoom < 1.0);
    for node in graph.read().node_weights() {
        assert!(area.contains(view.to_panel(area, node.position)));
    }
}

#[test]
fn parameters_are_added_edited_and_removed() {
    let mut test = Test::new();
    test.click(ADD);
    test.click(ADD);
    let parameters = |test: &Test| test.graph.read().parameters.clone();
    let id = parameters(&test)[0].id;
    let (panel, state) = (&mut test.panel, &mut test.state);
    test.screen.type_into(panel, state, &part(id, "name"), "!");
    test.screen
        .type_into(panel, state, &part(id, "value"), "2.5");
    test.screen.key(panel, state, UiKey::Enter);
    let first = parameters(&test)[0].clone();
    assert!(first.name.contains('!'), "{}", first.name);
    assert!(matches!(first.value, AnimationParameterValue::Float(value) if value == 2.5));

    let kinds = [
        ("Integer", AnimationParameterValue::is_int as fn(&_) -> bool),
        ("Boolean", AnimationParameterValue::is_bool),
        ("Trigger", AnimationParameterValue::is_trigger),
    ];
    for (name, is_kind) in kinds {
        test.click(&part(id, "kind"));
        assert!(texts(&test.show()).contains(&name));
        let (panel, state) = (&mut test.panel, &mut test.state);
        test.screen.key(panel, state, UiKey::ArrowDown);
        test.screen.key(panel, state, UiKey::Enter);
        assert!(is_kind(&parameters(&test)[0].value), "not {name}");
        test.show();
        if name == "Boolean" {
            test.click(&part(id, "value"));
            let value = parameters(&test)[0].value;
            assert!(matches!(value, AnimationParameterValue::Bool(true)));
        }
    }

    let second = parameters(&test)[1].id;
    let (from, to) = (part(id, "row"), part(second, "row"));
    let (from, to) = (test.place(&from), rect(&test.show(), &to).unwrap());
    // The mark at the left edge drags the row.
    let grip = UiPoint::new(to.min.x + 4.0, from.y);
    test.drag(grip, 0.0, to.max.y - 4.0 - from.y);
    let order: Vec<_> = parameters(&test).iter().map(|it| it.id).collect();
    assert_eq!(order, [second, id]);

    test.click(&part(second, "remove"));
    let left = parameters(&test);
    assert!(left.len() == 1 && left[0].id == id);
}

#[test]
fn a_number_stays_until_it_is_edited_and_then_fits_its_kind() {
    use AnimationParameterValue::{Float, Int};
    let mut test = Test::new();
    test.click(ADD);
    let id = part(test.graph.read().parameters[0].id, "value");
    let mut enter = |value, typed: Option<&str>| {
        test.graph.write().parameters[0].value = value;
        test.show();
        let (panel, state) = (&mut test.panel, &mut test.state);
        match typed {
            Some(typed) => test.screen.type_into(panel, state, &id, typed),
            None => test.screen.click(panel, state, &id),
        }
        test.screen.key(panel, state, UiKey::Enter);
        test.show();
        let value = test.graph.read().parameters[0].value;
        value
    };
    // More decimals than the field shows.
    let kept = enter(Float(0.123_456), None);
    assert!(matches!(kept, Float(0.123_456)), "{kept:?}");
    let most = enter(Float(0.0), Some("1e300"));
    assert!(matches!(most, Float(f32::MAX)), "{most:?}");
    let least = enter(Int(0), Some("-9999999999"));
    assert!(matches!(least, Int(i32::MIN)), "{least:?}");
}

#[test]
fn a_trigger_is_set_off_in_the_selected_animator() {
    let mut test = Test::new();
    test.click(ADD);
    let id = test.graph.read().parameters[0].id;
    test.graph.write().parameters[0].value = AnimationParameterValue::Trigger;
    let is_set = |test: &Test, object| {
        let scene = test.state.session.game.scenes.simulation_scene();
        let set = scene.read_component::<ComponentAnimator, _, _>(object, |animator| {
            animator.parameters().contains_key(&id)
        });
        set.unwrap()
    };
    let object = test.select_animator();
    assert!(!is_set(&test, object));
    test.click(&part(id, "value"));
    assert!(is_set(&test, object));

    // Without an animator there is nothing to set off.
    test.state.session.selection = Selection::none();
    let frame = test.show();
    let control = frame.layout.find(&part(id, "value").as_str().into());
    assert!(control.unwrap().disabled);
}

#[test]
fn a_selected_animator_gets_the_values_without_an_undo_step() {
    let mut test = Test::new();
    test.click(ADD);
    let id = test.graph.read().parameters[0].id;
    let object = test.select_animator();
    let object = test.state.session.game.scenes.current_scene().uuid(object);
    test.state.session.game.scenes.start_simulation();

    let (panel, state) = (&mut test.panel, &mut test.state);
    test.screen.type_into(panel, state, &part(id, "value"), "3");
    test.screen.key(panel, state, UiKey::Enter);

    let game = &test.state.session.game;
    let scene = game.scenes.simulation_scene();
    let value = scene
        .read_component::<ComponentAnimator, _, _>(scene.find(object).unwrap(), |animator| {
            animator.parameters().get(&id).copied()
        });
    assert!(matches!(value, Some(Some(AnimationParameterValue::Float(value))) if value == 3.0));
    let starts_with = test.graph.read().parameters[0].value;
    assert!(matches!(starts_with, AnimationParameterValue::Float(value) if value == 0.0));
    assert!(!test.state.session.document.can_undo(game));
    // The column shows the value of the animator.
    let shows = |command: &PaintCommand| match command {
        PaintCommand::TextField(field) => field.text == "3.0",
        _ => false,
    };
    assert!(test.show().paint_commands.iter().any(shows));
}
