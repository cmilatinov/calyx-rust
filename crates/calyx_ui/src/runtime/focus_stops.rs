//! The elements focus can move to, those a scroll area hides included, and
//! which of them is nearest in a direction.

use super::{FrameContext, InteractionState, UiRuntime};
use crate::gamepad::GamepadDirection;
use crate::geometry::{UiPoint, UiRect};
use crate::layout::{hit_test_path, intersect_rects, takes_clicks, LayoutNode};
use crate::widgets::ElementId;

/// How far, in points, elements may lie over each other and still count as one
/// after the other, which leaves rounding out.
const OVERLAP_EPSILON: f32 = 0.5;
/// How many times farther an element counts for the distance it lies to the side
/// of the direction focus moves in.
const ASIDE_WEIGHT: f32 = 2.0;
/// How many points of its content a scroll area shows around the element focus
/// moves to, which leaves room for the focus ring.
const ROOM_AROUND_FOCUS: f32 = 4.0;

/// An element that can take focus.
pub(super) struct FocusStop<'a> {
    pub(super) node: &'a LayoutNode,
    /// The scroll areas it lies in, the outermost first.
    areas: Vec<&'a LayoutNode>,
}

/// The elements that take clicks in `root`, also once a scroll area they lie in
/// is scrolled to show them, in tree order.
pub(super) fn focus_stops(root: &LayoutNode) -> Vec<FocusStop<'_>> {
    let everywhere = UiRect {
        min: UiPoint::new(f32::NEG_INFINITY, f32::NEG_INFINITY),
        max: UiPoint::new(f32::INFINITY, f32::INFINITY),
    };
    let mut found = Vec::new();
    collect(root, root, everywhere, &[], &mut found);
    found
}

/// Adds the stops in `node`, which shows only inside `clip` wherever the scroll
/// areas it lies in are scrolled to.
fn collect<'a>(
    root: &'a LayoutNode,
    node: &'a LayoutNode,
    clip: UiRect,
    areas: &[&'a LayoutNode],
    found: &mut Vec<FocusStop<'a>>,
) {
    if takes_clicks(root, node) || is_scrolled_away(node, clip, areas) {
        found.push(FocusStop {
            node,
            areas: areas.to_vec(),
        });
    }
    let bounds = if node.style.clip {
        node.content_rect
    } else {
        node.rect
    };
    let Some(mut clip) = intersect_rects(clip, node.in_view(bounds)) else {
        return;
    };
    let mut areas = areas.to_vec();
    if node.scroll.is_some() {
        // What covers an area covers also what it would scroll to.
        let path = hit_test_path(root, clip.center()).unwrap_or_default();
        if !areas.is_empty() || node.id.as_ref().is_some_and(|id| path.contains(id)) {
            areas.push(node);
            clip.min.y = f32::NEG_INFINITY;
            clip.max.y = f32::INFINITY;
        }
    }
    for child in &node.children {
        collect(root, child, clip, &areas, found);
    }
}

/// Whether `node` would take clicks if one of `areas` did not hide its center.
fn is_scrolled_away(node: &LayoutNode, clip: UiRect, areas: &[&LayoutNode]) -> bool {
    let center = node.in_view(node.rect).center();
    node.could_take_clicks()
        && clip.contains(center)
        && areas.iter().any(|area| !shown_part(area).contains(center))
}

/// Where the content of the scroll area `area` shows, in points of the view.
fn shown_part(area: &LayoutNode) -> UiRect {
    area.in_view(area.content_rect)
}

/// The stop nearest to `from` in `direction`. Up and Down stay in the innermost
/// scroll area around `from` that has a stop that way.
pub(super) fn nearest<'s, 'a>(
    stops: &'s [FocusStop<'a>],
    from: &FocusStop<'a>,
    direction: GamepadDirection,
) -> Option<&'s FocusStop<'a>> {
    let vertical = is_vertical(direction);
    let innermost = if vertical { from.areas.len() } else { 0 };
    (0..=innermost).rev().find_map(|depth| {
        let shared = &from.areas[..depth];
        stops
            .iter()
            .filter(|stop| stop.node.tab_stop && !std::ptr::eq(stop.node, from.node))
            .filter(|stop| shares_areas(stop, shared))
            .filter_map(|stop| Some((stop, rank(from, stop, direction)?)))
            .min_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(stop, _)| stop)
    })
}

fn is_vertical(direction: GamepadDirection) -> bool {
    matches!(direction, GamepadDirection::Up | GamepadDirection::Down)
}

fn shares_areas(stop: &FocusStop, areas: &[&LayoutNode]) -> bool {
    let mut shared = areas.iter().zip(&stop.areas);
    stop.areas.len() >= areas.len() && shared.all(|(a, b)| std::ptr::eq(*a, *b))
}

