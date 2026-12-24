//! Text that gets smaller to fit its width.

use super::context::UiContext;
use super::element::Element;
use super::geometry::UiSize;
use super::layout::LayoutNode;
use super::paint::PaintCommand;
use super::style::{Anchor, Style};
use super::widgets::{text_paint, text_size, UiWidget};

/// How far text may be wider than its space and still fit, which leaves
/// rounding out.
const FIT_EPSILON: f32 = 0.01;

/// One line of [`text`](super::text) that gets smaller when it is wider than its element, down to
/// `min_size`. If it is still too wide then, it ends in an ellipsis. It keeps the height of its
/// full size, so the elements around it do not move.
///
/// ```ignore
/// fitted_text(&player.name, 11.0).font_size(18.0).width(UiLength::Px(140.0))
/// ```
pub fn fitted_text(value: impl Into<String>, min_size: f32) -> Element {
    Element::new(FittedTextWidget {
        text: value.into(),
        min_size,
    })
    .text_anchor(Anchor::CenterLeft)
}

/// The widget of [`fitted_text`].
pub struct FittedTextWidget {
    pub text: String,
    pub min_size: f32,
}

impl UiWidget for FittedTextWidget {
    fn content_size(&self, ui: &UiContext, style: &Style, max: UiSize) -> UiSize {
        text_size(ui, style, &self.text, max.width)
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        commands.push(text_paint(&node.style, node.content_rect, &self.text));
    }

    fn min_font_size(&self) -> Option<f32> {
        Some(self.min_size)
    }
}

/// Lowers the font size of `style` until the content of `widget` is no wider than `room`, or the
/// size is `min`.
///
/// Fonts are drawn at whole pixel sizes, so widths do not follow the font size exactly. Each round
/// measures once and goes at least one point of the view down, to the size the last width asks
/// for. That takes one to four rounds, and now and then ends a point below the largest size that
/// fits.
pub(super) fn shrink_to_fit(
    widget: &dyn UiWidget,
    ui: &UiContext,
    style: &mut Style,
    room: UiSize,
    min: f32,
) {
    while style.font_size > min {
        let needed = widget.content_size(ui, style, room).width;
        if needed <= room.width + FIT_EPSILON {
            return;
        }
        let points = style.font_size * ui.scale();
        let fitting = (points * room.width / needed).round().min(points - 1.0);
        style.font_size = (fitting / ui.scale()).max(min);
    }
}

#[cfg(test)]
mod tests;
