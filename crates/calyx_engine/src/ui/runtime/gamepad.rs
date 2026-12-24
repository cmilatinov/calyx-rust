//! What a gamepad does to the HUD: the D-pad and the left stick move focus or a
//! slider, A clicks and B goes back.

use super::focus_stops::{focus_stops, nearest};
use super::{FrameContext, UiRuntime};
use crate::input::{GamepadButton, GamepadDirection};
use crate::ui::events::UiInput;

/// How many seconds a direction is held before it acts again.
const REPEAT_DELAY: f32 = 0.4;
/// How many seconds lie between the times it acts after that.
const REPEAT_INTERVAL: f32 = 0.1;

impl UiRuntime {
    /// Acts on the frame's gamepad input. The HUD `has` the gamepad when focus
    /// showed or a dialog was open as the frame began. Otherwise it only takes
    /// the directions the game does not bind.
    pub(super) fn route_gamepad(&mut self, input: &UiInput, has: bool, frame: &mut FrameContext) {
        let pressed = |button| has && input.gamepad.button(button).just_pressed();
        if pressed(GamepadButton::South) && self.state.focus_visible {
            self.click_focused(frame);
        }
        let [direction, before] = input.gamepad.directions(
            has || !input.game_binds_dpad,
            has || !input.game_binds_left_stick,
        );
        if direction != before {
            self.state.direction_repeat = None;
        }
        if let Some(direction) = direction {
            let wait = self.state.direction_repeat;
            let left = wait.map(|wait| wait - input.delta_time.max(0.0));
            let pressed = Some(direction) != before;
            let acts = pressed || left.is_some_and(|left| left <= 0.0);
            self.state.direction_repeat = left;
            if acts {
                self.steer(direction, pressed, frame);
                let wait = if pressed {
                    REPEAT_DELAY
                } else {
                    REPEAT_INTERVAL
                };
                self.state.direction_repeat = self.state.focus_visible.then_some(wait);
            }
        }
        if pressed(GamepadButton::East) && !self.request_close(frame) {
            self.release_focus(frame);
        }
    }

    /// Moves the focused slider with Left and Right, and focus otherwise. A new
    /// press at the end of the slider's range moves focus on, as nothing else
    /// reaches what lies beside it. One held from before that stops there.
    fn steer(&mut self, direction: GamepadDirection, pressed: bool, frame: &mut FrameContext) {
        let horizontal = matches!(direction, GamepadDirection::Left | GamepadDirection::Right);
        if horizontal && self.slider_has_focus(frame.root) {
            let stepped = self.step_slider(direction == GamepadDirection::Right, frame);
            if stepped || !pressed {
                return;
            }
        }
        self.move_focus_towards(direction, frame);
    }

    /// Moves focus to the nearest tab stop in `direction`, or to the first one
    /// when nothing has focus. With no stop that way, focus stays where it is
    /// and shows.
    fn move_focus_towards(&mut self, direction: GamepadDirection, frame: &mut FrameContext) {
        let stops = focus_stops(frame.top);
        let focused = self.state.focused.as_ref();
        let from =
            focused.and_then(|id| stops.iter().find(|stop| stop.node.id.as_ref() == Some(id)));
        let Some(from) = from else {
            return self.move_focus(false, frame);
        };
        let next = nearest(&stops, from, direction).unwrap_or(from);
        self.focus_stop(next, frame);
    }
}

#[cfg(test)]
mod tests;
