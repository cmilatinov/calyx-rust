//! Checkboxes and radio buttons: a box with a mark and a label beside it. The
//! game holds which are on and changes them when they are clicked.

use super::context::UiContext;
use super::element::Element;
use super::geometry::{EdgeInsets, UiPoint, UiRect, UiSize};
use super::layout::LayoutNode;
use super::paint::PaintCommand;
use super::style::{Style, UiColor};
use super::theme::WidgetKind;
use super::widgets::{text_paint, text_size, UiWidget};

/// The side of the box in font sizes, which is the height of a line of text.
const BOX_SIDE: f32 = 1.2;
/// How far the dot of a radio button lies inside its circle, in sides of it.
const DOT_INSET: f32 = 0.25;
/// The outline of a check mark, in sides of its box: from the left end down to
/// the corner, up to the right end, and back along the upper edge.
const CHECK_MARK: [(f32, f32); 6] = [
    (0.18, 0.54),
    (0.41, 0.77),
    (0.82, 0.32),
    (0.72, 0.22),
    (0.41, 0.56),
    (0.28, 0.43),
];
const CHECK_MARK_TRIANGLES: [u32; 12] = [0, 1, 4, 0, 4, 5, 1, 2, 3, 1, 3, 4];

/// An option that is on or off. It takes clicks once it has an id, anywhere on
/// its box or its label. A click changes nothing by itself: the game changes the
/// value it passes. The theme's `toggle` look colors it.
///
/// ```ignore
/// // build_hud
/// checkbox("V-sync", self.vsync).id("vsync")
///
/// // update
/// if input.hud_clicked("vsync") {
///     self.vsync = !self.vsync;
/// }
/// ```
pub fn checkbox(label: impl Into<String>, checked: bool) -> Element {
    toggle(label.into(), checked, Mark::Check)
}

/// One of several options, of which the game passes `true` to the chosen one. It
/// is otherwise as a [`checkbox`].
///
/// ```ignore
/// // build_hud
/// column().gap(8.0).children(Quality::ALL.map(|quality| {
///     radio_button(quality.label(), self.quality == quality).id(quality.id())
/// }))
///
/// // update
/// for quality in Quality::ALL {
///     if input.hud_clicked(quality.id()) {
///         self.quality = quality;
///     }
/// }
/// ```
pub fn radio_button(label: impl Into<String>, chosen: bool) -> Element {
    toggle(label.into(), chosen, Mark::Dot)
}

fn toggle(label: String, on: bool, mark: Mark) -> Element {
    let kind = match mark {
        Mark::Check => WidgetKind::Checkbox,
        Mark::Dot => WidgetKind::RadioButton,
    };
    Element::new(ToggleWidget { label, on, mark })
        .kind(kind)
        .selected(on)
}

#[derive(Clone, Copy)]
enum Mark {
    Check,
    Dot,
}

/// A check mark in the square `rect`.
pub(super) fn check_mark(rect: UiRect, color: UiColor) -> PaintCommand {
    let side = rect.width();
    PaintCommand::FillTriangleMesh {
        points: CHECK_MARK
            .map(|(x, y)| UiPoint::new(rect.min.x + x * side, rect.min.y + y * side))
            .to_vec(),
        indices: CHECK_MARK_TRIANGLES.to_vec(),
        color,
    }
}

struct ToggleWidget {
    label: String,
    on: bool,
    mark: Mark,
}

impl ToggleWidget {
    /// The width in front of the label.
    fn label_start(&self, style: &Style) -> f32 {
        let gap = if self.label.is_empty() {
            0.0
        } else {
            style.gap
        };
        style.font_size * BOX_SIDE + gap
    }
}

impl UiWidget for ToggleWidget {
    fn content_size(&self, ui: &UiContext, style: &Style, max: UiSize) -> UiSize {
        let start = self.label_start(style);
        let label = text_size(ui, style, &self.label, (max.width - start).max(0.0));
        UiSize::new(
            start + label.width,
            label.height.max(style.font_size * BOX_SIDE),
        )
    }

    fn box_rect(&self, node: &LayoutNode) -> UiRect {
        let content = node.content_rect;
        let side = (node.style.font_size * BOX_SIDE)
            .min(content.width())
            .min(content.height());
        let (_, y) = node.style.text_anchor.fraction();
        let top = content.min.y + y * (content.height() - side);
        UiRect::from_min_size(UiPoint::new(content.min.x, top), UiSize::new(side, side))
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        let style = &node.style;
        if self.on {
            let rect = self.box_rect(node);
            let color = style.border.color.with_alpha(style.opacity);
            commands.push(match self.mark {
                Mark::Check => check_mark(rect, color),
                Mark::Dot => PaintCommand::FillRect {
                    rect: rect.inset(EdgeInsets::all(rect.width() * DOT_INSET)),
                    color,
                    radius: style.radius,
                },
            });
        }
        let content = node.content_rect;
        let left = (content.min.x + self.label_start(style)).min(content.max.x);
        let label = UiRect {
            min: UiPoint::new(left, content.min.y),
            ..content
        };
        commands.push(text_paint(style, label, &self.label));
    }
}

#[cfg(test)]
mod tests;
