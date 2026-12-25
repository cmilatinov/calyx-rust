//! What a gamepad does to the HUD: the D-pad and the left stick move focus or a
//! slider, the right stick changes a number, A clicks and B goes back.

use super::focus_stops::{focus_stops, nearest};
use super::{DirectionRepeat, FrameContext, UiRuntime};
use crate::events::UiInput;
use crate::gamepad::{DirectionSource, GamepadButton, GamepadDirection};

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
        if pressed(GamepadButton::South) {
            if frame.option_list().is_some() {
                self.pick_marked(frame);
            } else if self.state.focus_visible {
                self.click_focused(frame);
            }
        }
        self.route_directions(input, has, frame);
        self.turn_number(input, has, frame);
        if pressed(GamepadButton::East) && !self.request_close(frame) {
            self.release_focus(frame);
        }
    }

    /// Acts on a direction that the D-pad or the left stick was pressed in, and
    /// again while that one is held. Each counts for itself, so letting go of the
    /// D-pad does not make a stick held for the game a new press.
    fn route_directions(&mut self, input: &UiInput, has: bool, frame: &mut FrameContext) {
        let pressed = [
            (DirectionSource::DPad, input.game_binds_dpad),
            (DirectionSource::LeftStick, input.game_binds_left_stick),
        ]
        .into_iter()
        .filter(|(_, game_binds)| has || !game_binds)
        .find_map(|(source, _)| Some((source, input.gamepad.pressed_direction(source)?)));
        let (source, wait) = if let Some((source, direction)) = pressed {
            self.steer(direction, true, frame);
            (source, REPEAT_DELAY)
        } else {
            let Some(DirectionRepeat { source, wait }) = self.state.direction_repeat else {
                return;
            };
            let Some(direction) = input.gamepad.direction(source) else {
                self.state.direction_repeat = None;
                return;
            };
            let mut wait = wait - input.delta_time.max(0.0);
            if wait <= 0.0 {
                self.steer(direction, false, frame);
                wait = REPEAT_INTERVAL;
            }
            (source, wait)
        };
        let repeat = DirectionRepeat { source, wait };
        let repeats = self.state.focus_visible || frame.option_list().is_some();
        self.state.direction_repeat = repeats.then_some(repeat);
    }

    /// Moves through the menu or the option list in front, or the value of the focused slider or part of a
    /// color picker, and focus otherwise. A new
    /// press at the end of the value's range moves focus on, as nothing else
    /// reaches what lies beside it. One held from before that stops there.
    fn steer(&mut self, direction: GamepadDirection, pressed: bool, frame: &mut FrameContext) {
        if frame.in_menu() {
            self.steer_menu(direction, frame);
            return;
        }
        if frame.option_list().is_some() {
            return self.steer_options(direction, frame);
        }
        match self.step_value(direction, frame) {
            Some(stepped) if stepped || !pressed => {}
            _ => self.move_focus_towards(direction, frame),
        }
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
