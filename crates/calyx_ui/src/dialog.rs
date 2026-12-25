//! Dialogs: a panel above the rest of the HUD that keeps input to itself until
//! the game closes it.

use super::element::Element;
use super::geometry::UiRect;
use super::layout::LayoutNode;
use super::paint::PaintCommand;
use super::popover::PopoverRole;
use super::style::UiColor;
use super::theme::WidgetKind;
use super::widgets::{ElementId, UiLayoutKind, UiWidget};

/// A [`panel`](super::panel) in the middle of the view, in front of the HUD of
/// every component. It dims what is under it and keeps the pointer and keyboard
/// focus to itself. A dialog that opens later lies in front of it.
///
/// It is open for as long as it is in the tree, and can be a child of any
/// element: it takes no space there. Escape, a click outside it and B on a
/// gamepad ask the game to close it, which
/// `Input::hud_close_requested`
/// reports. Focus then returns to where it was.
///
/// `anchor` and `offset` place it elsewhere in the view.
///
/// ```ignore
/// // build_hud
/// column().child(menu).children(self.quitting.then(|| {
///     Dialog::new("quit").build().children([
///         text("Quit the match?").text_style(theme.text.title),
///         button("Quit").id("quit-yes").look(theme.buttons.destructive),
///     ])
/// }))
///
/// // update
/// if input.hud_close_requested("quit") {
///     self.quitting = false;
/// }
/// ```
#[derive(Clone, Debug)]
pub struct Dialog {
    id: ElementId,
    widget: DialogWidget,
}

impl Dialog {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            widget: DialogWidget { closable: true },
        }
    }

    /// Whether Escape, a click outside and B on a gamepad ask the game to close
    /// the dialog. They do unless this says otherwise.
    pub fn closable(mut self, value: bool) -> Self {
        self.widget.closable = value;
        self
    }

    /// The dialog as an element, which takes the children to show.
    pub fn build(self) -> Element {
        Element::new(self.widget)
            .kind(WidgetKind::Dialog)
            .id(self.id)
            .tab_stop(false)
    }
}

/// The widget of a [`Dialog`].
#[derive(Clone, Debug, PartialEq)]
pub struct DialogWidget {
    pub closable: bool,
}

impl UiWidget for DialogWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Column
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}

    fn dialog(&self) -> Option<&DialogWidget> {
        Some(self)
    }
}

/// How a dialog or a popover lies over the view.
#[derive(Clone, Debug, PartialEq)]
pub struct DialogLayout {
    /// The view, which a dialog dims. A popover has a transparent `dim`.
    pub view: UiRect,
    pub dim: UiColor,
    pub closable: bool,
    /// What kind of popover it is, when it is no dialog.
    pub popover: Option<PopoverRole>,
    /// How many of the open dialogs and popovers lie under it.
    pub(super) place: usize,
}

#[cfg(test)]
mod tests;
