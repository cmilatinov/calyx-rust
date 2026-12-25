//! The items of an open menu and its submenus: which submenu is open, and what
//! the pointer, the arrows and Enter do.

use super::{FrameContext, InteractionState, UiRuntime};
use crate::element::Element;
use crate::events::{UiInput, UiKey};
use crate::gamepad::GamepadDirection;
use crate::popover::PopoverRole;
use crate::theme::WidgetKind;
use crate::widgets::ElementId;

/// How many seconds the pointer is over an item before the submenus change, so
/// that it can cross other items on its way into one.
const SUBMENU_DELAY: f32 = 0.2;

/// What the runtime keeps of the open menu.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct MenuState {
    /// The open submenus, each in the one before it.
    pub(super) submenus: Vec<ElementId>,
    /// The item under the pointer, and for how many seconds it has been.
    hover: Option<(ElementId, f32)>,
    /// Whether keys or a gamepad moved through the items since the pointer last
    /// moved. The item under the pointer is then not marked.
    pub(super) by_keys: bool,
}

/// Whether the frame's other keys still reach the menu after one.
pub(super) enum MenuKey {
    NotForMenu,
    Taken,
    /// Another menu is in front from the next frame on.
    ChangesMenu,
}

impl InteractionState {
    /// Whether the popover or dialog `element` shows. Only a submenu can be in
    /// the tree and closed.
    pub(crate) fn is_open(&self, element: &Element) -> bool {
        let popover = element.widget.popover();
        let submenu = popover.is_some_and(|popover| popover.role == PopoverRole::Submenu);
        let id = element.id.as_ref();
        !submenu || id.is_some_and(|id| self.menu.submenus.contains(id))
    }

    /// Whether the submenu of the menu item `element` is open.
    pub(crate) fn opened_submenu(&self, element: &Element) -> bool {
        // Most elements hold nothing.
        let submenu = submenu_of(element);
        submenu.is_some_and(|id| self.menu.submenus.contains(id))
    }
}

/// The submenu of a menu item.
fn submenu_of(element: &Element) -> Option<&ElementId> {
    let submenu = element.dialogs.first()?;
    let role = submenu.widget.popover()?.role;
    submenu.id.as_ref().filter(|_| role == PopoverRole::Submenu)
}

impl<'a> FrameContext<'a> {
    /// Whether the layer in front is a menu.
    pub(super) fn in_menu(&self) -> bool {
        let dialog = self.top.dialog.as_ref();
        let role = dialog.and_then(|dialog| dialog.popover);
        role.is_some_and(|role| role != PopoverRole::Panel)
    }

    /// The menu item `id`, and how many submenus lead to it.
    fn menu_item(&self, id: &ElementId) -> Option<(&'a Element, usize)> {
        let item = self.root.find(id);
        let item = item.filter(|item| item.kind == WidgetKind::MenuItem)?;
        // A menu also finds what is in its submenus, so the nearest one counts.
        let layer = self.layers.iter().position(|it| it.find(id).is_some())?;
        Some((item, self.layers.len() - 1 - layer))
    }
}

impl UiRuntime {
    /// Lets the item under the pointer, the last of `path`, hold focus without a
    /// mark, so that the arrows go on from there. Once the pointer rests on it, its
    /// submenu opens and those of other items close.
    pub(super) fn hover_menu(
        &mut self,
        input: &UiInput,
        path: &[ElementId],
        frame: &mut FrameContext,
    ) {
        if !frame.in_menu() || self.state.menu.by_keys {
            self.state.menu.hover = None;
            return;
        }
        let under = path.last();
        let Some((id, item)) = under.and_then(|id| Some((id, frame.menu_item(id)?.0))) else {
            self.state.menu.hover = None;
            return;
        };
        let in_front = frame.top.find(id).is_some();
        if in_front && !item.disabled && self.state.focused.as_ref() != Some(id) {
            self.set_focus(Some(id.clone()), false, frame);
        }
        let before = self.state.menu.hover.take();
        let time = before.filter(|(over, _)| over == id);
        let time = time.map_or(0.0, |(_, time)| time + input.delta_time.max(0.0));
        self.state.menu.hover = Some((id.clone(), time));
        if time >= SUBMENU_DELAY {
            self.show_submenu(id, frame);
        }
    }

