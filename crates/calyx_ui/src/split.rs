//! Elements that share a space, with lines between them that the player drags.

use super::cursor::UiCursor;
use super::element::Element;
use super::geometry::{UiPoint, UiRect, UiSize};
use super::layout::LayoutNode;
use super::paint::PaintCommand;
use super::style::UiLength;
use super::theme::WidgetKind;
use super::widgets::{ElementId, UiLayoutKind, UiWidget};

/// How many times wider a line is while the pointer is on it or drags it.
const LIT_WIDTH: f32 = 3.0;
/// How far a line has to move to count, which leaves rounding out.
const MOVE_EPSILON: f32 = 0.01;

/// Panes side by side or under each other, which fill the split. The game holds the
/// share each has of the space, and stores the shares that `Input::hud_split`
/// reports while the player drags a line between two of them. Only those two change
/// their size, and neither gets smaller than its minimum.
///
/// Shares count relative to each other. What a pane's minimum takes beyond its share
/// comes off the others. In a split too small for all minimums, the panes shrink in
/// proportion to them. A pane cuts off what sticks out of it.
///
/// The theme's `split_line` look colors the lines. They lie in the `gap` between the
/// panes, and all of it can be dragged. Its default is the theme's `spacing.sm`.
///
/// ```ignore
/// // build_hud
/// Split::row("main")
///     .pane(self.shares[0], 160.0, objects)
///     .pane(self.shares[1], 240.0, scene)
///     .build()
///
/// // update
/// if let Some(shares) = input.hud_split("main") {
///     self.shares.copy_from_slice(shares);
/// }
/// ```
pub struct Split {
    id: ElementId,
    widget: SplitWidget,
    panes: Vec<Element>,
}

impl Split {
    /// Panes side by side.
    pub fn row(id: impl Into<ElementId>) -> Self {
        Self::new(id.into(), false)
    }

    /// Panes under each other.
    pub fn column(id: impl Into<ElementId>) -> Self {
        Self::new(id.into(), true)
    }

    fn new(id: ElementId, vertical: bool) -> Self {
        Self {
            id,
            widget: SplitWidget {
                vertical,
                shares: Vec::new(),
                min_sizes: Vec::new(),
            },
            panes: Vec::new(),
        }
    }

    /// Adds a pane after the others, with its share of the space and the least of it
    /// that it needs.
    pub fn pane(mut self, share: f32, min_size: f32, content: Element) -> Self {
        // `max` also turns a number that is none into 0.
        self.widget.shares.push(share.max(0.0));
        self.widget.min_sizes.push(min_size.max(0.0));
        self.panes.push(content.clip(true));
        self
    }

    /// The split as an element, which fills its parent.
    pub fn build(self) -> Element {
        let Self { id, widget, panes } = self;
        let vertical = widget.vertical;
        let cursor = if vertical {
            UiCursor::ResizeVertical
        } else {
            UiCursor::ResizeHorizontal
        };
        let lines = (1..panes.len()).map(|after| {
            let index = after - 1;
            Element::new(SplitLineWidget {
                split: id.clone(),
                index,
                vertical,
            })
            .kind(WidgetKind::SplitLine)
            .id(format!("{}-line-{index}", id.as_str()))
            .cursor(cursor)
            .tab_stop(false)
        });
        let lines: Vec<_> = lines.collect();
        Element::new(widget)
            .kind(WidgetKind::Split)
            .id(id)
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .children(panes)
            .children(lines)
    }
}

/// The widget of a [`Split`]. Its element holds the panes and then the lines.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitWidget {
    /// Whether the panes lie under each other.
    pub vertical: bool,
    /// The share of each pane.
    pub shares: Vec<f32>,
    /// The least size of each pane.
    pub min_sizes: Vec<f32>,
}

impl SplitWidget {
    /// The size of `size` in the direction of the panes.
    pub(super) fn along(&self, size: UiSize) -> f32 {
        if self.vertical {
            size.height
        } else {
            size.width
        }
    }

