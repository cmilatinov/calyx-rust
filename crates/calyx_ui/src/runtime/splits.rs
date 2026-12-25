//! The line of a [`Split`](crate::Split) the pointer drags. How the panes share the
//! space is in [`split`](crate::split).

use super::{FrameContext, UiRuntime};
use crate::events::UiInput;
use crate::layout::LayoutNode;
use crate::split::{SplitDrag, SplitWidget};
use crate::widgets::ElementId;

impl UiRuntime {
    /// Reports the shares that keep the line the pointer holds under it. Runs after
    /// the frame's press, which says whether the pointer takes hold of one. The
    /// movement that comes with the release counts.
    pub(super) fn drag_split(&mut self, input: &UiInput, frame: &mut FrameContext) {
        if self.starts_press(input) {
            let pressed = self.state.pressed.as_ref();
            self.state.split_drag = pressed.and_then(|id| grab(id, input, frame));
        }
        if let Some(drag) = self.state.split_drag.as_ref() {
            if self.pointer_moved(input) {
                let shares = frame.split(&drag.split).and_then(|(split, node)| {
                    let start = pointer_in(split, node, input)? - drag.grip;
                    let length = split.along(node.content_rect.size());
                    split.dragged(length, node.style.gap, drag.line, start)
                });
                if shares.is_some() {
                    frame.response(&drag.split).split = shares;
                }
            }
        }
        if !input.pointer_down {
            self.state.split_drag = None;
        }
    }
}

fn grab(pressed: &ElementId, input: &UiInput, frame: &FrameContext) -> Option<SplitDrag> {
    let line = frame.root.find(pressed)?.widget.split_line()?;
    let (split, node) = frame.split(&line.split)?;
    let gap = node.style.gap;
    let sizes = split.sizes(split.along(node.content_rect.size()), gap);
    Some(SplitDrag {
        split: line.split.clone(),
        line: line.index,
        grip: pointer_in(split, node, input)? - split.line_start(&sizes, line.index, gap),
    })
}

/// How far the pointer is from the start of the split, in its units.
fn pointer_in(split: &SplitWidget, node: &LayoutNode, input: &UiInput) -> Option<f32> {
    let point = input.pointer_position?.scaled(1.0 / node.scale);
    let start = node.content_rect.min;
    Some(if split.vertical {
        point.y - start.y
    } else {
        point.x - start.x
    })
}

impl<'a> FrameContext<'a> {
    fn split(&self, id: &ElementId) -> Option<(&'a SplitWidget, &'a LayoutNode)> {
        Some((self.root.find(id)?.widget.split()?, self.layout.find(id)?))
    }
}