    /// Opens the submenu of the item `id` and closes those that do not lead to it.
    /// Returns whether it has one.
    fn show_submenu(&mut self, id: &ElementId, frame: &FrameContext) -> bool {
        let Some((item, depth)) = frame.menu_item(id) else {
            return false;
        };
        let submenu = submenu_of(item).filter(|_| !item.disabled);
        let open = &mut self.state.menu.submenus;
        if submenu.is_some() && open.get(depth) == submenu {
            open.truncate(depth + 1);
        } else {
            open.truncate(depth);
            open.extend(submenu.cloned());
        }
        submenu.is_some()
    }

    /// Closes the submenu in front, and returns whether there is one.
    pub(super) fn close_submenu(&mut self, frame: &FrameContext) -> bool {
        let submenus = frame.layers.len() - 1;
        if submenus == 0 {
            return false;
        }
        self.state.menu.submenus.truncate(submenus - 1);
        self.state.menu.by_keys = true;
        // A pointer still on its item has to rest there again to open it.
        self.state.menu.hover = None;
        true
    }

    /// What `key` does in a menu.
    pub(super) fn menu_key(&mut self, key: UiKey, frame: &mut FrameContext) -> MenuKey {
        if !frame.in_menu() {
            return MenuKey::NotForMenu;
        }
        let direction = match key {
            UiKey::ArrowUp => GamepadDirection::Up,
            UiKey::ArrowDown => GamepadDirection::Down,
            UiKey::ArrowLeft => GamepadDirection::Left,
            UiKey::ArrowRight => GamepadDirection::Right,
            UiKey::Enter | UiKey::Space => {
                // Also on an item that only the pointer marks, while it is there.
                let focused = self.state.focused.as_ref();
                let hovered = focused.is_some_and(|id| self.state.hovered.contains(id));
                if !hovered && !self.state.focus_visible {
                    return MenuKey::Taken;
                }
                self.mark_by_keys();
                self.click_focused(frame);
                return MenuKey::ChangesMenu;
            }
            _ => return MenuKey::NotForMenu,
        };
        if self.steer_menu(direction, frame) {
            MenuKey::ChangesMenu
        } else {
            MenuKey::Taken
        }
    }

    /// Moves through the items with Up and Down, wrapping around, into the focused
    /// item's submenu with Right and out of a submenu with Left. Returns whether a
    /// submenu opened or closed.
    pub(super) fn steer_menu(
        &mut self,
        direction: GamepadDirection,
        frame: &mut FrameContext,
    ) -> bool {
        self.mark_by_keys();
        match direction {
            GamepadDirection::Up => self.move_focus(true, frame),
            GamepadDirection::Down => self.move_focus(false, frame),
            GamepadDirection::Left => return self.close_submenu(frame),
            GamepadDirection::Right => {
                let focused = self.state.focused.clone();
                return focused.is_some_and(|id| self.show_submenu(&id, frame));
            }
        }
        false
    }

    fn mark_by_keys(&mut self) {
        self.state.menu.by_keys = true;
        self.state.focus_visible = self.state.focused.is_some();
    }

    /// Opens the submenu of a clicked item, or asks the game to close the menu
    /// when the item has none.
    pub(super) fn pick_menu_item(&mut self, frame: &mut FrameContext) {
        if !frame.in_menu() {
            return;
        }
        let responses = frame.responses.iter();
        let clicked = responses.filter(|(_, response)| response.clicked);
        let mut clicked = clicked.map(|(id, _)| id);
        let item = clicked.find(|id| frame.menu_item(id).is_some()).cloned();
        let Some(id) = item else {
            return;
        };
        frame.close_requested |= !self.show_submenu(&id, frame);
    }
}
