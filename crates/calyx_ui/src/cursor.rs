//! The mouse cursor an element shows while the pointer is over it.

use super::theme::WidgetKind;

/// A mouse cursor. The backend shows the platform's cursor for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiCursor {
    Arrow,
    /// For something to click.
    Hand,
    /// For text to edit or select.
    Text,
    ResizeHorizontal,
    ResizeVertical,
    /// For something to drag.
    Grab,
    /// For something being dragged.
    Grabbing,
    NotAllowed,
}

impl WidgetKind {
    /// The cursor of an enabled widget of this kind that sets none itself.
    pub(super) fn cursor(self) -> Option<UiCursor> {
        match self {
            Self::Button
            | Self::IconButton
            | Self::ListRow
            | Self::MenuItem
            | Self::Checkbox
            | Self::RadioButton
            | Self::Slider
            | Self::FieldButton
            | Self::Option
            | Self::ColorPart => Some(UiCursor::Hand),
            Self::TextField => Some(UiCursor::Text),
            Self::NumberField => Some(UiCursor::ResizeHorizontal),
            Self::Plain
            | Self::Panel
            | Self::Dialog
            | Self::Popover
            | Self::Menu
            | Self::MenuSeparator
            | Self::Tooltip
            | Self::Split
            | Self::SplitLine
            | Self::ColorSwatch => None,
        }
    }
}

#[cfg(test)]
mod tests;
