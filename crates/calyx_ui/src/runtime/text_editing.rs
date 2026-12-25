//! The edits the keyboard makes to the focused text field, the copy of its
//! value they change, and what the pointer selects in it.

use super::scrolling::scroll_at;
use super::{FrameContext, UiRuntime};
use crate::events::{UiInput, UiKey, UiKeyboardEvent};
use crate::geometry::UiRect;
use crate::number_field::NumberFieldWidget;
use crate::text_field::{TextEditState, TextFieldWidget};
use crate::text_measurer::MeasuredLine;
use crate::widgets::{ElementId, UiWidget};

/// How many edits of the focused text field can be undone.
const UNDO_STEPS: usize = 100;

/// What Undo and Redo go back and forth between while a text field is focused.
#[derive(Clone, Debug, Default)]
pub(super) struct TextHistory {
    /// The field before each edit, the last edit last.
    undo: Vec<TextEditState>,
    /// The field before each Undo, the last one last.
    redo: Vec<TextEditState>,
    /// The kind of the last edit, and where it left the caret. The same kind of
    /// edit in that place is part of the same step.
    last: Option<(EditKind, usize)>,
}

/// The edits that count as one step while they follow each other.
#[derive(Clone, Copy, Debug, PartialEq)]
enum EditKind {
    /// Typing the letters of a word, or the spaces after it.
    Typing,
    Backspace,
    Delete,
}

impl EditKind {
    fn of(event: &UiKeyboardEvent) -> Option<Self> {
        match event {
            // Longer text is pasted.
            UiKeyboardEvent::Text(text) if text.chars().nth(1).is_none() => Some(Self::Typing),
            UiKeyboardEvent::Key(UiKey::Backspace) => Some(Self::Backspace),
            UiKeyboardEvent::Key(UiKey::Delete) => Some(Self::Delete),
            _ => None,
        }
    }
}

impl TextHistory {
    /// Whether the player changed nothing that an Undo takes back.
    pub(super) fn is_empty(&self) -> bool {
        self.undo.is_empty()
    }

    /// Remembers that `event` changed the field from `before` to `after`.
    fn record(&mut self, event: &UiKeyboardEvent, before: TextEditState, after: &TextEditState) {
        let kind = EditKind::of(event);
        let is_space = |character: Option<char>| character.is_some_and(char::is_whitespace);
        let typed_before = before.caret.checked_sub(1);
        let typed_before = typed_before.and_then(|index| before.value.chars().nth(index));
        let starts_word = matches!(event, UiKeyboardEvent::Text(text)
            if is_space(typed_before) && !is_space(text.chars().next()));
        let goes_on = kind.is_some()
            && self.last == kind.map(|kind| (kind, before.caret))
            && before.selection().is_empty()
            && !starts_word;
        if !goes_on {
            if self.undo.len() == UNDO_STEPS {
                self.undo.remove(0);
            }
            self.undo.push(before);
        }
        self.redo.clear();
        self.last = kind.map(|kind| (kind, after.caret));
    }

    /// Puts `edit` back to before the last edit, or after it when `redo`. Returns
    /// whether there was one.
    fn step(&mut self, edit: &mut TextEditState, redo: bool) -> bool {
        self.last = None;
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let Some(state) = from.pop() else {
            return false;
        };
        to.push(std::mem::replace(edit, state));
        true
    }
}

impl UiRuntime {
    /// Edits the value the focused element was built with, when it is a text
    /// field.
    pub(super) fn start_text_edit(&mut self, frame: &FrameContext) {
        self.text_history = TextHistory::default();
        let focused = self.state.focused.as_ref();
        let element = focused.and_then(|id| frame.root.find(id));
        self.edited_number = element.and_then(|it| it.widget.number_field()).cloned();
        // Several numbers have no text in common.
        let mixed = self.edited_number.as_ref().is_some_and(|it| it.mixed);
        let field = focused.and_then(|id| frame.text_field(id));
        self.state.text_edit = field.map(|field| {
            let mut edit = TextEditState::new(if mixed { "" } else { &field.value });
            if field.single_value {
                edit.select_all();
            }
            edit
        });
        let field = focused.filter(|_| self.state.text_edit.is_some());
        let path = field.map(|id| frame.path_to(id));
        let is_list = |id: &ElementId| {
            let scroll = scroll_at(frame.layout, id);
            scroll.is_some_and(|(scroll, _)| scroll.rows().is_some())
        };
        self.text_list = path.and_then(|path| path.into_iter().rev().find(is_list));
    }

