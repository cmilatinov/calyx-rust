//! The edits the keyboard makes to the focused text field, the copy of its
//! value they change, and what the pointer selects in it.

use super::{FrameContext, UiRuntime};
use crate::events::{UiInput, UiKeyboardEvent};
use crate::layout::LayoutNode;
use crate::text_field::{TextEditState, TextFieldWidget};
use crate::text_measurer::MeasuredLine;
use crate::widgets::ElementId;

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
        if outcome.copied.is_some() {
            frame.copied_text = outcome.copied;
        }
        if outcome.submitted && field.is_some_and(|field| field.keep_focus_on_submit) {
            self.state.restart_text_edit = true;
        } else if outcome.ended {
            self.release_focus(frame);
        }
        outcome.ended
    }

    /// Selects up to the pointer while it drags from a press on the focused
    /// text field. Runs before the frame's release lets go of the field, so
    /// the movement that came with the release counts.
    pub(super) fn drag_selection(&mut self, input: &UiInput, frame: &FrameContext) {
        let held = self.state.captured.is_some() && self.state.captured == self.state.focused;
        if !held || !self.pointer_moved(input) {
            return;
        }
        if let Some(caret) = self.caret_under_pointer(input, frame) {
            if let Some(edit) = &mut self.state.text_edit {
                edit.caret = caret;
            }
        }
    }

    /// Puts the caret where a press on the focused text field landed, and
    /// selects the word a double-click ended on. `path` leads to the element
    /// under the pointer.
    pub(super) fn click_text(&mut self, input: &UiInput, path: &[ElementId], frame: &FrameContext) {
        let pressed = self.starts_press(input);
        let on_field = path.last().is_some() && path.last() == self.state.focused.as_ref();
        if !on_field || !(pressed || input.double_clicked) {
            return;
        }
        let caret = self.caret_under_pointer(input, frame);
        if let (Some(caret), Some(edit)) = (caret, &mut self.state.text_edit) {
            if pressed {
                edit.place_caret(caret);
            } else {
                edit.select_word(caret);
            }
        }
    }

    /// Scrolls the focused text field's text as far as its caret needs.
    pub(super) fn scroll_to_caret(&mut self, frame: &FrameContext) {
        if let Some((node, line)) = self.edited_line(frame) {
            if let Some(edit) = &mut self.state.text_edit {
                let width = node.in_view(node.content_rect).width();
                let scroll = line.scroll_to(edit.caret, edit.scroll * node.scale, width);
                edit.scroll = scroll / node.scale;
            }
        }
    }

    fn caret_under_pointer(&self, input: &UiInput, frame: &FrameContext) -> Option<usize> {
        let (node, line) = self.edited_line(frame)?;
        let scroll = self.state.text_edit.as_ref()?.scroll;
        let left = node.in_view(node.content_rect).min.x - scroll * node.scale;
        let x = input.pointer_position?.x - left;
        Some(line.index_at(x))
    }

    /// The focused text field's node, and its text as it is painted, in points
    /// of the view.
    fn edited_line<'a>(
        &self,
        frame: &FrameContext<'a>,
    ) -> Option<(&'a LayoutNode, Box<dyn MeasuredLine>)> {
        let (id, edit) = (self.state.focused.as_ref()?, self.state.text_edit.as_ref()?);
        let node = frame.layout.find(id)?;
        let size = node.style.font_size * node.scale;
        let line = frame.ui.text_line(node.style.font, size, &edit.value)?;
        Some((node, line))
    }
}

impl<'a> FrameContext<'a> {
    fn text_field(&self, id: &ElementId) -> Option<&'a TextFieldWidget> {
        self.root.find(id)?.widget.text_field()
    }
}

#[cfg(test)]
mod tests;
