//! The scroll area widget: a column that shows a part of its content, and the
//! scrollbar beside it.

use super::element::Element;
use super::geometry::{UiPoint, UiRect, UiSize};
use super::layout::LayoutNode;
use super::list::RowWindow;
use super::paint::PaintCommand;
use super::style::{CornerRadius, Style, UiColor};
use super::theme::ScrollBarLook;
use super::widgets::{ElementId, UiLayoutKind, UiWidget};

/// The shortest scrollbar thumb, in bar widths.
const SHORTEST_THUMB: f32 = 3.0;
/// How far content may stick out before it scrolls, which leaves rounding out.
const OVERFLOW_EPSILON: f32 = 0.01;
/// How close to the end counts as the end.
const END_EPSILON: f32 = 0.5;
/// How much stronger the thumb is while the pointer is over it or drags it.
const LIT_ALPHA: f32 = 1.6;
/// The space between the rows of a list and its scrollbar, which holds the focus ring of
/// a row.
pub(super) const GAP_BEFORE_BAR: f32 = 4.0;

/// A column whose children keep their own heights and scroll when they are
/// taller than it. The wheel scrolls it while the pointer is over it, and
/// `Input::scroll_delta` then stays zero
/// for the game. Its scrollbar shows while there is something to scroll to,
/// over the right edge of the content, and can be dragged.
///
/// The runtime keeps the place scrolled to for as long as the area is in the
/// tree. It fits its content like a column, so it scrolls once a height, a
/// maximum height or the space its parent has left is smaller.
///
/// ```ignore
/// ScrollArea::new("chat-log")
///     .stick_to_end()
///     .build()
///     .height(UiLength::Px(300.0))
///     .children(lines)
/// ```
#[derive(Clone, Debug)]
pub struct ScrollArea {
    id: ElementId,
    widget: ScrollAreaWidget,
}

impl ScrollArea {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            widget: ScrollAreaWidget {
                stick_to_end: false,
                bar_width: None,
                bar_color: None,
                rows: None,
            },
        }
    }

    /// Starts at the end and stays there as content is added, as a chat does,
    /// unless the player scrolled away from it.
    pub fn stick_to_end(mut self) -> Self {
        self.widget.stick_to_end = true;
        self
    }

    /// The width of the bar, in place of the one of the theme's `scroll_bar`.
    pub fn bar_width(mut self, width: f32) -> Self {
        self.widget.bar_width = Some(width);
        self
    }

    /// The color of the bar, in place of the one of the theme's `scroll_bar`. It
    /// is stronger while the pointer is on the bar.
    pub fn bar_color(mut self, color: UiColor) -> Self {
        self.widget.bar_color = Some(color);
        self
    }

    /// Makes it the area of a list with these rows.
    pub(super) fn rows(mut self, rows: RowWindow) -> Self {
        self.widget.rows = Some(rows);
        self
    }

    /// The area as an element, which takes the children to scroll.
    pub fn build(self) -> Element {
        Element::new(self.widget)
            .id(self.id)
            .clip(true)
            .tab_stop(false)
    }
}

/// The widget of a [`ScrollArea`].
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollAreaWidget {
    pub stick_to_end: bool,
    /// The theme's when there is none.
    pub bar_width: Option<f32>,
    /// The theme's when there is none.
    pub bar_color: Option<UiColor>,
    /// The rows of a list, whose element holds only some of them.
    pub(super) rows: Option<RowWindow>,
}

impl ScrollAreaWidget {
    fn bar(&self, theme_bar: ScrollBarLook) -> ScrollBarLook {
        ScrollBarLook {
            width: self.bar_width.unwrap_or(theme_bar.width).max(0.0),
            color: self.bar_color.unwrap_or(theme_bar.color),
        }
    }

    /// The width the rows of a list leave for its bar while that shows. The bar of any
    /// other area lies over the content.
    pub(super) fn bar_space(&self, theme_bar: ScrollBarLook) -> f32 {
        let width = self.bar(theme_bar).width;
        if self.rows.is_some() && width > 0.0 {
            width + GAP_BEFORE_BAR
        } else {
            0.0
        }
    }
}

impl UiWidget for ScrollAreaWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Scroll
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}

    fn scroll_area(&self) -> Option<&ScrollAreaWidget> {
        Some(self)
    }
}

/// Where the player scrolled an area to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScrollPosition {
    pub(crate) offset: f32,
    at_end: bool,
}

/// A scrollbar held by the pointer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScrollDrag {
    pub(crate) id: ElementId,
    /// How far below the top of the thumb the pointer holds it.
    grip: f32,
}

