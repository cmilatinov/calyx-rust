//! How the graph of an animator is drawn: where its states and transitions lie in the panel.

use calyx_engine::assets::animation_graph::{AnimationGraph, AnimationNode};
use calyx_engine::ui::{
    custom_paint, row, text, AlignItems, Anchor, Border, CornerRadius, EdgeInsets, Element,
    JustifyContent, PaintCommand, Theme, UiColor, UiCursor, UiLength, UiPoint, UiRect,
};
use uuid::Uuid;

use crate::ui::theme::graph::{
    ARROW, FIT_MARGIN, LINE_WIDTH, LIT_ARROW, LIT_LINE_WIDTH, STATE_HEIGHT, STATE_WIDTH,
    TRANSITION_GAP, TRANSITION_REACH,
};

const MIN_ZOOM: f32 = 0.1;

/// The part of the graph that the panel shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphView {
    /// The place in the graph in the middle of the panel.
    pub center: UiPoint,
    /// How large a unit of the graph is in points. It is 1 at most.
    pub zoom: f32,
}

impl GraphView {
    /// The view on all states of `graph` in `area`.
    pub fn of_all(graph: &AnimationGraph, area: UiRect) -> Self {
        let places = || graph.node_weights().map(|node| node.position);
        let Some(first) = places().next() else {
            return Self {
                center: UiPoint::ZERO,
                zoom: 1.0,
            };
        };
        let (min, max) = places().fold((first, first), |(min, max), place| {
            (
                UiPoint::new(min.x.min(place.x), min.y.min(place.y)),
                UiPoint::new(max.x.max(place.x), max.y.max(place.y)),
            )
        });
        let width = max.x - min.x + STATE_WIDTH + 2.0 * FIT_MARGIN;
        let height = max.y - min.y + STATE_HEIGHT + 2.0 * FIT_MARGIN;
        let zoom = (area.width() / width).min(area.height() / height);
        Self {
            center: UiPoint::new((min.x + max.x) / 2.0, (min.y + max.y) / 2.0),
            zoom: zoom.clamp(MIN_ZOOM, 1.0),
        }
    }

    /// The place in `area` of the `place` in the graph.
    pub fn to_panel(self, area: UiRect, place: UiPoint) -> UiPoint {
        add(area.center(), sub(place, self.center).scaled(self.zoom))
    }

    /// The place in the graph of the `place` in `area`.
    pub fn to_graph(self, area: UiRect, place: UiPoint) -> UiPoint {
        let from_center = sub(place, area.center()).scaled(1.0 / self.zoom);
        add(self.center, from_center)
    }

    /// Moves the graph by `delta` points.
    pub fn pan(&mut self, delta: UiPoint) {
        self.center = sub(self.center, delta.scaled(1.0 / self.zoom));
    }

    /// Makes the graph `factor` times as large. What is at `fixed` stays there.
    pub fn zoom_at(&mut self, area: UiRect, fixed: UiPoint, factor: f32) {
        let before = self.to_graph(area, fixed);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, 1.0);
        let after = self.to_graph(area, fixed);
        self.center = add(self.center, sub(before, after));
    }
}

/// A transition as a line in the graph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransitionLine {
    pub id: Uuid,
    pub from: UiPoint,
    pub to: UiPoint,
    /// Where the head of its arrow is.
    pub head: UiPoint,
}

impl TransitionLine {
    fn is_near(&self, place: UiPoint) -> bool {
        let (forward, aside) = self.place_beside(place);
        let length = length(sub(self.to, self.from));
        length > 0.0 && (0.0..=length).contains(&forward) && aside.abs() <= TRANSITION_REACH
    }

    /// How far along the line `place` is, and how far aside of it.
    fn place_beside(&self, place: UiPoint) -> (f32, f32) {
        let (along, to_place) = (sub(self.to, self.from), sub(place, self.from));
        let length = length(along).max(f32::EPSILON);
        (
            (to_place.x * along.x + to_place.y * along.y) / length,
            (to_place.y * along.x - to_place.x * along.y) / length,
        )
    }

