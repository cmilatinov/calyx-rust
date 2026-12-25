//! The panes of a split and the lines between them.

use super::{place, LayoutNode};
use crate::element::Element;
use crate::geometry::{UiPoint, UiSize};
use crate::runtime::InteractionState;
use crate::split::SplitWidget;

/// The widths of the panes and the lines in a split with a content `width`.
pub(super) fn child_widths(split: &SplitWidget, node: &LayoutNode, width: f32) -> Vec<f32> {
    let panes = split.shares.len();
    let mut widths = if split.vertical {
        vec![width; panes]
    } else {
        split.sizes(width, node.style.gap)
    };
    for (width, pane) in widths.iter_mut().zip(&node.children) {
        *width = (*width - pane.style.margin.horizontal()).max(0.0);
    }
    widths.resize(node.children.len(), node.style.gap);
    widths
}

/// Places the panes one after the other, and each line in the gap after its pane.
pub(super) fn place_children(
    split: &SplitWidget,
    element: &Element,
    node: &mut LayoutNode,
    state: &InteractionState,
) {
    let (content, gap) = (node.content_rect, node.style.gap);
    let sizes = split.sizes(split.along(content.size()), gap);
    let panes = sizes.len();
    let length = split.along(content.size());
    // Where each pane or line starts, and how long it is.
    let mut spans = vec![(0.0, 0.0); node.children.len()];
    let mut start = 0.0;
    for index in 0..panes {
        let end = if index + 1 == panes {
            length
        } else {
            // Whole units keep the edges sharp.
            let end = split.line_start(&sizes, index, gap).round();
            spans[panes + index] = (end, gap);
            end
        };
        spans[index] = (start, (end - start).max(0.0));
        start = end + gap;
    }
    let children = element.children.iter().zip(&mut node.children);
    for ((element, child), (start, length)) in children.zip(spans) {
        let margin = child.style.margin;
        let (origin, size) = if split.vertical {
            (
                UiPoint::new(content.min.x, content.min.y + start),
                UiSize::new(content.width(), length),
            )
        } else {
            (
                UiPoint::new(content.min.x + start, content.min.y),
                UiSize::new(length, content.height()),
            )
        };
        let size = UiSize::new(
            (size.width - margin.horizontal()).max(0.0),
            (size.height - margin.vertical()).max(0.0),
        );
        place(element, child, origin, size, state);
    }
}
