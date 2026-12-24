//! A row of a list: something in front, the main content and something at the
//! end.

use super::element::{container, row, Element};
use super::style::UiLength;
use super::theme::WidgetKind;

/// A row of a list, in the theme's `list_row` look. The main content takes the
/// space between the leading and the trailing content.
///
/// The row takes clicks once it has an id. A button inside it needs
/// [`Element::stop_going_up`] only when the game reads the row's clicks from
/// its pointer events; [`Input::hud_clicked`](crate::input::Input::hud_clicked)
/// never reports the button's clicks as the row's.
///
/// ```ignore
/// ListRow::new(text(&server.name))
///     .leading(image("icons/server").width(UiLength::Px(24.0)).height(UiLength::Px(24.0)))
///     .trailing(button("Join").id("join"))
///     .build()
///     .id("server")
///     .width(UiLength::Fill)
///     .selected(self.selected == server.id)
/// ```
pub struct ListRow {
    leading: Option<Element>,
    main: Element,
    trailing: Option<Element>,
}

impl ListRow {
    pub fn new(main: Element) -> Self {
        Self {
            leading: None,
            main,
            trailing: None,
        }
    }

    /// Goes before the main content, such as an icon or a place.
    pub fn leading(mut self, content: Element) -> Self {
        self.leading = Some(content);
        self
    }

    /// Goes at the end of the row, such as a count or a [`row`] of buttons.
    pub fn trailing(mut self, content: Element) -> Self {
        self.trailing = Some(content);
        self
    }

    /// The row as an element.
    pub fn build(self) -> Element {
        let main = container().width(UiLength::Fill).child(self.main);
        row()
            .kind(WidgetKind::ListRow)
            .children(self.leading)
            .child(main)
            .children(self.trailing)
    }
}

#[cfg(test)]
mod tests;