    /// Whether a part of the line lies on `other`, so that only one of them could be seen
    /// there.
    fn lies_on(&self, other: &Self) -> bool {
        let length_of = |line: &Self| length(sub(line.to, line.from));
        let (long, short) = if length_of(self) >= length_of(other) {
            (self, other)
        } else {
            (other, self)
        };
        let [a, b] = [short.from, short.to].map(|end| long.place_beside(end));
        let is_beside = a.1.abs() > TRANSITION_REACH || b.1.abs() > TRANSITION_REACH;
        // The lines from a state to its neighbors on both sides only touch there.
        let shared = a.0.max(b.0).min(length_of(long)) - a.0.min(b.0).max(0.0);
        !is_beside && shared > TRANSITION_REACH
    }

    fn moved(self, by: UiPoint) -> Self {
        Self {
            from: add(self.from, by),
            to: add(self.to, by),
            head: add(self.head, by),
            ..self
        }
    }
}

/// The lines of all transitions. Those that would lie on each other lie side by side.
pub fn transition_lines(graph: &AnimationGraph) -> Vec<TransitionLine> {
    // Each group of lines that lie on each other, also by way of a third one.
    let mut groups: Vec<Vec<TransitionLine>> = Vec::new();
    for edge in graph.edge_indices() {
        let Some((source, target)) = graph.edge_endpoints(edge) else {
            continue;
        };
        let (from, to) = (graph[source].position, graph[target].position);
        let line = TransitionLine {
            id: graph[edge].id,
            from,
            to,
            head: head_place(graph, from, to),
        };
        let is_on = |group: &mut Vec<TransitionLine>| group.iter().any(|it| it.lies_on(&line));
        let mut group: Vec<_> = groups.extract_if(.., is_on).flatten().collect();
        group.push(line);
        groups.push(group);
    }
    groups.into_iter().flat_map(side_by_side).collect()
}

/// The lines of `group` moved aside, each into the first lane where none lies on it.
fn side_by_side(group: Vec<TransitionLine>) -> Vec<TransitionLine> {
    let along = sub(group[0].to, group[0].from);
    let scale = TRANSITION_GAP / length(along).max(f32::EPSILON);
    let aside = UiPoint::new(-along.y * scale, along.x * scale);
    let mut lanes: Vec<Vec<TransitionLine>> = Vec::new();
    for line in group {
        let is_free = |lane: &&mut Vec<TransitionLine>| !lane.iter().any(|it| it.lies_on(&line));
        match lanes.iter_mut().find(is_free) {
            Some(lane) => lane.push(line),
            None => lanes.push(vec![line]),
        }
    }
    let middle = (lanes.len() - 1) as f32 / 2.0;
    let lanes = lanes.into_iter().enumerate();
    lanes
        .flat_map(|(index, lane)| {
            let offset = aside.scaled(index as f32 - middle);
            lane.into_iter().map(move |line| line.moved(offset))
        })
        .collect()
}

/// Where the head of the arrow between two states is: at its middle, or nearer to an end
/// where another state covers that.
fn head_place(graph: &AnimationGraph, from: UiPoint, to: UiPoint) -> UiPoint {
    let place = |part: f32| add(from, sub(to, from).scaled(part));
    let is_covered = |place: UiPoint| {
        graph.node_weights().any(|node| {
            let from_state = sub(place, node.position);
            from_state.x.abs() < STATE_WIDTH / 2.0 && from_state.y.abs() < STATE_HEIGHT / 2.0
        })
    };
    let mut places = [0.5, 0.25, 0.75].map(place).into_iter();
    places
        .find(|place| !is_covered(*place))
        .unwrap_or(place(0.5))
}

/// The transition at the `place` in the graph.
pub fn transition_at(graph: &AnimationGraph, place: UiPoint) -> Option<Uuid> {
    let mut lines = transition_lines(graph).into_iter();
    Some(lines.find(|line| line.is_near(place))?.id)
}