/// What a scroll area shows of its content.
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollLayout {
    /// The part of the screen the content shows in.
    pub view: UiRect,
    pub content_height: f32,
    /// How far the content is scrolled up.
    pub offset: f32,
    /// Whether the pointer is over the scrollbar or drags it.
    pub bar_lit: bool,
    stick_to_end: bool,
    bar: ScrollBarLook,
    /// What the content leaves for the bar while that shows.
    bar_space: f32,
    rows: Option<RowWindow>,
}

impl ScrollLayout {
    pub(crate) fn new(
        widget: &ScrollAreaWidget,
        theme_bar: ScrollBarLook,
        view: UiRect,
        content_height: f32,
        position: Option<ScrollPosition>,
        bar_lit: bool,
    ) -> Self {
        let mut layout = Self {
            view,
            content_height,
            offset: 0.0,
            bar_lit,
            stick_to_end: widget.stick_to_end,
            bar: widget.bar(theme_bar),
            bar_space: widget.bar_space(theme_bar),
            rows: widget.rows.clone(),
        };
        let end = layout.max_offset();
        layout.offset = match position {
            Some(position) if !position.at_end => position.offset.min(end),
            None if !widget.stick_to_end => 0.0,
            _ => end,
        };
        layout
    }

    /// The rows of the area, when it is a list.
    pub(super) fn rows(&self) -> Option<&RowWindow> {
        self.rows.as_ref()
    }

    pub(super) fn bar_space(&self) -> f32 {
        self.bar_space
    }

    /// The part of the view the content has for itself, which is the same wherever it
    /// is scrolled to.
    pub(super) fn content_view(&self) -> UiRect {
        let UiRect { min, mut max } = self.view;
        if self.max_offset() > 0.0 {
            max.x = (max.x - self.bar_space).max(min.x);
        }
        UiRect { min, max }
    }

    /// How far the content can be scrolled up; zero when all of it shows.
    pub fn max_offset(&self) -> f32 {
        let hidden = self.content_height - self.view.height();
        if hidden > OVERFLOW_EPSILON {
            hidden
        } else {
            0.0
        }
    }

    /// The space the thumb moves in, while there is something to scroll to.
    pub fn track(&self) -> Option<UiRect> {
        let left = self.view.max.x - self.bar.width;
        let track = UiRect {
            min: UiPoint::new(left.max(self.view.min.x), self.view.min.y),
            ..self.view
        };
        (self.max_offset() > 0.0 && track.width() > 0.0).then_some(track)
    }

    /// The part of the track that stands for what is in view.
    pub fn thumb(&self) -> Option<UiRect> {
        let track = self.track()?;
        let shown = self.view.height() / self.content_height;
        let height = (track.height() * shown)
            .max(self.bar.width * SHORTEST_THUMB)
            .min(track.height());
        let room = track.height() - height;
        let top = track.min.y + room * self.offset / self.max_offset();
        Some(UiRect::from_min_size(
            UiPoint::new(track.min.x, top),
            UiSize::new(track.width(), height),
        ))
    }

    /// The place `offset` further up the content than its top, within it.
    pub(crate) fn scrolled_to(&self, offset: f32) -> ScrollPosition {
        let end = self.max_offset();
        let offset = offset.clamp(0.0, end);
        ScrollPosition {
            offset,
            at_end: self.stick_to_end && offset >= end - END_EPSILON,
        }
    }

    /// Takes hold of the bar of the area `id` at `point`, if it is there. The
    /// thumb centers on a press beside it.
    pub(crate) fn grab(&self, id: &ElementId, point: UiPoint) -> Option<ScrollDrag> {
        let thumb = self.track()?.contains(point).then(|| self.thumb())??;
        let grip = if thumb.contains(point) {
            point.y - thumb.min.y
        } else {
            thumb.height() * 0.5
        };
        Some(ScrollDrag {
            id: id.clone(),
            grip,
        })
    }

    /// The place that keeps the pointer at `point` on the same spot of the
    /// thumb.
    pub(crate) fn dragged_to(&self, drag: &ScrollDrag, point: UiPoint) -> Option<ScrollPosition> {
        let (track, thumb) = (self.track()?, self.thumb()?);
        let room = track.height() - thumb.height();
        if room <= 0.0 {
            return None;
        }
        let top = point.y - drag.grip - track.min.y;
        Some(self.scrolled_to(self.max_offset() * top / room))
    }

    /// The thumb of an area with the opacity of `style`.
    pub(super) fn bar_paint(&self, style: &Style) -> Option<PaintCommand> {
        let rect = self.thumb()?;
        let color = self.bar.color;
        let alpha = f32::from(color.a) * if self.bar_lit { LIT_ALPHA } else { 1.0 };
        let color = UiColor {
            a: alpha.min(255.0) as u8,
            ..color
        };
        Some(PaintCommand::FillRect {
            rect,
            color: color.with_alpha(style.opacity),
            radius: CornerRadius::all(rect.width() * 0.5),
        })
    }
}

#[cfg(test)]
mod tests;
