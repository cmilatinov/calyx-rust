//! How the graph of an animator is drawn: where its states and transitions lie in the panel.

use calyx_engine::assets::animation_graph::{AnimationGraph, AnimationNode};
use calyx_engine::ui::{
    custom_paint, row, text, AlignItems, Anchor, Border, CornerRadius, EdgeInsets, Element,
    JustifyContent, PaintCommand, Theme, UiColor, UiCursor, UiLength, UiPoint, UiRect,
};
use std::collections::BTreeMap;
use uuid::Uuid;

/// How high a state is, and how wide at least, at full size.
const STATE_HEIGHT: f32 = 36.0;
const STATE_WIDTH: f32 = 120.0;
/// Between the transitions that join the same two states.
const TRANSITION_GAP: f32 = 16.0;
/// How far beside a transition the pointer is still on it.
const TRANSITION_REACH: f32 = TRANSITION_GAP / 2.0;
const LINE_WIDTH: f32 = 1.5;
const LIT_LINE_WIDTH: f32 = 3.0;
const ARROW: f32 = 8.0;
const LIT_ARROW: f32 = 14.0;
/// The room around the states when the view shows all of them.
const FIT_MARGIN: f32 = 40.0;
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
}

impl TransitionLine {
    fn is_near(&self, place: UiPoint) -> bool {
        let (along, to_place) = (sub(self.to, self.from), sub(place, self.from));
        let length = length(along);
        if length == 0.0 {
            return false;
        }
        let forward = (to_place.x * along.x + to_place.y * along.y) / length;
        let aside = (to_place.y * along.x - to_place.x * along.y) / length;
        (0.0..=length).contains(&forward) && aside.abs() <= TRANSITION_REACH
    }
}

/// The lines of all transitions. Those that join the same two states lie side by side.
pub fn transition_lines(graph: &AnimationGraph) -> Vec<TransitionLine> {
    let mut joined: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for edge in graph.edge_indices() {
        if let Some((source, target)) = graph.edge_endpoints(edge) {
            let states = (source.min(target), source.max(target));
            joined.entry(states).or_default().push((edge, source));
        }
    }
    let mut lines = Vec::new();
    for ((first, second), edges) in joined {
        let ends = (graph[first].position, graph[second].position);
        let along = sub(ends.1, ends.0);
        let scale = TRANSITION_GAP / length(along).max(f32::EPSILON);
        let aside = UiPoint::new(-along.y * scale, along.x * scale);
        let middle = (edges.len() - 1) as f32 / 2.0;
        for (index, (edge, source)) in edges.into_iter().enumerate() {
            let offset = aside.scaled(index as f32 - middle);
            let (start, end) = (add(ends.0, offset), add(ends.1, offset));
            let (from, to) = if source == first {
                (start, end)
            } else {
                (end, start)
            };
            let id = graph[edge].id;
            lines.push(TransitionLine { id, from, to });
        }
    }
    lines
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
            commands.extend(arrow(ends, color, is_lit(line)));
        }
        if let Some((from, pointer)) = shown.new {
            let from = view.to_panel(area, from);
            commands.extend(arrow([from, pointer], colors.primary.color, true));
        }
        commands
    };
    custom_paint(paint)
        .width(UiLength::Fill)
        .height(UiLength::Fill)
}

/// A line with the head of an arrow at its middle, as the states cover the ends.
fn arrow([from, to]: [UiPoint; 2], color: UiColor, is_lit: bool) -> [PaintCommand; 2] {
    let (width, head) = if is_lit {
        (LIT_LINE_WIDTH, LIT_ARROW)
    } else {
        (LINE_WIDTH, ARROW)
    };
    let along = sub(to, from);
    let forward = along.scaled(head / length(along).max(f32::EPSILON));
    let aside = UiPoint::new(-forward.y / 2.0, forward.x / 2.0);
    let middle = add(from, along.scaled(0.5));
    let (tip, back) = (
        add(middle, forward.scaled(0.5)),
        sub(middle, forward.scaled(0.5)),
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
