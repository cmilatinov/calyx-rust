//! Buttons: a label, an icon or both, in the look of a button role.

use super::context::UiContext;
use super::element::Element;
use super::geometry::{UiPoint, UiRect, UiSize};
use super::layout::LayoutNode;
use super::paint::PaintCommand;
use super::style::Style;
use super::theme::WidgetKind;
use super::widgets::{text_paint, text_size, UiWidget};

/// The side of an icon in font sizes, which is the height of a line of text.
const ICON_SIDE: f32 = 1.2;

/// A label with the text styles of [`text`](super::text). It has the theme's look of a
/// secondary button unless [`Element::look`] gives it another, and takes clicks once it has an
/// id. [`Element::disabled`] keeps clicks and focus from it.
///
/// ```ignore
/// button("Play").id("play").look(ui.theme().buttons.primary)
/// ```
pub fn button(label: impl Into<String>) -> Element {
    Element::new(ButtonWidget {
        icon: None,
        label: Some(label.into()),
    })
    .kind(WidgetKind::Button)
}

/// A [`button`] with only an icon, the texture asset `icon` names as in [`image`](super::image).
/// The text color of the button's look tints it, so draw icons in white. It is as large as a
/// line of the button's font.
///
/// ```ignore
/// icon_button("icons/close").id("close")
/// ```
pub fn icon_button(icon: impl Into<String>) -> Element {
    Element::new(ButtonWidget {
        icon: Some(icon.into()),
        label: None,
    })
    .kind(WidgetKind::IconButton)
}

/// A [`button`] with an icon before its label, the element's `gap` apart. In a button wider than
/// both, the icon stays at the left and `text_anchor` places the label in the rest.
///
/// ```ignore
/// labeled_icon_button("icons/save", "Save").id("save")
/// ```
pub fn labeled_icon_button(icon: impl Into<String>, label: impl Into<String>) -> Element {
    Element::new(ButtonWidget {
        icon: Some(icon.into()),
        label: Some(label.into()),
    })
    .kind(WidgetKind::Button)
}

/// The widget of [`button`], [`icon_button`] and [`labeled_icon_button`].
pub struct ButtonWidget {
    pub icon: Option<String>,
    pub label: Option<String>,
}

impl ButtonWidget {
    /// The width in front of the label.
    fn label_start(&self, style: &Style) -> f32 {
        match self.icon {
            Some(_) => style.font_size * ICON_SIDE + style.gap,
            None => 0.0,
        }
    }
}

impl UiWidget for ButtonWidget {
    fn content_size(&self, ui: &UiContext, style: &Style, max: UiSize) -> UiSize {
        let side = match self.icon {
            Some(_) => style.font_size * ICON_SIDE,
            None => 0.0,
        };
        let Some(label) = &self.label else {
            return UiSize::new(side, side);
        };
        let start = self.label_start(style);
        let label = text_size(ui, style, label, (max.width - start).max(0.0));
        UiSize::new(start + label.width, label.height.max(side))
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        let (style, rect) = (&node.style, node.content_rect);
        if let Some(icon) = &self.icon {
            let side = (style.font_size * ICON_SIDE)
                .min(rect.width())
                .min(rect.height());
            let (x, y) = style.text_anchor.fraction();
            let x = if self.label.is_some() { 0.0 } else { x };
            let min = UiPoint::new(
                rect.min.x + x * (rect.width() - side),
                rect.min.y + y * (rect.height() - side),
            );
            commands.push(PaintCommand::Image {
                rect: UiRect::from_min_size(min, UiSize::new(side, side)),
                texture: icon.clone(),
                tint: style.text_color.with_alpha(style.opacity),
                radius: Default::default(),
            });
        }
        if let Some(label) = &self.label {
            let left = (rect.min.x + self.label_start(style)).min(rect.max.x);
            let rect = UiRect {
                min: UiPoint::new(left, rect.min.y),
                ..rect
            };
            commands.push(text_paint(style, rect, label));
        }
    }
}

#[cfg(test)]
mod tests;
