//! The edits the keyboard makes to the focused text field, and the copy of its
//! value they change.

use super::{FrameContext, UiRuntime};
use crate::ui::events::UiKeyboardEvent;
use crate::ui::text_field::{TextEditState, TextFieldWidget};
use crate::ui::widgets::ElementId;

impl UiRuntime {
    /// Edits the value the focused element was built with, when it is a text
    /// field.
    pub(super) fn start_text_edit(&mut self, frame: &FrameContext) {
        let focused = self.state.focused.as_ref();
        self.state.text_edit = focused
            .and_then(|id| frame.text_field(id))
            .map(|field| TextEditState::new(&field.value));
    }

    /// Starts a text field that was submitted and kept focus over from the
    /// value the game builds it with.
    pub(super) fn restart_submitted_text(&mut self, frame: &FrameContext) {
        if std::mem::take(&mut self.state.restart_text_edit) {
            self.start_text_edit(frame);
        }
    }

    /// Reports the focused text field's value.
    pub(super) fn report_text(&self, frame: &mut FrameContext) {
        if let (Some(id), Some(edit)) = (&self.state.focused, &self.state.text_edit) {
            frame.response(id).text = Some(edit.value.clone());
        }
    }

    /// Applies `event` to the focused text field, and returns whether that
    /// submitted it or released its focus.
    pub(super) fn edit_text(&mut self, event: &UiKeyboardEvent, frame: &mut FrameContext) -> bool {
        let (Some(id), Some(edit)) = (&self.state.focused, &mut self.state.text_edit) else {
            return false;
        };
        let field = frame.text_field(id);
        let outcome = edit.apply(
            std::slice::from_ref(event),
            field.and_then(|field| field.max_chars),
        );
        let response = frame.response(id);
        response.changed |= outcome.changed;
        response.submitted |= outcome.submitted;
        if outcome.submitted && field.is_some_and(|field| field.keep_focus_on_submit) {
            self.state.restart_text_edit = true;
        } else if outcome.ended {
            self.release_focus(frame);
        }
        outcome.ended
    }
}

impl<'a> FrameContext<'a> {
    fn text_field(&self, id: &ElementId) -> Option<&'a TextFieldWidget> {
        let node = self.layout.find(id)?;
        self.arena.widget(node.widget).text_field()
    }
}

#[cfg(test)]
mod tests;
