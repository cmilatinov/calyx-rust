//! Which element holds keyboard focus, and the keys that move it and act on
//! the element.

use super::focus_stops::{focus_stops, FocusStop};
use super::menus::MenuKey;
use super::pointer::path_to_id;
use super::{FrameContext, UiRuntime};
use crate::events::{FocusRequest, UiInput, UiKey, UiKeyboardEvent};
use crate::gamepad::GamepadDirection;
use crate::layout::takes_clicks;
use crate::widgets::ElementId;

impl UiRuntime {
    /// Takes focus from an element that no longer takes clicks, such as one
    /// that left the tree, and starts a submitted text field over. A text field
    /// that went out of view reports its text.
    pub(super) fn refresh_focus(&mut self, frame: &mut FrameContext) {
        let focused = self.state.focused.as_ref();
        match focused.and_then(|id| frame.top.find(id)) {
            Some(node) if takes_clicks(frame.top, node) => self.restart_submitted_text(frame),
            _ => {
                if self.field_went_out_of_view(frame) {
                    self.report_text(frame);
                }
                self.finish_value(frame);
                self.drop_focus();
            }
        }
    }

    /// Moves keyboard focus to `next`, showing it when it is `visible` or a
    /// text field. A text field taking focus starts editing the value it was
    /// built with; one losing it reports the value it was left with.
    pub(super) fn set_focus(
        &mut self,
        next: Option<ElementId>,
        visible: bool,
        frame: &mut FrameContext,
    ) {
        self.state.direction_repeat = None;
        if self.state.focused != next {
            self.release_focus(frame);
            self.state.focused = next;
            self.start_text_edit(frame);
        }
        self.state.focus_visible =
            self.state.focused.is_some() && (visible || self.state.text_edit.is_some());
    }

    pub(super) fn release_focus(&mut self, frame: &mut FrameContext) {
        self.report_text(frame);
        self.finish_value(frame);
        self.drop_focus();
    }

    pub(super) fn drop_focus(&mut self) {
        self.state.focused = None;
        self.state.focus_visible = false;
        self.state.direction_repeat = None;
        self.state.text_edit = None;
        self.state.restart_text_edit = false;
        self.text_list = None;
        self.edited_number = None;
    }

    /// Moves focus where the game asked, and returns whether that changed
    /// anything. An element that takes no clicks cannot be focused.
    pub(super) fn apply_focus_request(
        &mut self,
        request: FocusRequest,
        frame: &mut FrameContext,
    ) -> bool {
        let next = match &request {
            FocusRequest::Clear => None,
            FocusRequest::Focus(id) => Some(id),
        };
        let visible = next.is_some();
        if self.state.focused.as_ref() == next && self.state.focus_visible == visible {
            return false;
        }
        let Some(id) = next else {
            self.set_focus(None, false, frame);
            return true;
        };
        let stops = focus_stops(frame.top);
        let Some(stop) = stops.iter().find(|stop| stop.node.id.as_ref() == Some(id)) else {
            log::debug!("HUD element '{}' cannot take focus", id.as_str());
            return false;
        };
        self.focus_stop(stop, frame);
        true
    }

    /// Moves focus to `stop`, where it shows.
    pub(super) fn focus_stop(&mut self, stop: &FocusStop, frame: &mut FrameContext) {
        self.set_focus(stop.node.id.clone(), true, frame);
        self.scroll_to_stop(stop);
    }

