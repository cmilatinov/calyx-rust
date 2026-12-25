//! The number fields the pointer drags. Typing in one is in
//! [`text_editing`](super::text_editing), and what a field shows in
//! [`number_field`](crate::number_field).

use super::{FrameContext, UiRuntime};
use crate::element::Element;
use crate::events::UiInput;
use crate::number_field::{NumberDrag, NumberFieldWidget};
use crate::widgets::ElementId;

impl UiRuntime {
    /// Whether a press on `id` can drag a number. While its text is edited it moves the
    /// caret instead.
    pub(super) fn can_drag_number(&self, id: &ElementId, frame: &FrameContext) -> bool {
        self.state.focused.as_ref() != Some(id) && number_at(frame.root, id).is_some()
    }

    /// Changes the number the pointer holds, and edits the text of one that was
    /// clicked. Runs after the frame's press. The movement that comes with the release
    /// counts.
    pub(super) fn drag_number(&mut self, input: &UiInput, frame: &mut FrameContext) {
        // In the units of the field.
        let pointer = |scale: f32| Some(input.pointer_position?.x / scale);
        if self.starts_press(input) {
            let pressed = self.state.pressed.as_ref();
            let pressed = pressed.filter(|id| self.can_drag_number(id, frame));
            self.state.number_drag = pressed.and_then(|id| {
                let (field, node) = (number_at(frame.root, id)?, frame.layout.find(id)?);
                Some(NumberDrag::grab(id, field, pointer(node.scale)?))
            });
        }
        let Some(mut drag) = self.state.number_drag.take() else {
            return;
        };
        let node = frame.layout.find(&drag.id).filter(|node| !node.disabled);
        let Some((node, field)) = node.zip(number_at(frame.root, &drag.id)) else {
            frame.response(&drag.id).edit_ended |= drag.moves;
            return;
        };
        let number = pointer(node.scale).and_then(|x| drag.drag_to(field, x, input.shift_down));
        if let Some(number) = number {
            frame.report_number(&drag.id, field, number);
        }
        if input.pointer_down {
            self.state.number_drag = Some(drag);
        } else if drag.moves {
            frame.response(&drag.id).edit_ended = true;
        } else if frame.response(&drag.id).clicked {
            self.set_focus(Some(drag.id), true, frame);
        }
    }

    /// Brings back the number from before the drag, and returns whether there is one.
    pub(super) fn cancel_number_drag(&mut self, frame: &mut FrameContext) -> bool {
        let Some(drag) = self.state.number_drag.take() else {
            return false;
        };
        if let Some(field) = number_at(frame.root, &drag.id).filter(|_| drag.moves) {
            let response = frame.response(&drag.id);
            response.number = (drag.before != field.value).then_some(drag.before);
            response.edit_ended = true;
        }
        true
    }

    /// Ends the drag with the number as it is.
    pub(super) fn drop_number_drag(&mut self, frame: &mut FrameContext) {
        if let Some(drag) = self.state.number_drag.take() {
            frame.response(&drag.id).edit_ended |= drag.moves;
        }
    }
}

impl FrameContext<'_> {
    /// Reports `number`, when it is not the one the game built the field with.
    pub(super) fn report_number(&mut self, id: &ElementId, field: &NumberFieldWidget, number: f64) {
        self.response(id).number = (number != field.value).then_some(number);
    }
}

fn number_at<'a>(root: &'a Element, id: &ElementId) -> Option<&'a NumberFieldWidget> {
    root.find(id)?.widget.number_field()
}
