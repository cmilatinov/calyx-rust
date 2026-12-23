//! The wheel and the scrollbars. What a scroll area shows, and its tests, are
//! in [`scroll_area`](crate::ui::scroll_area).

use super::{InteractionState, UiRuntime};
use crate::ui::events::UiInput;
use crate::ui::geometry::UiPoint;
use crate::ui::layout::LayoutNode;
use crate::ui::scroll_area::{ScrollDrag, ScrollLayout, ScrollPosition};
use crate::ui::widgets::ElementId;

impl InteractionState {
    pub(in crate::ui) fn scroll_position(&self, id: &ElementId) -> Option<ScrollPosition> {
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
            .collect();
        if !input.pointer_down {
            self.state.scroll_drag = None;
        } else if let (true, Some(point)) = (self.starts_press(input), input.pointer_position) {
            self.state.scroll_drag = under.iter().find_map(|(id, area)| area.grab(id, point));
            if let Some(drag) = &self.state.scroll_drag {
                self.state.captured = Some(drag.id.clone());
            }
        }
        if let Some(drag) = self.state.scroll_drag.clone() {
            self.drag_scroll_bar(&drag, input.pointer_position, layout);
            self.state.lit_scroll_bar = Some(drag.id);
            return true;
        }
        let on_bar = |area: &ScrollLayout| {
            let point = input.pointer_position;
            area.track()
                .zip(point)
                .is_some_and(|(track, point)| track.contains(point))
        };
        self.state.lit_scroll_bar = under
            .iter()
            .find(|(_, area)| on_bar(area))
            .map(|(id, _)| (*id).clone());
        let scrolls = under.iter().find(|(_, area)| area.max_offset() > 0.0);
        if let Some((id, area)) = scrolls.filter(|_| input.scroll != 0.0) {
            let position = area.scrolled_to(area.offset - input.scroll);
            self.state.scroll_positions.insert((*id).clone(), position);
        }
        !under.is_empty()
    }

    fn drag_scroll_bar(&mut self, drag: &ScrollDrag, point: Option<UiPoint>, layout: &LayoutNode) {
        let position = scroll_at(layout, &drag.id)
            .zip(point)
            .and_then(|(area, point)| area.dragged_to(drag, point));
        if let Some(position) = position {
            self.state
                .scroll_positions
                .insert(drag.id.clone(), position);
        }
    }
}

fn scroll_at<'a>(layout: &'a LayoutNode, id: &ElementId) -> Option<&'a ScrollLayout> {
    layout.find(id)?.scroll.as_ref()
}
