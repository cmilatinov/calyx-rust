//! The open dialogs: which one takes the input, what asks it to close, and the
//! focus it gives back.

use super::{FrameContext, HeldFocus, InteractionState, OpenDialog, UiRuntime};
use crate::ui::element::Element;
use crate::ui::events::UiInput;
use crate::ui::layout::takes_clicks;
use crate::ui::widgets::ElementId;

impl InteractionState {
    /// How many open dialogs lie under the dialog `id`.
    pub(in crate::ui) fn dialog_place(&self, id: &ElementId) -> usize {
        let place = self.dialogs.iter().position(|dialog| dialog.id == *id);
        place.unwrap_or(self.dialogs.len())
    }

    /// The dialog in front, which alone takes input.
    pub(super) fn top_dialog(&self) -> Option<&ElementId> {
        self.dialogs.last().map(|dialog| &dialog.id)
    }
}

impl UiRuntime {
    /// Compares the open dialogs to those in `root`. When that puts another
    /// dialog or none in front, returns what is to hold focus now.
    pub(super) fn refresh_dialogs(&mut self, root: &Element) -> Option<HeldFocus> {
        let mut in_tree = Vec::new();
        collect_dialogs(root, &mut in_tree);
        let top_before = self.state.top_dialog().cloned();
        let mut focus = HeldFocus {
            id: self.state.focused.clone(),
            visible: self.state.focus_visible,
        };
        // What a closed dialog gives back goes to the dialog in front of it.
        let mut given_back = None;
        for mut dialog in std::mem::take(&mut self.state.dialogs) {
            if let Some(focus) = given_back.take() {
                dialog.focus_before = focus;
            }
            if in_tree.contains(&&dialog.id) {
                self.state.dialogs.push(dialog);
            } else {
                given_back = Some(dialog.focus_before);
            }
        }
        focus = given_back.unwrap_or(focus);
        for id in in_tree {
            if !self.state.dialogs.iter().any(|dialog| dialog.id == *id) {
                let inside = HeldFocus {
                    id: None,
                    visible: focus.visible,
                };
                self.state.dialogs.push(OpenDialog {
                    id: id.clone(),
                    focus_before: std::mem::replace(&mut focus, inside),
                });
            }
        }
        (self.state.top_dialog() != top_before.as_ref()).then_some(focus)
    }

    /// Hands input over to what is in front after a dialog opened or closed.
    /// The player made the frame's keys and presses for what was there before, so
    /// they do nothing, and what the pointer held is let go of.
    pub(super) fn change_dialog(
        &mut self,
        focus: HeldFocus,
        input: &mut UiInput,
        frame: &mut FrameContext,
    ) {
        input.keyboard.clear();
        input.gamepad = Default::default();
        self.release(&[], frame);
        self.state.scroll_drag = None;
        self.state.slider_drag = None;
        self.state.pressed_outside = false;
        self.state.previous_input.pointer_down = input.pointer_down;

        let node = focus.id.as_ref().and_then(|id| frame.top.find(id));
        let node = node.filter(|node| takes_clicks(frame.top, node));
        self.set_focus(node.and_then(|node| node.id.clone()), focus.visible, frame);
        let in_dialog = self.state.top_dialog().is_some();
        if in_dialog && focus.visible && self.state.focused.is_none() {
            self.move_focus(false, frame);
        }
    }

    /// Asks for the dialog in front to be closed when the pointer goes down and
    /// comes back up outside it. `path` leads to the element under the pointer.
    pub(super) fn click_outside(
        &mut self,
        input: &UiInput,
        path: &[ElementId],
        frame: &mut FrameContext,
    ) {
        let in_view = input
            .pointer_position
            .is_some_and(|point| frame.viewport.contains(point));
        let outside = in_view && path.is_empty();
        if self.starts_press(input) {
            self.state.pressed_outside = outside;
        } else if !input.pointer_down && std::mem::take(&mut self.state.pressed_outside) && outside
        {
            self.request_close(frame);
        }
    }

    /// Asks the game to close the dialog in front, and returns whether there is
    /// one that can be closed.
    pub(super) fn request_close(&self, frame: &mut FrameContext) -> bool {
        let closable = frame.top.dialog.as_ref().is_some_and(|it| it.closable);
        frame.close_requested |= closable;
        closable
    }
}

/// The dialogs in `element`, each before those inside it.
fn collect_dialogs<'a>(element: &'a Element, found: &mut Vec<&'a ElementId>) {
    for child in &element.children {
        collect_dialogs(child, found);
    }
    for dialog in &element.dialogs {
        found.extend(&dialog.id);
        collect_dialogs(dialog, found);
    }
}