/// What to draw of the transitions besides the graph itself.
pub struct Transitions {
    pub selected: Option<Uuid>,
    pub hovered: Option<Uuid>,
    /// The state that a new transition starts from, and the pointer, which it follows.
    pub new: Option<(UiPoint, UiPoint)>,
}

/// The lines of the transitions, which lie under the states.
pub fn transitions(
    theme: &Theme,
    graph: &AnimationGraph,
    view: GraphView,
    shown: Transitions,
) -> Element {
    let is_lit =
        move |line: &TransitionLine| [shown.selected, shown.hovered].contains(&Some(line.id));
    let mut lines = transition_lines(graph);
    // Lines can lie on each other. The lit ones are on top.
    lines.sort_by_key(is_lit);
    let colors = theme.colors;
    let paint = move |area: UiRect| {
        let mut commands = Vec::new();
        for line in &lines {
            let color = if shown.selected == Some(line.id) {
                colors.primary.color
            } else if shown.hovered == Some(line.id) {
                colors.surface.on
            } else {
                colors.muted.on
            };
            let ends = [line.from, line.to].map(|end| view.to_panel(area, end));
            let head = view.to_panel(area, line.head);
            commands.extend(arrow(ends, head, color, is_lit(line)));
        }
        if let Some((from, pointer)) = shown.new {
            let from = view.to_panel(area, from);
            let middle = add(from, sub(pointer, from).scaled(0.5));
            commands.extend(arrow([from, pointer], middle, colors.primary.color, true));
        }
        commands
    };
    custom_paint(paint)
        .width(UiLength::Fill)
        .height(UiLength::Fill)
}

/// A line with the head of an arrow at `place` on it, as the states cover the ends.
fn arrow(
    [from, to]: [UiPoint; 2],
    place: UiPoint,
    color: UiColor,
    is_lit: bool,
) -> [PaintCommand; 2] {
    let (width, head) = if is_lit {
        (LIT_LINE_WIDTH, LIT_ARROW)
    } else {
        (LINE_WIDTH, ARROW)
    };
    let along = sub(to, from);
    let forward = along.scaled(head / length(along).max(f32::EPSILON));
    let aside = UiPoint::new(-forward.y / 2.0, forward.x / 2.0);
    let (tip, back) = (
        add(place, forward.scaled(0.5)),
        sub(place, forward.scaled(0.5)),
    );
    [
        PaintCommand::Line {
            start: from,
            end: to,
            color,
            width,
        },
        PaintCommand::FillPolygon {
            points: vec![tip, add(back, aside), sub(back, aside)],
            color,
        },
    ]
}

/// The box of the state `node`, for a stack that shows `view`.
pub fn state_box(
    theme: &Theme,
    node: &AnimationNode,
    view: GraphView,
    is_selected: bool,
) -> Element {
    let zoom = view.zoom;
    let mut look = theme.buttons.secondary;
    look.selected = theme.list_row.selected;
    let edge = if is_selected {
        theme.colors.primary.color
    } else {
        theme.tooltip.border
    };
    row()
        .cursor(UiCursor::Hand)
        .anchor(Anchor::Center)
        .offset(sub(node.position, view.center).scaled(zoom))
        .min_width(UiLength::Px(STATE_WIDTH * zoom))
        .height(UiLength::Px(STATE_HEIGHT * zoom))
        .padding(EdgeInsets::symmetric(theme.spacing.lg * zoom, 0.0))
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::Center)
        .look(look)
        .selected(is_selected)
        .border(Border::solid(edge, theme.borders.thin))
        .radius(CornerRadius::all(theme.corners.md * zoom))
        .tab_stop(false)
        .child(text(&node.name).font_size(theme.text.body.size * zoom))
}

pub fn add(a: UiPoint, b: UiPoint) -> UiPoint {
    UiPoint::new(a.x + b.x, a.y + b.y)
}

pub fn sub(a: UiPoint, b: UiPoint) -> UiPoint {
    UiPoint::new(a.x - b.x, a.y - b.y)
}

pub fn length(vector: UiPoint) -> f32 {
    vector.x.hypot(vector.y)
}
