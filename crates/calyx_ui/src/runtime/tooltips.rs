//! How long the pointer has rested on an element with a tooltip.

use super::{FrameContext, InteractionState, UiRuntime};
use crate::events::UiInput;
use crate::layout::tooltip_under;
use crate::widgets::ElementId;

/// How many seconds the pointer is over an element before its tooltip shows.
const TOOLTIP_DELAY: f32 = 0.4;

impl InteractionState {
    pub(crate) fn shows_tooltip(&self, id: &ElementId) -> bool {
        let focused = self.focus_visible && self.focused.as_ref() == Some(id);
        focused || self.hovered_tooltip() == Some(id)
    }

    /// The element whose tooltip shows because the pointer rested on it.
    pub(super) fn hovered_tooltip(&self) -> Option<&ElementId> {
        let hovered = self.tooltip_hover.as_ref();
        let rested = hovered.filter(|(_, time)| *time >= TOOLTIP_DELAY);
        rested.map(|(id, _)| id)
    }
}

impl UiRuntime {
    /// Counts the time the pointer is over the same element with a tooltip.
    pub(super) fn update_tooltip(&mut self, input: &UiInput, frame: &FrameContext) {
        let point = input.pointer_position;
        let under = point.zip(frame.under_pointer);
        let under = under.and_then(|(point, layer)| tooltip_under(layer, point));
        self.state.tooltip_hover = under.map(|id| {
            let before = self.state.tooltip_hover.as_ref();
            let time = before.filter(|(over, _)| over == id);
            let time = time.map_or(0.0, |(_, time)| time + input.delta_time.max(0.0));
            (id.clone(), time)
        });
    }
}

#[cfg(test)]
mod tests;
