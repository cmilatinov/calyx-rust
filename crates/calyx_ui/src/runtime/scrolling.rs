//! The wheel and the scrollbars. What a scroll area shows, and its tests, are
//! in [`scroll_area`](crate::scroll_area).

use super::{InteractionState, UiRuntime};
use crate::events::UiInput;
use crate::geometry::UiPoint;
use crate::layout::LayoutNode;
use crate::scroll_area::{ScrollDrag, ScrollLayout, ScrollPosition};
use crate::widgets::ElementId;

/// How close to the top or the bottom of an area, in points, a dragged element
/// scrolls it.
const EDGE: f32 = 24.0;
/// How many points a second it scrolls right at the edge.
const EDGE_SPEED: f32 = 600.0;

impl InteractionState {
    pub(crate) fn scroll_position(&self, id: &ElementId) -> Option<ScrollPosition> {
        self.scroll_positions.get(id).copied()
    }
}

impl UiRuntime {
    /// Scrolls with the wheel the innermost area under the pointer that has
    /// something to scroll to, or follows the bar the pointer holds. A press
    /// on a bar leaves focus where it is. Returns whether the wheel is the
    /// HUD's.
    pub(super) fn update_scroll(
        &mut self,
        input: &UiInput,
        path: &[ElementId],
        layout: &LayoutNode,
    ) -> bool {
        self.state
            .scroll_positions
            .retain(|id, _| scroll_at(layout, id).is_some());
        let under: Vec<_> = path
            .iter()
            .rev()
            .filter_map(|id| Some((id, scroll_at(layout, id)?)))
            .map(|(id, (area, scale))| (id, area, scale))
            .collect();
        // Where the pointer is in the units of an area.
        let point_in = |scale: f32| {
            input
                .pointer_position
                .map(|point| point.scaled(1.0 / scale))
        };
        if !input.pointer_down {
            self.state.scroll_drag = None;
        } else if self.starts_press(input) {
            self.state.scroll_drag = under
                .iter()
                .find_map(|(id, area, scale)| area.grab(id, point_in(*scale)?));
            if let Some(drag) = &self.state.scroll_drag {
                self.state.captured = Some(drag.id.clone());
            }
        }
        if let Some(drag) = self.state.scroll_drag.clone() {
            self.drag_scroll_bar(&drag, input.pointer_position, layout);
            self.state.lit_scroll_bar = Some(drag.id);
            return true;
        }
        let on_bar = |area: &ScrollLayout, scale: f32| {
            area.track()
                .zip(point_in(scale))
                .is_some_and(|(track, point)| track.contains(point))
        };
        self.state.lit_scroll_bar = under
            .iter()
            .find(|(_, area, scale)| on_bar(area, *scale))
            .map(|(id, ..)| (*id).clone());
        let scrolls = under.iter().find(|(_, area, _)| area.max_offset() > 0.0);
        if let Some((id, area, scale)) = scrolls.filter(|_| input.scroll != 0.0) {
            let position = area.scrolled_to(area.offset - input.scroll / scale);
            self.state.scroll_positions.insert((*id).clone(), position);
        }
        !under.is_empty()
    }

    /// Scrolls the innermost area on `path` that has something to scroll to while the
    /// player drags an element near its top or bottom edge. `point` is the pointer.
    pub(super) fn scroll_at_edge(
        &mut self,
        point: UiPoint,
        path: &[ElementId],
        layout: &LayoutNode,
        delta_time: f32,
    ) {
        let areas = path.iter().rev();
        let mut areas = areas.filter_map(|id| Some((id, scroll_at(layout, id)?)));
        let area = areas.find(|(_, (area, _))| area.max_offset() > 0.0);
        let Some((id, (area, scale))) = area else {
            return;
        };
        let view = area.view.scaled(scale);
        let edge = EDGE.min(view.height() * 0.25);
        // How far the pointer is into each edge, from 0 to 1.
        let into = |distance: f32| (1.0 - distance / edge).clamp(0.0, 1.0);
        let speed = into(view.max.y - point.y) - into(point.y - view.min.y);
        if speed != 0.0 {
            let distance = speed * EDGE_SPEED * delta_time.max(0.0) / scale;
            let position = area.scrolled_to(area.offset + distance);
            self.state.scroll_positions.insert(id.clone(), position);
        }
    }

    fn drag_scroll_bar(&mut self, drag: &ScrollDrag, point: Option<UiPoint>, layout: &LayoutNode) {
        let position = scroll_at(layout, &drag.id)
            .zip(point)
            .and_then(|((area, scale), point)| area.dragged_to(drag, point.scaled(1.0 / scale)));
        if let Some(position) = position {
            self.state
                .scroll_positions
                .insert(drag.id.clone(), position);
        }
    }
}

/// The scroll area `id`, and how many points one of its units takes.
pub(super) fn scroll_at<'a>(
    layout: &'a LayoutNode,
    id: &ElementId,
) -> Option<(&'a ScrollLayout, f32)> {
    let node = layout.find(id)?;
    Some((node.scroll.as_ref()?, node.scale))
}
