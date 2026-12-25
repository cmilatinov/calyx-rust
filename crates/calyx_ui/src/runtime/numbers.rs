//! The number fields the pointer drags and the arrows and a gamepad step. Typing in
//! one is in [`text_editing`](super::text_editing), and what a field shows in
//! [`number_field`](crate::number_field).

use super::{FrameContext, UiRuntime};
use crate::element::Element;
use crate::events::UiInput;
use crate::gamepad::{GamepadButton, GamepadStickAxis};
use crate::number_field::{NumberDrag, NumberFieldWidget};
use crate::text_field::TextEditState;
use crate::widgets::ElementId;

/// How many steps a second the right stick takes when it is all the way to a side.
const STEPS_PER_SECOND: f32 = 30.0;
/// How far the stick is from its middle at most while it rests.
const STICK_REST: f32 = 0.2;

/// A number that the right stick of a gamepad changes.
#[derive(Clone, Debug)]
pub(super) struct NumberTurn {
    id: ElementId,
    /// The number before it is rounded, so that steps smaller than its last decimal add
    /// up.
    number: f64,
    /// The part of a step it went since the last whole one.
    rest: f32,
    /// Whether it changed the number.
    changed: bool,
}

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
            frame.response(&drag.id).edit_ended |= drag.changed;
            return;
        };
        let number = pointer(node.scale).and_then(|x| drag.drag_to(field, x, input.shift_down));
        if let Some(number) = number {
            drag.changed |= frame.report_number(&drag.id, field, number, false);
        }
        if input.pointer_down {
            self.state.number_drag = Some(drag);
        } else if drag.moves {
            frame.response(&drag.id).edit_ended |= drag.changed;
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
            frame.report_number(&drag.id, field, drag.before, false);
            frame.response(&drag.id).edit_ended |= drag.changed;
        }
        true
    }

    /// Ends the drag with the number as it is.
    pub(super) fn drop_number_drag(&mut self, frame: &mut FrameContext) {
        if let Some(drag) = self.state.number_drag.take() {
            frame.response(&drag.id).edit_ended |= drag.changed;
        }
    }

    /// Changes the number whose text is edited by a step `up` or down.
    pub(super) fn step_number(&mut self, up: bool, fine: bool, frame: &mut FrameContext) {
        let Some(id) = self.state.focused.clone() else {
            return;
        };
        let Some(field) = number_at(frame.root, &id) else {
            return;
        };
        let typed = self.typed_number(field);
        let now = typed.or(frame.response(&id).number);
        let number = field.stepped(now.unwrap_or(field.value), up, fine);
        self.select_number(field, number);
        frame.finish_number(&id, field, number, typed.is_some());
    }

    /// The number the player typed into `field`, whose text is edited.
    fn typed_number(&self, field: &NumberFieldWidget) -> Option<f64> {
        let edit = self.state.text_edit.as_ref();
        let typed = edit.filter(|_| !self.text_history.is_empty())?;
        field.parse(&typed.value)
    }

    /// Makes `number` the text that is edited in `field`, and selects it.
    fn select_number(&mut self, field: &NumberFieldWidget, number: f64) {
        let mut edit = TextEditState::new(&field.text(number));
        edit.select_all();
        self.state.text_edit = Some(edit);
        self.text_history = Default::default();
    }

    /// Changes the number whose text is edited while the right stick of a gamepad is
    /// pushed to a side, if the HUD `has` the gamepad.
    pub(super) fn turn_number(&mut self, input: &UiInput, has: bool, frame: &mut FrameContext) {
        let pad = input.gamepad.current();
        let push = pad.stick(GamepadStickAxis::RightX);
        let turns = has && self.edited_number.is_some() && push.abs() > STICK_REST;
        let focused = self.state.focused.clone().filter(|_| turns);
        let focused = focused.and_then(|id| Some((number_at(frame.root, &id)?, id)));
        let before = self.number_turn.take();
        let goes_on = before.as_ref().map(|turn| &turn.id) == focused.as_ref().map(|(_, id)| id);
        if let Some(ended) = before.as_ref().filter(|turn| turn.changed && !goes_on) {
            frame.response(&ended.id).edit_ended = true;
        }
        let Some((field, id)) = focused else {
            return;
        };
        let before = before.filter(|_| goes_on);
        let mut turn = before.unwrap_or(NumberTurn {
            id,
            number: field.value,
            rest: 0.0,
            changed: false,
        });
        let typed = self.typed_number(field);
        let reported = frame.response(&turn.id).number;
        // It goes on from what the player typed or stepped in the meantime.
        turn.number = typed.or(reported).unwrap_or(turn.number);
        let steps = turn.rest + push * STEPS_PER_SECOND * input.delta_time.max(0.0);
        turn.rest = steps.fract();
        if steps.trunc() != 0.0 {
            let fine = input.shift_down || pad.is_down(GamepadButton::RightTrigger);
            turn.number = field.turned(turn.number, f64::from(steps.trunc()), fine);
            let number = field.allowed(turn.number);
            self.select_number(field, number);
            frame.report_number(&turn.id, field, number, typed.is_some());
            turn.changed |= frame.response(&turn.id).number != reported;
        }
        self.number_turn = Some(turn);
    }
}

impl FrameContext<'_> {
    /// Reports `number` as the last one of an edit. An edit that changes nothing has no
    /// end, also when it only takes back what this frame reported before.
    pub(super) fn finish_number(
        &mut self,
        id: &ElementId,
        field: &NumberFieldWidget,
        number: f64,
        typed: bool,
    ) {
        let takes_back = self.response(id).number.is_some();
        let changes = self.report_number(id, field, number, typed);
        if changes || takes_back {
            self.response(id).edit_ended = changes;
        }
    }

    /// Reports `number`, when it is not the one the game built the field with, and
    /// returns whether it did. A mixed field stands for other numbers too, which a
    /// `typed` one replaces.
    pub(super) fn report_number(
        &mut self,
        id: &ElementId,
        field: &NumberFieldWidget,
        number: f64,
        typed: bool,
    ) -> bool {
        let changes = number != field.value || (typed && field.mixed);
        let response = self.response(id);
        response.number = changes.then_some(number);
        response.number_by = (changes && !typed).then_some(number - field.value);
        changes
    }
}

fn number_at<'a>(root: &'a Element, id: &ElementId) -> Option<&'a NumberFieldWidget> {
    root.find(id)?.widget.number_field()
}