    /// The size of each pane in a split that is `length` long with `gap` between
    /// them.
    pub(super) fn sizes(&self, length: f32, gap: f32) -> Vec<f32> {
        let count = self.shares.len();
        let space = (length - gap * count.saturating_sub(1) as f32).max(0.0);
        let needed: f32 = self.min_sizes.iter().sum();
        if needed > space {
            let fitting = space / needed;
            return self.min_sizes.iter().map(|min| min * fitting).collect();
        }
        let mut at_minimum = vec![false; count];
        loop {
            let (mut left, mut shares, mut open) = (space, 0.0, 0);
            for (index, at_minimum) in at_minimum.iter().enumerate() {
                if *at_minimum {
                    left -= self.min_sizes[index];
                } else {
                    shares += self.shares[index];
                    open += 1;
                }
            }
            let size = |index: usize| {
                if at_minimum[index] {
                    self.min_sizes[index]
                } else if shares > 0.0 {
                    left * self.shares[index] / shares
                } else {
                    left / open as f32
                }
            };
            let sizes: Vec<_> = (0..count).map(size).collect();
            let mut changed = false;
            for (index, size) in sizes.iter().enumerate() {
                if !at_minimum[index] && *size < self.min_sizes[index] {
                    at_minimum[index] = true;
                    changed = true;
                }
            }
            if !changed {
                return sizes;
            }
        }
    }

    /// Where the line `index` starts, from the start of the split.
    pub(super) fn line_start(&self, sizes: &[f32], index: usize, gap: f32) -> f32 {
        sizes[..=index].iter().sum::<f32>() + gap * index as f32
    }

    /// The shares that put the start of the line `index` at `start`, or as near as
    /// the panes beside it allow. `None` when it is there already.
    pub(super) fn dragged(
        &self,
        length: f32,
        gap: f32,
        index: usize,
        start: f32,
    ) -> Option<Vec<f32>> {
        let mut sizes = self.sizes(length, gap);
        let (before, after) = (sizes[index], *sizes.get(index + 1)?);
        let low = self.min_sizes[index];
        let high = before + after - self.min_sizes[index + 1];
        if low > high {
            return None;
        }
        let moved = start - self.line_start(&sizes, index, gap);
        let size = (before + moved).clamp(low, high);
        if (size - before).abs() < MOVE_EPSILON {
            return None;
        }
        sizes[index] = size;
        sizes[index + 1] = before + after - size;
        let space: f32 = sizes.iter().sum();
        Some(sizes.into_iter().map(|size| size / space).collect())
    }
}

impl UiWidget for SplitWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Split
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}

    fn split(&self) -> Option<&SplitWidget> {
        Some(self)
    }
}

/// The line after the pane with the same index.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitLineWidget {
    /// The split it is in.
    pub split: ElementId,
    pub index: usize,
    pub vertical: bool,
}

impl UiWidget for SplitLineWidget {
    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}

    /// A thin line in the middle of the space between the panes.
    fn box_rect(&self, node: &LayoutNode) -> UiRect {
        let lit = node.hovered || node.pressed;
        let width = node.style.border.width * if lit { LIT_WIDTH } else { 1.0 };
        let UiRect { min, max } = node.rect;
        let (length, space) = if self.vertical {
            (node.rect.width(), max.y - min.y)
        } else {
            (node.rect.height(), max.x - min.x)
        };
        // Starts on a whole unit, so that a thin line stays sharp.
        let inset = ((space - width) * 0.5).max(0.0).floor();
        let width = width.min(space);
        if self.vertical {
            let min = UiPoint::new(min.x, min.y + inset);
            UiRect::from_min_size(min, UiSize::new(length, width))
        } else {
            let min = UiPoint::new(min.x + inset, min.y);
            UiRect::from_min_size(min, UiSize::new(width, length))
        }
    }

    fn split_line(&self) -> Option<&SplitLineWidget> {
        Some(self)
    }
}

/// A line held by the pointer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SplitDrag {
    pub(crate) split: ElementId,
    pub(crate) line: usize,
    /// How far past the start of the line the pointer holds it.
    pub(crate) grip: f32,
}

#[cfg(test)]
mod tests;
