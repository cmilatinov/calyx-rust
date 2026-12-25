//! A color as a button and as a small box.

use super::color_picker::format_hex;
use super::context::UiContext;
use super::element::Element;
use super::field_button::FieldButton;
use super::geometry::UiSize;
use super::gradient::RoundedBox;
use super::layout::LayoutNode;
use super::paint::PaintCommand;
use super::style::{Style, UiColor};
use super::theme::WidgetKind;
use super::widgets::{ElementId, UiWidget};

/// The side of a color's box in font sizes, which is the height of a line of text.
const SWATCH_SIDE: f32 = 1.2;
/// How many squares of the checkerboard behind a color fit along its box.
const SWATCH_SQUARES: f32 = 4.0;

/// A button that shows a color and its hex value. The game opens a
/// [`ColorPicker`](super::ColorPicker) from it when it is clicked:
///
/// ```ignore
/// // build_hud
/// ColorField::new("tint", self.tint).build().children(self.picking.then(|| {
///     ColorPicker::new("tint-picker", self.tint).build(ui)
/// }))
///
/// // update
/// if input.hud_clicked("tint") {
///     self.picking = true;
/// }
/// if let Some(tint) = input.hud_color("tint-picker") {
///     self.tint = tint;
/// }
/// if input.hud_close_requested("tint-picker") {
///     self.picking = false;
/// }
/// ```
pub struct ColorField {
    id: ElementId,
    color: UiColor,
}

impl ColorField {
    pub fn new(id: impl Into<ElementId>, color: UiColor) -> Self {
        Self {
            id: id.into(),
            color,
        }
    }

    /// The field as an element with the look the theme has for buttons.
    pub fn build(self) -> Element {
        FieldButton {
            leading: Some(color_swatch(self.color)),
            label: format_hex(self.color),
            placeholder: String::new(),
            arrow: false,
        }
        .build()
        .id(self.id)
    }
}

/// A small box filled with `color`, as high as a line of text. A color that is not
/// opaque lies over a checkerboard.
pub fn color_swatch(color: UiColor) -> Element {
    Element::new(ColorSwatchWidget { color }).kind(WidgetKind::ColorSwatch)
}

struct ColorSwatchWidget {
    color: UiColor,
}

impl UiWidget for ColorSwatchWidget {
    fn content_size(&self, _ui: &UiContext, style: &Style, _max: UiSize) -> UiSize {
        let side = style.font_size * SWATCH_SIDE;
        UiSize::new(side, side)
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        let (rect, radius) = (node.rect, node.style.radius);
        if self.color.a < u8::MAX {
            let square = (rect.height() / SWATCH_SQUARES).max(1.0);
            commands.push(RoundedBox::of(node).checkerboard(square));
        }
        commands.push(PaintCommand::FillRect {
            rect,
            color: self.color.with_alpha(node.style.opacity),
            radius,
        });
    }
}

#[cfg(test)]
mod tests;
