//! Which element holds keyboard focus, and the keys that move it and act on
//! the element.

use super::pointer::path_to_id;
use super::{FrameContext, UiRuntime};
use crate::ui::events::{FocusRequest, UiInput, UiKey, UiKeyboardEvent};
use crate::ui::layout::{clickable_nodes, takes_clicks, LayoutNode};
use crate::ui::widgets::ElementId;

impl UiRuntime {
    /// Takes focus from an element that no longer takes clicks, such as one
    /// that left the tree, and starts a submitted text field over.
    pub(super) fn refresh_focus(&mut self, frame: &FrameContext) {
        let focused = self.state.focused.as_ref();
        match focused.and_then(|id| frame.top.find(id)) {
            Some(node) if takes_clicks(frame.top, node) => self.restart_submitted_text(frame),
            _ => self.drop_focus(),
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
        self.drop_focus();
    }

    fn drop_focus(&mut self) {
        self.state.focused = None;
        self.state.focus_visible = false;
        self.state.text_edit = None;
        self.state.restart_text_edit = false;
    }

    /// Moves focus where the game asked, and returns whether that changed
    /// anything. An element that takes no clicks cannot be focused.
    pub(super) fn apply_focus_request(
        &mut self,
        request: FocusRequest,
        frame: &mut FrameContext,
    ) -> bool {
        let next = match request {
            FocusRequest::Clear => None,
            FocusRequest::Focus(id) => {
                let node = frame.top.find(&id);
                if !node.is_some_and(|node| takes_clicks(frame.top, node)) {
                    log::debug!("HUD element '{}' cannot take focus", id.as_str());
                    return false;
                }
                Some(id)
            }
        };
        let visible = next.is_some();
        if self.state.focused == next && self.state.focus_visible == visible {
            return false;
        }
        self.set_focus(next, visible, frame);
        true
    }

    /// Hands the frame's keyboard events, in order, to the element holding
    /// focus when each arrives: Tab moves focus, a text field takes the other
    /// keys as edits, Enter, Space and Escape act on any other element, and Left
    /// and Right on a slider. Escape first asks a dialog to close.
    pub(super) fn route_keyboard(&mut self, input: &UiInput, frame: &mut FrameContext) {
        for event in &input.keyboard {
            if let Some(id) = &self.state.focused {
                frame.response(id).keyboard.push(event.clone());
            }
            if *event == UiKeyboardEvent::Key(UiKey::Escape) && self.request_close(frame) {
                break;
            }
            let in_dialog = self.state.top_dialog().is_some();
            let tab_moves_focus = self.state.focus_visible || in_dialog || !input.game_binds_tab;
            match event {
                UiKeyboardEvent::Key(key @ (UiKey::Tab | UiKey::ShiftTab)) => {
                    if tab_moves_focus {
                        self.move_focus(*key == UiKey::ShiftTab, frame);
                    }
                }
                _ if self.state.text_edit.is_some() => {
                    if self.edit_text(event, frame) {
                        break;
                    }
                }
                UiKeyboardEvent::Key(UiKey::Enter | UiKey::Space) if self.state.focus_visible => {
                    self.click_focused(frame);
                }
                UiKeyboardEvent::Key(UiKey::Escape) => self.drop_focus(),
                UiKeyboardEvent::Key(UiKey::ArrowLeft | UiKey::ShiftArrowLeft)
                    if self.state.focus_visible =>
                {
                    self.step_slider(false, frame);
                }
                UiKeyboardEvent::Key(UiKey::ArrowRight | UiKey::ShiftArrowRight)
                    if self.state.focus_visible =>
                {
                    self.step_slider(true, frame);
                }
                _ => {}
            }
        }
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
        let nodes = clickable_nodes(frame.top);
        let focused = nodes
            .iter()
            .position(|node| node.id.is_some() && node.id == self.state.focused);
        let (before, after) = match focused {
            Some(index) => (&nodes[..index], &nodes[index + 1..]),
            None => (&nodes[..], &nodes[..]),
        };
        let is_stop = |node: &&&LayoutNode| node.tab_stop;
        let next = if backwards {
            before.iter().rev().chain(after.iter().rev()).find(is_stop)
        } else {
            after.iter().chain(before).find(is_stop)
        };
        // With no other stop, focus stays where it is and shows.
        let next = next
            .and_then(|node| node.id.clone())
            .or_else(|| self.state.focused.clone());
        self.set_focus(next, true, frame);
    }

    /// Clicks the focused element, as a pointer press and release over it
    /// does.
    fn click_focused(&self, frame: &mut FrameContext) {
        let focused = self.state.focused.as_ref();
        if let Some(path) = focused.and_then(|id| path_to_id(frame.top, id)) {
            frame.click(&path);
        }
    }
}

#[cfg(test)]
mod tests;
