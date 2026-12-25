//! The sliders the pointer drags and the keyboard moves. What a slider shows and
//! which values it has are in [`slider`](crate::slider).

use super::{FrameContext, UiRuntime};
use crate::element::Element;
use crate::events::UiInput;
use crate::gamepad::GamepadDirection;
use crate::slider::{SliderDrag, SliderWidget};
use crate::widgets::ElementId;

impl UiRuntime {
    /// Moves the slider the pointer holds. Runs after the frame's press, which
    /// says whether the pointer takes hold of one. The movement that comes with
    /// the release counts.
    pub(super) fn drag_slider(&mut self, input: &UiInput, frame: &mut FrameContext) {
        // In the units of the slider.
        let pointer = |scale: f32| Some(input.pointer_position?.x / scale);
        if self.starts_press(input) {
            self.state.slider_drag = self.state.pressed.as_ref().and_then(|id| {
                let (slider, node) = (slider_at(frame.root, id)?, frame.layout.find(id)?);
                Some(SliderDrag::grab(id, slider, node, pointer(node.scale)?))
            });
        }
        if let Some(drag) = &mut self.state.slider_drag {
            let node = frame.layout.find(&drag.id).filter(|node| !node.disabled);
            let slider = slider_at(frame.root, &drag.id);
            if let (Some(node), Some(slider)) = (node, slider) {
                let value = pointer(node.scale).and_then(|x| drag.drag_to(slider, node, x));
                if let Some(value) = value {
                    frame.report_slider(&drag.id, slider, value);
                }
            }
        }
        if !input.pointer_down {
            self.state.slider_drag = None;
        }
    }

    /// Moves the value of the element that visibly holds focus one step in `direction`,
    /// and returns whether it was not at the end of its range. `None` when the element
    /// has no value that goes that way. Every input that is not a pointer calls this.
    pub(super) fn step_value(
        &mut self,
        direction: GamepadDirection,
        frame: &mut FrameContext,
    ) -> Option<bool> {
        match direction {
            _ if !self.state.focus_visible => None,
            GamepadDirection::Left | GamepadDirection::Right
                if self.slider_has_focus(frame.root) =>
            {
                Some(self.step_slider(direction == GamepadDirection::Right, frame))
            }
            _ => self.step_color(direction, frame),
        }
    }

    /// Moves the focused slider one step, and returns whether it was not at the
    /// end of its range.
    fn step_slider(&self, up: bool, frame: &mut FrameContext) -> bool {
        let Some(id) = &self.state.focused else {
            return false;
        };
        let Some(slider) = slider_at(frame.root, id) else {
            return false;
        };
        let value = frame.response(id).slider.unwrap_or(slider.value);
        let stepped = slider.stepped(value, up);
        frame.report_slider(id, slider, stepped);
        stepped != value
    }

    /// Whether Left and Right move a slider, which visibly holds focus.
    pub(super) fn slider_has_focus(&self, root: &Element) -> bool {
        let focused = self.state.focused.as_ref();
        self.state.focus_visible && focused.is_some_and(|id| slider_at(root, id).is_some())
    }
}

impl FrameContext<'_> {
    /// Reports `value`, when it is not the one the game built the slider with.
    fn report_slider(&mut self, id: &ElementId, slider: &SliderWidget, value: f32) {
        self.response(id).slider = (value != slider.value).then_some(value);
    }
}

fn slider_at<'a>(root: &'a Element, id: &ElementId) -> Option<&'a SliderWidget> {
    root.find(id)?.widget.slider()
}
