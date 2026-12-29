//! The states and transitions of an animation graph, and its parameters.
//!
//! The fields of the selected state or transition are in the inspector.

use self::graph_view::{
    add, length, state_box, sub, transition_at, transitions, GraphView, Transitions,
};
use self::parameters::{LiveValues, Parameters};
use crate::panel::Panel;
use crate::scene_edit::{write_untracked, UntrackedScene};
use crate::selection::{Selection, SelectionType};
use crate::ui::theme::graph::{DRAG_THRESHOLD, MIN_WIDTH};
use crate::ui::theme::{quiet, LEAST_PARAMETERS, POPUP_MOTION};
use crate::ui::{Held, Screen};
use crate::EditorAppState;
use calyx_engine::assets::animation_graph::{
    AnimationGraph, AnimationMotion, AnimationNode, AnimationTransition,
};
use calyx_engine::assets::AssetHandle;
use calyx_engine::component::ComponentAnimator;
use calyx_engine::scene::GameObject;
use calyx_engine::ui::{
    center, stack, Element, Menu, MenuItem, Split, Theme, UiContext, UiFrame, UiInput, UiKey,
    UiKeyboardEvent, UiLength, UiPoint, UiRect,
};
use petgraph::prelude::NodeIndex;
use uuid::Uuid;

mod graph_view;
mod parameters;

const SPLIT: &str = "animator/split";
const GRAPH: &str = "animator/graph";
const MENU: &str = "animator/menu";
const NEW_ANIMATION: &str = "animator/new-animation";
const NEW_BLEND_TREE: &str = "animator/new-blend-tree";
const NEW_TRANSITION: &str = "animator/new-transition";
const REMOVE: &str = "animator/remove";

pub struct PanelAnimator {
    graph: Option<AssetHandle<AnimationGraph>>,
    /// The part of the graph to show. A graph gets one on all its states in the first
    /// frame that has a place for it.
    view: Option<GraphView>,
    /// Where the graph lies in the window.
    area: UiRect,
    /// The shares of the parameters and the graph in the width.
    shares: [f32; 2],
    parameters: Parameters,
    menu: Option<OpenMenu>,
    /// The state that the transition starts from which the user makes.
    new_transition: Option<Uuid>,
    /// The press of the primary button that the graph or a state holds.
    press: Option<Press>,
    /// The press of another button, which only moves the view.
    other_press: Option<Press>,
    /// Whether a drag with another button ended in this frame. Its end is no click.
    other_drag_ended: bool,
    /// Where the pointer is while it is on the graph and nothing lies over that.
    pointer: Option<UiPoint>,
    hovered_transition: Option<Uuid>,
    /// Whether the last press was on the graph, which then takes Delete.
    is_active: bool,
    pressed_delete: bool,
}

struct OpenMenu {
    at: UiPoint,
    of: MenuOf,
}

/// What a menu is for.
#[derive(Clone, Copy, PartialEq)]
enum MenuOf {
    Graph,
    State(Uuid),
    Transition(Uuid),
}

/// A press that turns into a drag once the pointer has moved far enough.
struct Press {
    at: UiPoint,
    /// Where the pointer was in the last frame.
    last: UiPoint,
    is_drag: bool,
}

impl Press {
    fn new(at: UiPoint) -> Self {
        Self {
            at,
            last: at,
            is_drag: false,
        }
    }

    /// How far the drag went since the last frame.
    fn move_to(&mut self, pointer: UiPoint) -> UiPoint {
        self.is_drag |= length(sub(pointer, self.at)) > DRAG_THRESHOLD;
        if !self.is_drag {
            return UiPoint::ZERO;
        }
        sub(pointer, std::mem::replace(&mut self.last, pointer))
    }
}

impl Default for PanelAnimator {
    fn default() -> Self {
        Self {
            graph: None,
            view: None,
            area: UiRect::ZERO,
            shares: [1.0, 3.0],
            parameters: Parameters::default(),
            menu: None,
            new_transition: None,
            press: None,
            other_press: None,
            other_drag_ended: false,
            pointer: None,
            hovered_transition: None,
            is_active: false,
            pressed_delete: false,
        }
    }
}

impl Panel for PanelAnimator {
    fn screen(&self) -> &dyn Screen {
        self
    }

    fn screen_mut(&mut self) -> &mut dyn Screen {
        self
    }
}