    /// Reports the value typed in the focused field, before that loses focus. Text that
    /// stands for none reports nothing, and neither does the text the field showed.
    pub(super) fn finish_value(&mut self, frame: &mut FrameContext) {
        let typed = !self.text_history.is_empty();
        let edit = self.state.text_edit.as_ref().filter(|_| typed);
        let Some((id, edit)) = self.state.focused.clone().zip(edit) else {
            return;
        };
        let text = edit.value.clone();
        let is_new = |field: &TextFieldWidget| field.value != text;
        let is_new_number = |number: &&NumberFieldWidget| {
            // Text that a mixed field was built with is only one of its numbers.
            number.mixed || number.text_field().is_some_and(is_new)
        };
        let element = frame.root.find(&id);
        let number = match element {
            Some(element) => element.widget.number_field(),
            None if self.field_went_out_of_view(frame) => self.edited_number.as_ref(),
            None => None,
        };
        if let Some(number) = number.filter(is_new_number) {
            if let Some(value) = number.parse(&text) {
                frame.report_number(&id, number, value, true);
                frame.response(&id).edit_ended = true;
            }
        }
        let part = element.filter(|it| it.widget.text_field().is_some_and(is_new));
        if let Some(part) = part.and_then(|it| it.widget.color_part()) {
            let mut edit = part.edit();
            if part.type_hex(&mut edit, &text) {
                self.report_color(part, edit, frame);
                frame.response(&part.picker).edit_ended = true;
            }
        }
    }

    /// Takes back the drag of a number or a color, or drops what was typed in a field
    /// that holds one value. Returns whether there was either.
    pub(super) fn cancel_value(&mut self, frame: &mut FrameContext) -> bool {
        if self.cancel_number_drag(frame) || self.cancel_color_drag(frame) {
            return true;
        }
        let focused = self.state.focused.as_ref();
        let field = focused.and_then(|id| frame.text_field(id));
        let cancels = field.is_some_and(|field| field.single_value);
        if cancels {
            self.drop_focus();
        }
        cancels
    }

    /// Whether the pointer drags a number or a color, which Escape takes back.
    pub(super) fn drags_value(&self) -> bool {
        self.state.number_drag.is_some() || self.state.color_drag.is_some()
    }

    /// Ends the drag of a number or a color where it is.
    pub(super) fn drop_value_drags(&mut self, frame: &mut FrameContext) {
        self.drop_number_drag(frame);
        self.drop_color_drag(frame);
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
        let before = edit.clone();
        let mut outcome = edit.apply(
            std::slice::from_ref(event),
            field.and_then(|field| field.max_chars),
        );
        if outcome.changed {
            self.text_history.record(event, before, edit);
        } else if matches!(event, UiKeyboardEvent::Undo | UiKeyboardEvent::Redo) {
            let redo = *event == UiKeyboardEvent::Redo;
            outcome.changed = self.text_history.step(edit, redo);
        }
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
    /// selects the word a double-click ended on, or all of a single value. `path` leads to the element
    /// under the pointer.
    pub(super) fn click_text(&mut self, input: &UiInput, path: &[ElementId], frame: &FrameContext) {
        let pressed = self.starts_press(input);
        let on_field = path.last().is_some() && path.last() == self.state.focused.as_ref();
        if !on_field || !(pressed || input.double_clicked) {
            return;
        }
        let caret = self.caret_under_pointer(input, frame);
        let focused = self.state.focused.as_ref();
        let field = focused.and_then(|id| frame.text_field(id));
        let single_value = field.is_some_and(|field| field.single_value);
        if let (Some(caret), Some(edit)) = (caret, &mut self.state.text_edit) {
            if pressed {
                edit.place_caret(caret);
            } else if single_value {
                edit.select_all();
            } else {
                edit.select_word(caret);
            }
        }
    }

    /// Scrolls the focused text field's text as far as its caret needs.
    pub(super) fn scroll_to_caret(&mut self, frame: &FrameContext) {
        if let Some((rect, scale, line)) = self.edited_line(frame) {
            if let Some(edit) = &mut self.state.text_edit {
                let scroll = line.scroll_to(edit.caret, edit.scroll * scale, rect.width());
                edit.scroll = scroll / scale;
            }
        }
    }

    fn caret_under_pointer(&self, input: &UiInput, frame: &FrameContext) -> Option<usize> {
        let (rect, scale, line) = self.edited_line(frame)?;
        let scroll = self.state.text_edit.as_ref()?.scroll;
        let left = rect.min.x - scroll * scale;
        let x = input.pointer_position?.x - left;
        Some(line.index_at(x))
    }

    /// Where the focused text field's text lies in points of the view, how many
    /// of them a unit of its HUD takes, and the text as it is painted.
    fn edited_line(&self, frame: &FrameContext) -> Option<(UiRect, f32, Box<dyn MeasuredLine>)> {
        let (id, edit) = (self.state.focused.as_ref()?, self.state.text_edit.as_ref()?);
        let node = frame.layout.find(id)?;
        let size = node.style.font_size * node.scale;
        let line = frame.ui.text_line(node.style.font, size, &edit.value)?;
        let rect = frame.text_field(id)?.text_rect(node);
        Some((node.in_view(rect), node.scale, line))
    }
}

impl<'a> FrameContext<'a> {
    fn text_field(&self, id: &ElementId) -> Option<&'a TextFieldWidget> {
        self.root.find(id)?.widget.text_field()
    }
}

#[cfg(test)]
mod tests;
