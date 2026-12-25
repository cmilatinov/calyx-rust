//! The row of an option: its label with the part that matches the search, a hint, and a
//! mark when it is chosen.

use std::ops::Range;

use crate::context::UiContext;
use crate::element::{custom_paint, Element};
use crate::geometry::{UiPoint, UiRect, UiSize};
use crate::layout::LayoutNode;
use crate::paint::{lines_in, PaintCommand};
use crate::style::{Anchor, Style, UiLength};
use crate::text::UiFont;
use crate::theme::{TextStyle, Theme, WidgetKind};

use crate::widgets::{text_paint, UiLayoutKind, UiWidget};

/// The side of the mark of a chosen option, in font sizes.
const MARK_SIDE: f32 = 1.1;
/// The mark's lines, in sides of it.
const MARK: [(f32, f32); 3] = [(0.18, 0.54), (0.4, 0.76), (0.82, 0.26)];
/// The width of those lines, in sides of it.
const MARK_WIDTH: f32 = 0.09;
/// The least width a cut hint is worth showing in, in its font sizes.
const LEAST_HINT: f32 = 3.0;

/// The side of the mark of a chosen option.
pub(super) fn mark_side(theme: &Theme) -> f32 {
    theme.text.body.size * MARK_SIDE
}

pub(super) struct OptionRow {
    pub(super) leading: Option<Element>,
    pub(super) label: String,
    /// The part of the label that matches the search.
    pub(super) found: Range<usize>,
    pub(super) hint: String,
    pub(super) chosen: bool,
    pub(super) disabled: bool,
}

impl OptionRow {
    pub(super) fn build(self, ui: &UiContext) -> Element {
        let theme = ui.theme();
        let body = theme.text.body;
        let found_style = TextStyle {
            font: UiFont::Bold,
            color: theme.colors.primary.color,
            ..body
        };
        let Range { start, end } = self.found;
        let mut before = 0.0;
        let pieces = [
            (0..start, None),
            (start..end, Some(found_style)),
            (end..self.label.len(), None),
        ];
        let pieces = pieces.into_iter().filter(|(range, _)| !range.is_empty());
        let pieces = pieces.map(|(range, style)| {
            let text = self.label[range].to_owned();
            let font = style.unwrap_or(body).font;
            let start = before;
            before += ui.measure_text(font, body.size, &text).width;
            Piece {
                text,
                style,
                start,
                end: before,
            }
        });
        let pieces: Vec<_> = pieces.collect();
        let hint_style = theme.text.caption.colored(theme.colors.muted.on);
        let hint = (!self.hint.is_empty()).then(|| {
            let size = ui.measure_text(hint_style.font, hint_style.size, &self.hint);
            (self.hint, hint_style, size.width)
        });
        let widget = OptionRowWidget {
            text_child: usize::from(self.leading.is_some()),
            pieces,
            ellipsis: ui.measure_text(body.font, body.size, "…").width,
            hint,
        };
        let mark = self.chosen.then(|| {
            let (side, color) = (UiLength::Px(mark_side(theme)), theme.colors.primary.color);
            let mark = custom_paint(move |rect| {
                let width = rect.width() * MARK_WIDTH;
                lines_in(rect, MARK, color, width).into()
            });
            mark.width(side).height(side)
        });
        Element::new(widget)
            .kind(WidgetKind::Option)
            .tab_stop(false)
            .selected(self.chosen)
            .disabled(self.disabled)
            .children(self.leading)
            .child(
                Element::new(TextSpace)
                    .width(UiLength::Fill)
                    .height(UiLength::Fill),
            )
            .children(mark)
    }
}

/// A part of the label in one style, and where it starts and ends in it.
struct Piece {
    text: String,
    /// That of the row when there is none.
    style: Option<TextStyle>,
    start: f32,
    end: f32,
}

/// It paints its texts itself, in the space of the child `text_child`, as they have the
/// text color of the row.
struct OptionRowWidget {
    pieces: Vec<Piece>,
    ellipsis: f32,
    /// The hint, its style and its width.
    hint: Option<(String, TextStyle, f32)>,
    text_child: usize,
}

impl OptionRowWidget {
    fn label_width(&self) -> f32 {
        self.pieces.last().map_or(0.0, |piece| piece.end)
    }

    /// Paints the label in `space`. The piece that does not fit ends in an ellipsis.
    fn paint_label(&self, style: &Style, space: UiRect, commands: &mut Vec<PaintCommand>) {
        let fits = self.label_width() <= space.width();
        for piece in &self.pieces {
            let mut style = style.clone();
            style.text_anchor = Anchor::CenterLeft;
            if let Some(own) = piece.style {
                style.font = own.font;
                style.text_color = own.color;
            }
            let min = UiPoint::new(space.min.x + piece.start, space.min.y);
            let rest = UiRect { min, ..space };
            commands.push(text_paint(&style, rest, &piece.text));
            if !fits && piece.end > space.width() - self.ellipsis {
                break;
            }
        }
    }
}

impl UiWidget for OptionRowWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Row
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        let Some(space) = node.children.get(self.text_child) else {
            return;
        };
        let (space, style) = (space.rect, &node.style);
        self.paint_label(style, space, commands);
        let Some((hint, hint_style, width)) = &self.hint else {
            return;
        };
        let start = space.min.x + self.label_width() + style.gap;
        let room = space.max.x - start;
        if room >= width.min(hint_style.size * LEAST_HINT) {
            let mut style = style.clone();
            style.font = hint_style.font;
            style.font_size = hint_style.size;
            style.text_color = hint_style.color;
            style.text_anchor = Anchor::CenterRight;
            let min = UiPoint::new(start, space.min.y);
            commands.push(text_paint(&style, UiRect { min, ..space }, hint));
        }
    }
}

/// The space for the texts, which the row paints.
struct TextSpace;

impl UiWidget for TextSpace {
    fn content_size(&self, _ui: &UiContext, _style: &Style, _max: UiSize) -> UiSize {
        UiSize::ZERO
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}
