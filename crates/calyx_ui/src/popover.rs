//! Popovers: a panel beside an element or at a point of the view, in front of
//! everything, until the game closes it.

use super::element::Element;
use super::geometry::UiPoint;
use super::layout::LayoutNode;
use super::paint::PaintCommand;
use super::theme::WidgetKind;
use super::widgets::{ElementId, UiLayoutKind, UiWidget};

/// The side of its element a popover opens on. It opens on the opposite side
/// when only that one has room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PopoverSide {
    #[default]
    Below,
    Above,
    Right,
    Left,
}

/// A column in the theme's `popover` look beside the element it is a child of. It
/// takes no space there, stays inside the view and lies in front of the HUD of
/// every component and the dialogs open before it. It dims nothing.
///
/// It is open for as long as it is in the tree, as a [`Dialog`](super::Dialog)
/// is, and keeps the pointer and keyboard focus to itself. Escape, B on a gamepad
/// and a press outside it ask the game to close it, which
/// `Input::hud_close_requested` reports. That press does nothing else. Focus then
/// returns to where it was.
///
/// ```ignore
/// // build_hud
/// button("Filter").id("filter").children(self.filtering.then(|| {
///     Popover::new("filter-options").build().children(options)
/// }))
///
/// // update
/// if input.hud_clicked("filter") {
///     self.filtering = true;
/// }
/// if input.hud_close_requested("filter-options") {
///     self.filtering = false;
/// }
/// ```
#[derive(Clone, Debug)]
pub struct Popover {
    id: ElementId,
    widget: PopoverWidget,
}

impl Popover {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            widget: PopoverWidget {
                side: PopoverSide::default(),
                at: None,
                role: PopoverRole::Panel,
            },
        }
    }

    /// The side it opens on when that has room. It is below its element unless
    /// this says otherwise.
    pub fn side(mut self, side: PopoverSide) -> Self {
        self.widget.side = side;
        self
    }

    /// Opens it at `point` in place of beside its element, such as where a right
    /// click landed. The point is in points of the view, as
    /// `Input::hud_right_clicked` gives it.
    pub fn at(mut self, point: UiPoint) -> Self {
        self.widget.at = Some(point);
        self
    }

    pub(super) fn role(mut self, role: PopoverRole) -> Self {
        self.widget.role = role;
        self
    }

    /// The popover as an element, which takes the children to show.
    pub fn build(self) -> Element {
        let kind = match self.widget.role {
            PopoverRole::Panel | PopoverRole::Options => WidgetKind::Popover,
            PopoverRole::Menu | PopoverRole::Submenu => WidgetKind::Menu,
        };
        Element::new(self.widget)
            .kind(kind)
            .id(self.id)
            .tab_stop(false)
    }
}

/// How the runtime treats a popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopoverRole {
    /// The game decides whether it is open and what is in it.
    Panel,
    /// The game decides whether it is open. The arrows move through its items.
    Menu,
    /// The game decides whether it is open. It is as wide as its element or wider, and
    /// the arrows mark one of its options, also while the player types. See
    /// [`OptionList`](super::OptionList).
    Options,
    /// As a menu, but the runtime decides whether it is open. The menu that holds
    /// it takes the pointer too.
    Submenu,
}

impl PopoverRole {
    pub(super) fn is_menu(self) -> bool {
        matches!(self, Self::Menu | Self::Submenu)
    }
}

/// The widget of a [`Popover`].
#[derive(Clone, Debug, PartialEq)]
pub struct PopoverWidget {
    pub side: PopoverSide,
    pub at: Option<UiPoint>,
    pub role: PopoverRole,
}

impl UiWidget for PopoverWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Column
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}

    fn popover(&self) -> Option<&PopoverWidget> {
        Some(self)
    }
}

#[cfg(test)]
mod tests;
