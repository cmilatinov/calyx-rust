//! The open dialogs and popovers: which one takes the input, what asks it to
//! close, and the focus it gives back.

use super::{FrameContext, HeldFocus, InteractionState, OpenDialog, UiRuntime};
use crate::element::Element;
use crate::events::UiInput;
use crate::layout::{takes_clicks, LayoutNode};
use crate::popover::PopoverRole;
use crate::widgets::ElementId;

impl InteractionState {
    /// How many open dialogs and popovers lie under the one with `id`.
    pub(crate) fn dialog_place(&self, id: &ElementId) -> usize {
        let place = self.dialogs.iter().position(|dialog| dialog.id == *id);
        place.unwrap_or(self.dialogs.len())
    }

    /// The dialog or popover in front, which alone takes input.
    pub(super) fn top_dialog(&self) -> Option<&ElementId> {
        self.dialogs.last().map(|dialog| &dialog.id)
    }

    /// The parts of `layout` that take the pointer, from the front: what is in
    /// front, and under a submenu the menus that lead to it.
    pub(super) fn input_layers<'a>(&self, layout: &'a LayoutNode) -> Vec<&'a LayoutNode> {
        let mut layers = Vec::new();
        for dialog in self.dialogs.iter().rev() {
            layers.extend(layout.find(&dialog.id));
            if !dialog.submenu {
                break;
            }
        }
        if layers.is_empty() {
            layers.push(layout);
        }
        layers
    }

    /// The dialog or popover in front of those the game opened.
    fn top_of_game(&self) -> Option<&ElementId> {
        let mut dialogs = self.dialogs.iter().rev();
        let dialog = dialogs.find(|dialog| !dialog.submenu);
        dialog.map(|dialog| &dialog.id)
    }
}

/// Another dialog or popover, or none, is in front since the last frame.
pub(super) struct DialogChange {
    /// What is to hold focus now.
    focus: HeldFocus,
    /// Whether only submenus opened or closed. The player saw that in the last
    /// frame already.
    only_submenus: bool,
    /// Whether what is in front now just opened.
    opened: bool,
}

impl UiRuntime {
    /// Compares the open dialogs and popovers to those in `root`, and returns the
    /// change when that puts another one or none in front.
    pub(super) fn refresh_dialogs(&mut self, root: &Element) -> Option<DialogChange> {
        let mut in_tree = Vec::new();
        self.state.collect_dialogs(root, &mut in_tree);
        let submenus = &mut self.state.menu.submenus;
        submenus.retain(|id| in_tree.iter().any(|(open, _)| *open == id));
        let game_before = self.state.top_of_game().cloned();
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
            if in_tree.iter().any(|(id, _)| **id == dialog.id) {
                self.state.dialogs.push(dialog);
            } else {
                given_back = Some(dialog.focus_before);
            }
        }
        focus = given_back.unwrap_or(focus);
        let kept = self.state.dialogs.len();
        for (id, menu_item) in in_tree {
            if !self.state.dialogs.iter().any(|dialog| dialog.id == *id) {
                let inside = HeldFocus {
                    id: None,
                    visible: focus.visible,
                };
                // The pointer opens a submenu whatever holds focus.
                if let Some(item) = menu_item {
                    focus.id = Some(item.clone());
                }
                self.state.dialogs.push(OpenDialog {
                    id: id.clone(),
                    submenu: menu_item.is_some(),
                    focus_before: std::mem::replace(&mut focus, inside),
                });
            }
        }
        (self.state.top_dialog() != top_before.as_ref()).then(|| DialogChange {
            focus,
            only_submenus: self.state.top_of_game() == game_before.as_ref(),
            opened: self.state.dialogs.len() > kept,
        })
    }

    /// Hands input over to what is in front after a dialog or popover opened or
    /// closed. The player made the frame's keys and presses for what was there
    /// before, so they do nothing, and what the pointer held is let go of. An option
    /// list that opened gets the keys, as players type right after they open one.
    pub(super) fn change_dialog(
        &mut self,
        change: DialogChange,
        input: &mut UiInput,
        frame: &mut FrameContext,
    ) {
        let DialogChange {
            mut focus,
            only_submenus,
            opened,
        } = change;
        if only_submenus {
            // What opened or closed the submenu, keys or the pointer, also marks the
            // item that has focus next.
            focus.visible = self.state.menu.by_keys;
        } else {
            if !opened || frame.option_list().is_none() {
                input.keyboard.clear();
            }
            input.gamepad = Default::default();
            self.release(&[], frame);
            self.state.scroll_drag = None;
            self.state.slider_drag = None;
            self.state.split_drag = None;
            self.cancel_drag(frame);
            self.drop_value_drags(frame);
            self.state.pressed_outside = false;
            self.state.previous_input.pointer_down = input.pointer_down;
            self.state.right_pressed = None;
            // The right press that closed a popover goes on to what is there now. A
            // quick one is already up again, and goes down for this frame only.
            let goes_on = std::mem::take(&mut self.state.right_pressed_outside);
            input.secondary_down |= goes_on;
            self.state.previous_input.secondary_down = input.secondary_down && !goes_on;
        }
        self.state.menu.by_keys = focus.visible;

        let node = focus.id.as_ref().and_then(|id| frame.top.find(id));
        let node = node.filter(|node| takes_clicks(frame.top, node));
        self.set_focus(node.and_then(|node| node.id.clone()), focus.visible, frame);
        let in_dialog = self.state.top_dialog().is_some();
        if in_dialog && focus.visible && self.state.focused.is_none() {
            self.move_focus(false, frame);
        }
    }

    /// Asks for the dialog in front to be closed when the pointer goes down and
    /// comes back up outside it, and for a popover as soon as either button goes
    /// down there. A menu closes with its submenus. `path` leads to the element under the pointer.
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
        let dialog = frame.top.dialog.as_ref();
        if dialog.is_some_and(|dialog| dialog.popover.is_some()) {
            let right = self.starts_right_press(input);
            // One that did not close the popover is over once the button is up.
            self.state.right_pressed_outside &= input.secondary_down;
            if outside && (right || self.starts_press(input)) {
                self.state.right_pressed_outside = right;
                frame.close_requested = true;
            }
        } else if self.starts_press(input) {
            self.state.pressed_outside = outside;
        } else if !input.pointer_down && std::mem::take(&mut self.state.pressed_outside) && outside
        {
            self.request_close(frame);
        }
    }

    /// Closes the submenu in front, or asks the game to close the dialog or popover
    /// there. Returns whether there is one that can be closed.
    pub(super) fn request_close(&mut self, frame: &mut FrameContext) -> bool {
        if self.close_submenu(frame) {
            return true;
        }
        let closable = frame.top.dialog.as_ref().is_some_and(|it| it.closable);
        frame.close_requested |= closable;
        closable
    }
}

impl InteractionState {
    /// The open dialogs and popovers in `element`, each before those inside it, and
    /// the menu item of each that is a submenu.
    fn collect_dialogs<'a>(
        &self,
        element: &'a Element,
        found: &mut Vec<(&'a ElementId, Option<&'a ElementId>)>,
    ) {
        for child in &element.children {
            self.collect_dialogs(child, found);
        }
        for dialog in element.dialogs.iter().filter(|it| self.is_open(it)) {
            let popover = dialog.widget.popover();
            let submenu = popover.is_some_and(|it| it.role == PopoverRole::Submenu);
            let menu_item = element.id.as_ref().filter(|_| submenu);
            found.extend(dialog.id.as_ref().map(|id| (id, menu_item)));
            self.collect_dialogs(dialog, found);
        }
    }
}