/// Orders the stops in `direction`, the nearest first: whether `to` is around
/// `from`, how far it is, and how far their middles are apart to the side.
/// `None` when `to` is not that way, which for Left and Right also means that it
/// lies as far to the side as ahead or farther, such as in a distant line.
fn rank(from: &FocusStop, to: &FocusStop, direction: GamepadDirection) -> Option<(bool, f32, f32)> {
    // The start and the end of a rectangle in the direction, and across it.
    let spans = |rect: UiRect| {
        let (x, y) = ((rect.min.x, rect.max.x), (rect.min.y, rect.max.y));
        match direction {
            GamepadDirection::Up => ((-y.1, -y.0), x),
            GamepadDirection::Down => (y, x),
            GamepadDirection::Left => ((-x.1, -x.0), y),
            GamepadDirection::Right => (x, y),
        }
    };
    let gap = |a: (f32, f32), b: (f32, f32)| (b.0 - a.1).max(a.0 - b.1);
    let between_middles = |a: (f32, f32), b: (f32, f32)| (b.0 + b.1 - a.0 - a.1) * 0.5;

    let from_rect = from.node.in_view(from.node.rect);
    let (to_rect, scrolling) = to.seen_from(from);
    let ((from_along, from_across), (to_along, to_across)) = (spans(from_rect), spans(to_rect));
    let ahead = between_middles(from_along, to_along);
    let aside = gap(from_across, to_across);
    let contains = |outer: &FocusStop, inner: &FocusStop| {
        let id = inner.node.id.as_ref();
        id.is_some_and(|id| outer.node.find(id).is_some())
    };
    let vertical = is_vertical(direction);
    // Left and Right also go to what lies in the middle of `from`, which is in
    // no direction from it.
    let centered = !vertical && ahead >= -OVERLAP_EPSILON && contains(from, to);
    let distance = if to_along.0 - from_along.1 >= -OVERLAP_EPSILON {
        (to_along.0 - from_along.1).max(0.0)
    } else if gap(from_along, to_along) < 0.0
        && aside < 0.0
        && (ahead > OVERLAP_EPSILON || centered)
    {
        // One lies over or in the other.
        ahead.max(0.0)
    } else {
        return None;
    };
    if !vertical && aside > 0.0 && aside >= distance {
        return None;
    }
    Some((
        contains(to, from),
        distance + scrolling + aside.max(0.0) * ASIDE_WEIGHT,
        between_middles(from_across, to_across).abs(),
    ))
}

impl FocusStop<'_> {
    /// Where this stop is for one focused at `from`, and how far it has to be
    /// scrolled to show. A scroll area `from` is not in has what it hides at
    /// its edge.
    fn seen_from(&self, from: &FocusStop) -> (UiRect, f32) {
        let mut rect = self.node.in_view(self.node.rect);
        let mut scrolling = 0.0;
        for area in self.areas.iter().rev() {
            if from.areas.iter().any(|around| std::ptr::eq(*around, *area)) {
                break;
            }
            let shown = shown_part(area);
            let above = (shown.min.y - rect.min.y).max(0.0);
            let below = (rect.max.y - shown.max.y).max(0.0);
            scrolling += above + below;
            rect.min.y = rect.min.y.clamp(shown.min.y, shown.max.y);
            rect.max.y = rect.max.y.clamp(shown.min.y, shown.max.y);
        }
        (rect, scrolling)
    }
}

impl UiRuntime {
    /// Whether the focused text field, which takes no clicks any more, is hidden by a
    /// scroll area or was in a row of a list that is still there. The list need not
    /// build a row out of view.
    pub(super) fn field_went_out_of_view(&self, frame: &FrameContext) -> bool {
        if self.state.text_edit.is_none() {
            return false;
        }
        let list = self.text_list.as_ref();
        let focused = self.state.focused.as_ref();
        list.is_some_and(|id| frame.top.find(id).is_some())
            || focus_stops(frame.top)
                .iter()
                .any(|stop| stop.node.id.as_ref() == focused)
    }

    /// Takes focus from a text field that the frame scrolled out of view since
    /// `before`, and reports its text.
    pub(super) fn leave_scrolled_field(
        &mut self,
        before: &InteractionState,
        frame: &mut FrameContext,
    ) {
        let scrolled = self.state.scroll_positions != before.scroll_positions;
        if self.state.text_edit.is_none() || !scrolled {
            return;
        }
        let stops = focus_stops(frame.top);
        let focused = self.state.focused.as_ref();
        let Some(field) = stops.iter().find(|stop| stop.node.id.as_ref() == focused) else {
            return;
        };
        let mut center = field.node.in_view(field.node.rect).center();
        let hidden = field.areas.iter().rev().any(|area| {
            // The position of an area that follows its end or lost content says where
            // it was last scrolled to, and not where it is.
            let id = area.id.as_ref();
            let position = id.and_then(|id| self.state.scroll_positions.get(id));
            let old = id.and_then(|id| before.scroll_positions.get(id));
            let position = position.filter(|position| Some(*position) != old);
            if let Some((scroll, position)) = area.scroll.as_ref().zip(position) {
                center.y -= (position.offset - scroll.offset) * area.scale;
            }
            !shown_part(area).contains(center)
        });
        if hidden {
            self.release_focus(frame);
        }
    }

    /// Scrolls the areas around `stop` as far as it takes to show it. Of an
    /// element taller than the area, that is its middle.
    pub(super) fn scroll_to_stop(&mut self, stop: &FocusStop) {
        let mut rect = stop.node.in_view(stop.node.rect);
        rect.min.y -= ROOM_AROUND_FOCUS;
        rect.max.y += ROOM_AROUND_FOCUS;
        for area in stop.areas.iter().rev() {
            let (Some(id), Some(scroll)) = (&area.id, &area.scroll) else {
                continue;
            };
            let shown = shown_part(area);
            let distance = if rect.height() > shown.height() {
                rect.center().y - shown.center().y
            } else {
                (rect.min.y - shown.min.y).min(0.0) + (rect.max.y - shown.max.y).max(0.0)
            };
            if distance == 0.0 {
                continue;
            }
            let position = scroll.scrolled_to(scroll.offset + distance / area.scale);
            let moved = (position.offset - scroll.offset) * area.scale;
            rect.min.y -= moved;
            rect.max.y -= moved;
            self.state
                .scroll_positions
                .insert(ElementId::clone(id), position);
        }
    }
}