    /// Hands the frame's keyboard events, in order, to the element holding
    /// focus when each arrives: Tab moves focus and a text field takes the other keys as
    /// edits, except Up and Down in a number field, which step the number. Enter, Space
    /// and Escape act on any other element, and the arrows on a slider or a part of a
    /// color picker. Escape first takes back the change of a value or asks a dialog or
    /// popover to close, and a menu or an option list has the arrows and Enter.
    pub(super) fn route_keyboard(&mut self, input: &UiInput, frame: &mut FrameContext) {
        for event in &input.keyboard {
            if let Some(id) = &self.state.focused {
                frame.response(id).keyboard.push(event.clone());
            }
            if *event == UiKeyboardEvent::Key(UiKey::Escape)
                && (self.cancel_value(frame) || self.request_close(frame))
            {
                break;
            }
            if let UiKeyboardEvent::Key(key) = event {
                if self.option_key(*key, frame) {
                    continue;
                }
                match self.menu_key(*key, frame) {
                    MenuKey::NotForMenu => {}
                    MenuKey::Taken => continue,
                    MenuKey::ChangesMenu => break,
                }
            }
            let in_dialog = self.state.top_dialog().is_some();
            let tab_moves_focus = self.state.focus_visible || in_dialog || !input.game_binds_tab;
            match event {
                UiKeyboardEvent::Key(key @ (UiKey::Tab | UiKey::ShiftTab)) => {
                    if tab_moves_focus {
                        self.move_focus(*key == UiKey::ShiftTab, frame);
                    }
                }
                UiKeyboardEvent::Key(key @ (UiKey::ArrowUp | UiKey::ArrowDown))
                    if self.edited_number.is_some() =>
                {
                    let steps = if *key == UiKey::ArrowUp { 1.0 } else { -1.0 };
                    self.step_number(steps, input.shift_down, frame);
                }
                _ if self.state.text_edit.is_some() => {
                    if self.edit_text(event, frame) {
                        break;
                    }
                    self.follow_search(frame);
                }
                UiKeyboardEvent::Key(UiKey::Enter | UiKey::Space) if self.state.focus_visible => {
                    self.click_focused(frame);
                }
                UiKeyboardEvent::Key(UiKey::Escape) => self.drop_focus(),
                UiKeyboardEvent::Key(key) if self.state.focus_visible => {
                    let direction = match key {
                        UiKey::ArrowLeft | UiKey::ShiftArrowLeft => GamepadDirection::Left,
                        UiKey::ArrowRight | UiKey::ShiftArrowRight => GamepadDirection::Right,
                        UiKey::ArrowUp => GamepadDirection::Up,
                        UiKey::ArrowDown => GamepadDirection::Down,
                        _ => continue,
                    };
                    self.step_value(direction, frame);
                }
                _ => {}
            }
        }
    }

    /// Reports the element that holds focus once the frame's input is done.
    pub(super) fn report_focus(&self, frame: &mut FrameContext) {
        self.report_text(frame);
        if let Some(id) = &self.state.focused {
            let response = frame.response(id);
            response.focused = true;
            response.focus_visible = self.state.focus_visible;
        }
    }

    /// Moves focus to the next tab stop in tree order, or the previous one,
    /// wrapping around.
    pub(super) fn move_focus(&mut self, backwards: bool, frame: &mut FrameContext) {
        let stops = focus_stops(frame.top);
        let focused = stops
            .iter()
            .position(|stop| stop.node.id == self.state.focused);
        let (before, after) = match focused {
            Some(index) => (&stops[..index], &stops[index + 1..]),
            None => (&stops[..], &stops[..]),
        };
        let is_stop = |stop: &&FocusStop| stop.node.tab_stop;
        let next = if backwards {
            before.iter().rev().chain(after.iter().rev()).find(is_stop)
        } else {
            after.iter().chain(before).find(is_stop)
        };
        // With no other stop, focus stays where it is and shows.
        if let Some(stop) = next.or(focused.map(|index| &stops[index])) {
            self.focus_stop(stop, frame);
        }
    }

    /// Clicks the focused element, as a pointer press and release over it
    /// does.
    pub(super) fn click_focused(&self, frame: &mut FrameContext) {
        let focused = self.state.focused.as_ref();
        if let Some(path) = focused.and_then(|id| path_to_id(frame.top, id)) {
            frame.click(&path);
        }
    }
}

#[cfg(test)]
mod tests;
