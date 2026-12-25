//! The color pickers: what the pointer and the arrows change in them. What a picker
//! shows is in [`color_picker`](crate::color_picker).

use std::sync::Arc;

use super::{FrameContext, UiRuntime};
use crate::color_picker::{ColorEdit, ColorPart, ColorPartWidget};
use crate::element::Element;
use crate::events::UiInput;
use crate::gamepad::GamepadDirection;
use crate::geometry::UiPoint;
use crate::widgets::ElementId;

/// A part of a color picker held by the pointer.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ColorDrag {
    /// The part.
    id: ElementId,
    /// The color when the pointer went down.
    before: ColorEdit,
    /// Where the pointer was in the last frame.
    at: Option<UiPoint>,
    /// Whether the drag changed the color.
    changed: bool,
}

impl UiRuntime {
    /// Changes the color to what lies under the pointer while that holds a part of a
    /// picker. Runs after the frame's press. The movement that comes with the release
    /// counts.
    pub(super) fn drag_color(&mut self, input: &UiInput, frame: &mut FrameContext) {
        if self.starts_press(input) {
            self.state.color_drag = self.state.pressed.as_ref().and_then(|id| {
                Some(ColorDrag {
                    id: id.clone(),
                    before: self.color_edit(part_at(frame.root, id)?, frame),
                    at: None,
                    changed: false,
                })
            });
        }
        let Some(mut drag) = self.state.color_drag.take() else {
            return;
        };
        let node = frame.layout.find(&drag.id).filter(|node| !node.disabled);
        let Some((node, part)) = node.zip(part_at(frame.root, &drag.id)) else {
            frame.response(&drag.before.picker).edit_ended |= drag.changed;
            return;
        };
        if let Some(point) = input
            .pointer_position
            .filter(|_| drag.at != input.pointer_position)
        {
            drag.at = Some(point);
            let mut edit = self.color_edit(part, frame);
            part.pick(&mut edit, node, point.scaled(1.0 / node.scale));
            drag.changed |= self.report_color(part, edit, frame);
        }
        if input.pointer_down {
            self.state.color_drag = Some(drag);
        } else {
            frame.response(&part.picker).edit_ended |= drag.changed;
        }
    }

    /// Moves the part of a picker that holds focus one step, and returns whether it was
    /// not at the end. `None` when no such part goes that way.
    pub(super) fn step_color(
        &mut self,
        direction: GamepadDirection,
        frame: &mut FrameContext,
    ) -> Option<bool> {
        let part = part_at(frame.root, self.state.focused.as_ref()?)?;
        let mut edit = self.color_edit(part, frame);
        let stepped = part.step(&mut edit, direction)?;
        if stepped {
            self.report_color(part, edit, frame);
            frame.edited.push(part.picker.clone());
        }
        Some(stepped)
    }

    /// Brings back the color from before the drag, and returns whether there is one.
    pub(super) fn cancel_color_drag(&mut self, frame: &mut FrameContext) -> bool {
        let Some(drag) = self.state.color_drag.take() else {
            return false;
        };
        if let Some(part) = part_at(frame.root, &drag.id) {
            self.report_color(part, drag.before, frame);
            frame.response(&part.picker).edit_ended |= drag.changed;
        }
        true
    }

    /// Ends the drag with the color as it is.
    pub(super) fn drop_color_drag(&mut self, frame: &mut FrameContext) {
        if let Some(drag) = self.state.color_drag.take() {
            frame.response(&drag.before.picker).edit_ended |= drag.changed;
        }
    }

    /// Whether the arrows move a part of a color picker.
    pub(super) fn color_part_has_focus(&self, root: &Element) -> bool {
        let focused = self.state.focused.as_ref();
        self.state.focus_visible && focused.is_some_and(|id| part_at(root, id).is_some())
    }

    /// Reports the color of `edit` when it is not the one the game built the picker
    /// with, and keeps the rest of it. Returns whether it reported one.
    pub(super) fn report_color(
        &mut self,
        part: &ColorPartWidget,
        edit: ColorEdit,
        frame: &mut FrameContext,
    ) -> bool {
        let color = (edit.color != part.color).then_some(edit.color);
        frame.response(&part.picker).color = color;
        Arc::make_mut(&mut self.memory).color = Some(edit);
        color.is_some()
    }

    /// The color of the picker with `part` as this frame has it so far.
    fn color_edit(&self, part: &ColorPartWidget, frame: &FrameContext) -> ColorEdit {
        let reported = frame.responses.get(&part.picker);
        let color = reported.and_then(|it| it.color).unwrap_or(part.color);
        let kept = self.memory.color.as_ref();
        let kept = kept.filter(|edit| edit.picker == part.picker && edit.color == color);
        kept.cloned().unwrap_or_else(|| part.edit())
    }
}

/// The area or the bar `id` of a color picker.
fn part_at<'a>(root: &'a Element, id: &ElementId) -> Option<&'a ColorPartWidget> {
    let part = root.find(id)?.widget.color_part();
    part.filter(|part| part.part != ColorPart::Hex)
}
