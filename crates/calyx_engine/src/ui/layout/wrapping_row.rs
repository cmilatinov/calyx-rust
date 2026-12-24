//! Rows that go on in a new line when one is full.

use std::ops::Range;

use super::{flex_sizes, gaps, place_line, resolve_length, Axis, LayoutNode, Line, FIT_EPSILON};
use crate::ui::element::Element;
use crate::ui::geometry::{UiPoint, UiRect, UiSize};
use crate::ui::runtime::InteractionState;
use crate::ui::style::{Style, UiLength};

/// The size of the lines `children` take in a row at most `width` wide.
pub(super) fn fitting_size(style: &Style, children: &[LayoutNode], width: f32) -> UiSize {
    let mut size = UiSize::ZERO;
    for (index, line) in lines(style, children, width).into_iter().enumerate() {
        let line = &children[line];
        let lengths = line.iter().map(|child| child_length(child, width));
        size.width = size.width.max(lengths.sum::<f32>() + gaps(style, line));
        size.height += line_height(line) + if index > 0 { style.line_gap } else { 0.0 };
    }
    size
}

/// The widths of `children` in a row `width` wide. Each line shares its space
/// as a row does.
pub(super) fn child_widths(style: &Style, children: &[LayoutNode], width: f32) -> Vec<f32> {
    lines(style, children, width)
        .into_iter()
        .flat_map(|line| flex_sizes(style, &children[line], Axis::Horizontal, width))
        .collect()
}

/// Places the children of `node` line by line, from the top of its content.
pub(super) fn place_children(element: &Element, node: &mut LayoutNode, state: &InteractionState) {
    let (style, content) = (&node.style, node.content_rect);
    let mut top = content.min.y;
    for line in lines(style, &node.children, content.width()) {
        let elements = &element.children[line.clone()];
        let children = &mut node.children[line];
        let size = UiSize::new(content.width(), line_height(children));
        let widths = flex_sizes(style, children, Axis::Horizontal, size.width);
        let line = Line {
            axis: Axis::Horizontal,
            content: UiRect::from_min_size(UiPoint::new(content.min.x, top), size),
            scrolled: 0.0,
        };
        let width = |index: usize, _: &LayoutNode| widths[index];
        place_line(elements, children, style, line, width, state);
        top += size.height + style.line_gap;
    }
}

/// The children on each line of a row `width` wide. A line takes children
/// until the next does not fit, and at least one.
fn lines(style: &Style, children: &[LayoutNode], width: f32) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut used = 0.0;
    for (index, child) in children.iter().enumerate() {
        let length = child_length(child, width);
        if index > start && used + style.gap + length > width + FIT_EPSILON {
            lines.push(start..index);
            start = index;
        }
        used = if index == start {
            length
        } else {
            used + style.gap + length
        };
    }
    if start < children.len() {
        lines.push(start..children.len());
    }
    lines
}

/// The width `child` needs on a line of a row `width` wide, with its margin.
/// One that fills needs what fits its content.
fn child_length(child: &LayoutNode, width: f32) -> f32 {
    let style = &child.style;
    let own = match style.width {
        UiLength::Fill => None,
        length => resolve_length(length, width, width),
    };
    let length = resolve_length(style.flex_basis, width, width)
        .or(own)
        .unwrap_or(child.fit.width);
    Axis::Horizontal.limit(style, length, width) + style.margin.horizontal()
}

/// The height of the highest of `children`, with its margin.
pub(super) fn line_height(children: &[LayoutNode]) -> f32 {
    children
        .iter()
        .map(|child| child.fit.height + child.style.margin.vertical())
        .fold(0.0, f32::max)
}