impl Screen for PanelAnimator {
    fn prepare(&mut self, input: &mut UiInput, held: Held, state: &mut EditorAppState) {
        self.show_selected_graph(state);
        let is_held = input.secondary_down || held.middle_down;
        let ended = self.other_press.take_if(|_| !is_held);
        self.other_drag_ended = ended.is_some_and(|press| press.is_drag);
        self.pressed_delete = input
            .keyboard
            .contains(&UiKeyboardEvent::Key(UiKey::Delete));
        if input.pointer_down {
            let is_here = |point| self.area.contains(point);
            self.is_active = input.pointer_position.is_some_and(is_here);
        }
        let is_on_graph = self.pointer.is_some();
        let Some(pointer) = input.pointer_position else {
            self.other_press = None;
            return;
        };
        let Some(view) = &mut self.view else {
            return;
        };
        if is_on_graph {
            self.pointer = Some(pointer);
            view.pan(UiPoint::new(held.scroll_x, input.scroll));
            view.zoom_at(self.area, pointer, held.zoom);
        }
        if is_held && is_on_graph && self.other_press.is_none() {
            self.other_press = Some(Press::new(pointer));
        }
        if let Some(press) = &mut self.other_press {
            view.pan(press.move_to(pointer));
        }
    }

    fn build(&self, ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element {
        let Some(graph) = &self.graph else {
            return center(quiet(theme, "Open an animation graph to edit it."))
                .width(UiLength::Fill)
                .height(UiLength::Fill);
        };
        let graph = graph.read();
        let live = selected_object(state).and_then(|object| live_values(state, object));
        let [parameters, shown] = self.shares;
        let column = self
            .parameters
            .build(ui, theme, &graph.parameters, live.as_ref());
        Split::row(SPLIT)
            .pane(parameters, LEAST_PARAMETERS, column)
            .pane(shown, MIN_WIDTH, self.graph(theme, &graph, state))
            .build()
            .gap(theme.borders.thin)
    }

    fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        let Some(handle) = self.graph.clone() else {
            return;
        };
        if let Some(&[parameters, graph]) = frame.split(SPLIT) {
            self.shares = [parameters, graph];
        }
        let object = selected_object(state);
        let live = object.and_then(|object| live_values(state, object));
        let mut graph = handle.write();
        let changed = self
            .parameters
            .update(frame, &mut graph.parameters, live.as_ref());
        if let Some(object) = object.filter(|_| !changed.is_empty()) {
            // The scene file does not hold these values, so they skip the history.
            write_untracked(&mut state.session.game, UntrackedScene::Shown, |scene| {
                scene.write_component::<ComponentAnimator, _>(object, |animator| {
                    animator.parameters_mut().extend(changed);
                })
            });
        }

        let Some(node) = frame.layout.find(&GRAPH.into()) else {
            return;
        };
        self.area = node.rect;
        let area = self.area;
        let view = *self
            .view
            .get_or_insert_with(|| GraphView::of_all(&graph, area));
        let place = frame.pointer.map(|pointer| view.to_graph(area, pointer));
        let hovered_state = graph
            .node_weights()
            .find(|node| frame.hovered(state_id(node.id)))
            .map(|node| node.id);
        self.pointer = frame.pointer.filter(|_| frame.hovered(GRAPH));
        self.hovered_transition = place
            .filter(|_| self.pointer.is_some() && hovered_state.is_none())
            .and_then(|place| transition_at(&graph, place));

        self.update_menu(frame, &mut graph, &mut state.session.selection, handle.id());
        if self.pressed_delete && self.is_active && !frame.captured_keyboard {
            let selection = &mut state.session.selection;
            let selected = selection
                .first(SelectionType::AnimationNode(handle.id()))
                .or(selection.first(SelectionType::AnimationTransition(handle.id())));
            if let Some(id) = selected {
                self.remove(id, &mut graph, selection, handle.id());
            }
        }
        self.update_press(frame, &mut graph);
        if !self.press.as_ref().is_some_and(|press| press.is_drag) {
            let selection = &mut state.session.selection;
            self.update_click(frame, &mut graph, selection, handle.id());
        }
        if !self.is_pressed(frame, &graph) {
            self.press = None;
        }
    }
}

impl PanelAnimator {
    /// Shows the graph that is selected, or that the selected state or transition is in.
    /// Any other selection leaves the graph as it is.
    fn show_selected_graph(&mut self, state: &EditorAppState) {
        let selection = &state.session.selection;
        let id = match selection.ty() {
            SelectionType::AnimationNode(graph) | SelectionType::AnimationTransition(graph) => {
                Some(graph)
            }
            ty @ SelectionType::Asset => selection.first(ty),
            SelectionType::GameObject | SelectionType::None => None,
        };
        let is_shown = |id| self.graph.as_ref().is_some_and(|graph| graph.id() == id);
        let assets = state.session.game.registries.assets();
        let loaded = id.and_then(|id| assets.load_by_id::<AnimationGraph>(id).ok());
        let Some(graph) = loaded else {
            return;
        };
        if !is_shown(graph.id()) {
            // What belongs to the last graph goes with it.
            *self = Self {
                shares: self.shares,
                ..Self::default()
            };
        }
        self.graph = Some(graph);
    }

