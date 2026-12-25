//! A button that looks like a field and shows the value it is for.

use super::context::UiContext;
use super::element::Element;
use super::geometry::{UiPoint, UiSize};
use super::layout::LayoutNode;
use super::paint::PaintCommand;
use super::style::{Style, UiLength};
use super::text_field::PLACEHOLDER_ALPHA;
use super::theme::WidgetKind;
use super::widgets::{text_paint, text_size, UiLayoutKind, UiWidget};

/// The side of the space for the arrow, in font sizes.
const ARROW_SIDE: f32 = 0.9;
/// The arrow's lines, in sides of that space.
const ARROW: [(f32, f32); 3] = [(0.2, 0.36), (0.5, 0.66), (0.8, 0.36)];
/// The width of those lines, in font sizes.
const ARROW_WIDTH: f32 = 0.11;
/// How strong the arrow is beside the label.
const ARROW_ALPHA: f32 = 0.7;

/// An optional element, a label that takes the space there is, and an optional arrow
/// down. The placeholder shows, dimmed, while the label is empty.
pub(super) struct FieldButton {
    pub(super) leading: Option<Element>,
    pub(super) label: String,
    pub(super) placeholder: String,
    pub(super) arrow: bool,
}

impl FieldButton {
    pub(super) fn build(self) -> Element {
        let widget = FieldButtonWidget {
            label_child: usize::from(self.leading.is_some()),
            is_placeholder: self.label.is_empty(),
            label: if self.label.is_empty() {
                self.placeholder
            } else {
                self.label
            },
        };
        let label = Element::new(LabelSpace(widget.label.clone())).width(UiLength::Fill);
        let arrow = self.arrow.then(|| Element::new(ArrowSpace));
        Element::new(widget)
            .kind(WidgetKind::FieldButton)
            .children(self.leading)
            .child(label)
            .children(arrow)
    }
}

/// It paints the label and the arrow itself, as they have the text color of its look,
/// and has a child for the place of each.
struct FieldButtonWidget {
    label: String,
    is_placeholder: bool,
    label_child: usize,
}

impl UiWidget for FieldButtonWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Row
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        let mut style = node.style.clone();
        if let Some(arrow) = node.children.get(self.label_child + 1) {
            let color = style.text_color.with_alpha(style.opacity * ARROW_ALPHA);
            let rect = arrow.rect;
            let [start, tip, end] = ARROW.map(|(x, y)| {
                UiPoint::new(
                    rect.min.x + x * rect.width(),
                    rect.min.y + y * rect.height(),
                )
            });
            let width = style.font_size * ARROW_WIDTH;
            for (start, end) in [(start, tip), (tip, end)] {
                commands.push(PaintCommand::Line {
                    start,
                    end,
                    color,
                    width,
                });
            }
        }
        if self.is_placeholder {
            style.opacity *= PLACEHOLDER_ALPHA;
        }
        if let Some(label) = node.children.get(self.label_child) {
            commands.push(text_paint(&style, label.rect, &self.label));
        }
    }
}

/// As large as a text, which the button around it paints.
struct LabelSpace(String);

impl UiWidget for LabelSpace {
    fn content_size(&self, ui: &UiContext, style: &Style, max: UiSize) -> UiSize {
        text_size(ui, style, &self.0, max.width)
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

struct ArrowSpace;

impl UiWidget for ArrowSpace {
    fn content_size(&self, _ui: &UiContext, style: &Style, _max: UiSize) -> UiSize {
        let side = style.font_size * ARROW_SIDE;
        UiSize::new(side, side)
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}