    fn graph(&self, theme: &Theme, graph: &AnimationGraph, state: &EditorAppState) -> Element {
        let shown = stack()
            .id(GRAPH)
            .tab_stop(false)
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .clip(true)
            .background(crate::ui::theme::CANVAS);
        let Some(view) = self.view else {
            return shown;
        };
        let selection = &state.session.selection;
        let is_selected = |ty: fn(Uuid) -> SelectionType, id| {
            let graph = self.graph.as_ref().map(AssetHandle::id);
            graph.is_some_and(|graph| selection.contains(ty(graph), id))
        };
        let edges = graph.edge_weights();
        let selected = edges
            .map(|edge| edge.id)
            .find(|id| is_selected(SelectionType::AnimationTransition, *id));
        let source = self.new_transition.and_then(|id| node_of(graph, id));
        let new = source
            .map(|source| graph[source].position)
            .zip(self.pointer);
        let lines = Transitions {
            selected,
            hovered: self.hovered_transition,
            new,
        };
        let states = graph.node_weights().map(|node| {
            let is_selected = is_selected(SelectionType::AnimationNode, node.id);
            state_box(theme, node, view, is_selected).id(state_id(node.id))
        });
        shown
            .child(transitions(theme, graph, view, lines))
            .children(states)
            .children(self.menu.as_ref().map(menu))
    }

    /// Opens the menus and carries out what the user picks in them.
    fn update_menu(
        &mut self,
        frame: &UiFrame,
        graph: &mut AnimationGraph,
        selection: &mut Selection,
        asset: Uuid,
    ) {
        if let (Some(menu), Some(view)) = (&self.menu, self.view) {
            let place = view.to_graph(self.area, menu.at);
            if frame.clicked(NEW_ANIMATION) {
                let motion = AnimationMotion::AnimationClip(Default::default());
                graph.add_node(new_state("Animation", motion, place));
            }
            if frame.clicked(NEW_BLEND_TREE) {
                let motion = AnimationMotion::BlendTree1D(Default::default());
                graph.add_node(new_state("Blend Tree", motion, place));
            }
            match menu.of {
                MenuOf::State(id) if frame.clicked(NEW_TRANSITION) => {
                    self.new_transition = Some(id);
                }
                MenuOf::State(id) | MenuOf::Transition(id) if frame.clicked(REMOVE) => {
                    self.remove(id, graph, selection, asset);
                }
                _ => {}
            }
        }
        if frame.close_requested(MENU) {
            self.menu = None;
        }

        let on_state = graph.node_weights().find_map(|node| {
            let at = frame.right_clicked(state_id(node.id))?;
            Some((at, MenuOf::State(node.id)))
        });
        let clicked = on_state.or_else(|| {
            let at = frame.right_clicked(GRAPH)?;
            let place = self.view?.to_graph(self.area, at);
            let transition = transition_at(graph, place);
            Some((at, transition.map_or(MenuOf::Graph, MenuOf::Transition)))
        });
        if let Some((at, of)) = clicked.filter(|_| !self.other_drag_ended) {
            self.menu = Some(OpenMenu { at, of });
        }
    }

    /// Removes the state or the transition `id`.
    fn remove(
        &mut self,
        id: Uuid,
        graph: &mut AnimationGraph,
        selection: &mut Selection,
        asset: Uuid,
    ) {
        if let Some(node) = node_of(graph, id) {
            graph.remove_node(node);
            self.new_transition = self.new_transition.filter(|source| *source != id);
        }
        graph.retain_edges(|graph, edge| graph[edge].id != id);
        // The transitions of a state go with it.
        if !has_selected(graph, selection, asset) {
            *selection = Selection::from_id(SelectionType::Asset, asset);
        }
    }

    /// Moves the state or the view that the user drags with the primary button.
    fn update_press(&mut self, frame: &UiFrame, graph: &mut AnimationGraph) {
        if !self.is_pressed(frame, graph) {
            return;
        }
        let (Some(pointer), Some(view)) = (frame.pointer, &mut self.view) else {
            return;
        };
        let mut states = graph.node_indices();
        let state = states.find(|node| frame.response(state_id(graph[*node].id)).pressed);
        let press = self.press.get_or_insert_with(|| Press::new(pointer));
        let moved = press.move_to(pointer);
        match state {
            Some(state) => {
                let position = &mut graph[state].position;
                *position = add(*position, moved.scaled(1.0 / view.zoom));
            }
            None => view.pan(moved),
        }
    }

    /// Whether the graph or a state in it holds the primary button.
    fn is_pressed(&self, frame: &UiFrame, graph: &AnimationGraph) -> bool {
        let mut states = graph.node_weights();
        frame.response(GRAPH).pressed
            || states.any(|node| frame.response(state_id(node.id)).pressed)
    }

    /// Acts on a click that ended no drag.
    fn update_click(
        &mut self,
        frame: &UiFrame,
        graph: &mut AnimationGraph,
        selection: &mut Selection,
        asset: Uuid,
    ) {
        let mut states = graph.node_indices();
        let clicked = states.find(|node| frame.clicked(state_id(graph[*node].id)));
        let source = self.new_transition.and_then(|id| node_of(graph, id));
        match (clicked, source) {
            (Some(target), Some(source)) => {
                if source != target {
                    graph.add_edge(source, target, new_transition());
                    self.new_transition = None;
                }
            }
            (Some(state), None) => {
                let ty = SelectionType::AnimationNode(asset);
                toggle(selection, ty, graph[state].id, asset);
            }
            (None, _) if frame.clicked(GRAPH) => {
                self.new_transition = None;
                if let Some(id) = self.hovered_transition {
                    toggle(
                        selection,
                        SelectionType::AnimationTransition(asset),
                        id,
                        asset,
                    );
                }
            }
            (None, _) => {}
        }
    }
}

/// Selects `id`, or its graph if it is selected already.
fn toggle(selection: &mut Selection, ty: SelectionType, id: Uuid, graph: Uuid) {
    *selection = if selection.contains(ty, id) {
        Selection::from_id(SelectionType::Asset, graph)
    } else {
        Selection::from_id(ty, id)
    };
}

/// Whether `graph` still has the state or transition of it that is selected, if one is.
fn has_selected(graph: &AnimationGraph, selection: &Selection, asset: Uuid) -> bool {
    if let Some(id) = selection.first(SelectionType::AnimationNode(asset)) {
        return graph.node_weights().any(|node| node.id == id);
    }
    let transition = selection.first(SelectionType::AnimationTransition(asset));
    transition.is_none_or(|id| graph.edge_weights().any(|edge| edge.id == id))
}

fn menu(open: &OpenMenu) -> Element {
    let remove = || MenuItem::new(REMOVE, "Remove");
    let items = match open.of {
        MenuOf::State(_) => vec![MenuItem::new(NEW_TRANSITION, "Make transition"), remove()],
        MenuOf::Transition(_) => vec![remove()],
        MenuOf::Graph => vec![
            MenuItem::new(NEW_ANIMATION, "New animation state"),
            MenuItem::new(NEW_BLEND_TREE, "New blend tree state"),
        ],
    };
    let menu = Menu::new(MENU).items(items).at(open.at).build();
    menu.enter(POPUP_MOTION).leave(POPUP_MOTION)
}

fn state_id(id: Uuid) -> String {
    format!("animator/state/{id}")
}

fn node_of(graph: &AnimationGraph, id: Uuid) -> Option<NodeIndex> {
    graph.node_indices().find(|node| graph[*node].id == id)
}

fn new_state(name: &str, motion: AnimationMotion, position: UiPoint) -> AnimationNode {
    AnimationNode {
        id: Uuid::new_v4(),
        name: name.to_owned(),
        motion,
        position,
    }
}

fn new_transition() -> AnimationTransition {
    AnimationTransition {
        id: Uuid::new_v4(),
        name: "Transition".to_owned(),
        duration: 0.5,
        offset: 0.0,
        has_exit_time: false,
        exit_time: 0.0,
        conditions: Vec::new(),
    }
}

/// The selected object in the scene the editor shows, whose animator has the values.
fn selected_object(state: &EditorAppState) -> Option<GameObject> {
    let id = state.session.selection.first(SelectionType::GameObject)?;
    state.session.game.scenes.simulation_scene().find(id)
}

/// The values the parameters have now in the animator of `object`, if it has one.
fn live_values(state: &EditorAppState, object: GameObject) -> Option<LiveValues> {
    let scene = state.session.game.scenes.simulation_scene();
    scene
        .read_component::<ComponentAnimator, _, _>(object, |animator| animator.parameters().clone())
}

#[cfg(test)]
mod tests;
