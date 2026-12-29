//! What the pointer does to the tree: hover, presses, drags and clicks, and
//! the events they send along the path to an element.

use std::collections::HashSet;

use super::{FrameContext, UiRuntime};
use crate::cursor::UiCursor;
use crate::events::{EventPhase, PointerEventKind, UiEventRecord, UiInput};
use crate::layout::{hover_hit_ids, LayoutNode};
use crate::widgets::ElementId;

impl UiRuntime {
    /// Whether an element holds the pointer, wherever it is.
    pub(super) fn holds_pointer(&self) -> bool {
        self.state.captured.is_some() || self.state.pressed.is_some()
    }

    /// The cursor of the element that holds the pointer, or else of the one at the
    /// end of `path`. The innermost element that has one decides. A disabled
    /// element without one hides those of the elements around it.
    pub(super) fn cursor(&self, path: &[ElementId], frame: &FrameContext) -> Option<UiCursor> {
        if self.drags_element() {
            return Some(UiCursor::Grabbing);
        }
        let held = self.state.captured.as_ref().map(|id| frame.path_to(id));
        let path = held.as_deref().unwrap_or(path);
        let mut nodes = path.iter().rev().filter_map(|id| frame.layout.find(id));
        nodes
            .find(|node| node.disabled || node.cursor.is_some())?
            .cursor
    }

    /// Hovers every element under the pointer. While the arrows move through a menu
    /// they alone mark an item.
    pub(super) fn update_hover(&mut self, input: &UiInput, frame: &mut FrameContext) {
        let by_keys = frame.in_menu() && self.state.menu.by_keys;
        let under = input.pointer_position.zip(frame.under_pointer);
        let next: HashSet<_> = under
            .filter(|_| !by_keys)
            .map(|(point, layer)| hover_hit_ids(layer, point))
            .unwrap_or_default()
            .into_iter()
            .collect();
        let mut push = |id: &ElementId, kind| {
            frame.events.push(UiEventRecord {
                element_id: id.clone(),
                kind,
                phase: EventPhase::Target,
                target: id.clone(),
            })
        };
        for id in self.state.hovered.difference(&next) {
            push(id, PointerEventKind::PointerLeave);
        }
        for id in next.difference(&self.state.hovered) {
            push(id, PointerEventKind::PointerEnter);
        }
        for id in &next {
            frame.response(id).hovered = true;
        }
        self.state.hovered = next;
    }

    /// Reports a pointer that moved to the elements on `path`, the path to the
    /// element under it.
    pub(super) fn update_move(
        &self,
        input: &UiInput,
        path: &[ElementId],
        frame: &mut FrameContext,
    ) {
        if self.pointer_moved(input) {
            frame.dispatch(path, PointerEventKind::PointerMove);
        }
    }

    /// Presses, drags or releases the element at the end of `path`, the path
    /// to the element under the pointer. The scrollbar has a pointer that
    /// drags it to itself.
    pub(super) fn update_press(
        &mut self,
        input: &UiInput,
        path: &[ElementId],
        frame: &mut FrameContext,
    ) {
        let drags_scroll_bar = self.state.scroll_drag.is_some();
        match (self.state.previous_input.pointer_down, input.pointer_down) {
            (false, true) if !drags_scroll_bar => self.press(path, frame),
            (true, true) if !drags_scroll_bar && self.pointer_moved(input) => self.drag(frame),
            (true, false) => {
                self.release(path, frame);
                if let Some(id) = path.last().filter(|_| input.double_clicked) {
                    let response = frame.response(id);
                    response.double_clicked = response.clicked;
                }
            }
            _ => {}
        }
        if let Some(id) = &self.state.pressed {
            frame.response(id).pressed = true;
        }
    }

    /// Right-clicks the element the secondary button went down on when it comes up
    /// over it. `path` is the path to the element under the pointer.
    pub(super) fn update_right_press(
        &mut self,
        input: &UiInput,
        path: &[ElementId],
        frame: &mut FrameContext,
    ) {
        if self.starts_right_press(input) {
            self.state.right_pressed = path.last().cloned();
        } else if !input.secondary_down {
            self.state.right_pressed_outside = false;
            let pressed = self.state.right_pressed.take();
            let Some((id, point)) = pressed.zip(input.pointer_position) else {
                return;
            };
            if path.last() == Some(&id) && frame.dispatch(path, PointerEventKind::RightClick) {
                frame.response(&id).right_clicked = Some(point);
            }
        }
    }

    /// Whether the secondary button went down in this frame.
    pub(super) fn starts_right_press(&self, input: &UiInput) -> bool {
        input.secondary_down && !self.state.previous_input.secondary_down
    }

    /// Whether the pointer went down in this frame.
    pub(super) fn starts_press(&self, input: &UiInput) -> bool {
        input.pointer_down && !self.state.previous_input.pointer_down
    }

    pub(super) fn pointer_moved(&self, input: &UiInput) -> bool {
        input.pointer_position != self.state.previous_input.pointer_position
    }

    /// Focuses the element under the pointer and lets it hold the pointer. A
    /// press anywhere else takes focus away, and so does one on a number, which edits
    /// its text only when it turns out to be a click.
    fn press(&mut self, path: &[ElementId], frame: &mut FrameContext) {
        let target = path.last().cloned();
        // The search field of an option list keeps focus while the player picks.
        if frame.option_list().is_none() {
            let focus = target.clone().filter(|id| !self.can_drag_number(id, frame));
            self.set_focus(focus, false, frame);
        }
        if target.is_some() {
            self.state.pressed = target.clone();
            self.state.captured = target;
            frame.dispatch(path, PointerEventKind::PointerDown);
        }
    }

    fn drag(&mut self, frame: &mut FrameContext) {
        let Some(id) = self.state.captured.as_ref() else {
            return;
        };
        let path = frame.path_to(id);
        if !self.state.drag_started {
            frame.dispatch(&path, PointerEventKind::DragStart);
            self.state.drag_started = true;
        }
        frame.dispatch(&path, PointerEventKind::Drag);
        frame.response(id).dragged = true;
    }

    /// Lets go of the pressed element, and clicks it when the pointer is
    /// still over it and did not drag it onto something.
    pub(super) fn release(&mut self, path: &[ElementId], frame: &mut FrameContext) {
        if let Some(id) = self.state.pressed.take() {
            let pressed_path = frame.path_to(&id);
            frame.dispatch(&pressed_path, PointerEventKind::PointerUp);
            if path.last() == Some(&id) && !self.drags_element() {
                frame.click(&pressed_path);
            }
            if self.state.drag_started {
                frame.dispatch(&pressed_path, PointerEventKind::DragEnd);
            }
        }
        self.state.captured = None;
        self.state.drag_started = false;
    }

    /// Lets go of everything that the pointer holds, which is no click and no drop.
    pub(super) fn let_go(&mut self, frame: &mut FrameContext) {
        self.release(&[], frame);
        self.state.scroll_drag = None;
        self.state.slider_drag = None;
        self.state.split_drag = None;
        self.cancel_drag(frame);
        self.drop_value_drags(frame);
        self.state.pressed_outside = false;
        self.state.right_pressed = None;
    }
}

impl FrameContext<'_> {
    /// Clicks the element at the end of `path`, unless an element around it
    /// stops the click on its way down.
    pub(super) fn click(&mut self, path: &[ElementId]) {
        let reached = self.dispatch(path, PointerEventKind::Click);
        if let Some(id) = path.last().filter(|_| reached) {
            self.response(id).clicked = true;
        }
    }

    /// Sends an event from the root down `path` to its last element and back
    /// up, until an element on the way stops it. Returns whether it reached
    /// the last element.
    fn dispatch(&mut self, path: &[ElementId], kind: PointerEventKind) -> bool {
        let Some((target, ancestors)) = path.split_last() else {
            return false;
        };
        let capture = ancestors.iter().map(|id| (id, EventPhase::Capture));
        let bubble = ancestors.iter().rev().map(|id| (id, EventPhase::Bubble));
        for (id, phase) in capture.chain([(target, EventPhase::Target)]).chain(bubble) {
            self.events.push(UiEventRecord {
                element_id: id.clone(),
                kind,
                phase,
                target: target.clone(),
            });
            let stops = self.layout.find(id).is_some_and(|node| {
                let stops = match phase {
                    EventPhase::Capture => &node.stops_down,
                    EventPhase::Target | EventPhase::Bubble => &node.stops_up,
                };
                stops.contains(&kind)
            });
            if stops {
                return phase != EventPhase::Capture;
            }
        }
        true
    }

    /// The elements from the root to `target`, or only `target` when it left
    /// the tree.
    pub(super) fn path_to(&self, target: &ElementId) -> Vec<ElementId> {
        // What is in a dialog sends no events to the elements that hold it.
        let mut layers = self.layers.iter();
        layers
            .find_map(|layer| path_to_id(layer, target))
            .or_else(|| path_to_id(self.layout, target))
            .unwrap_or_else(|| vec![target.clone()])
    }
}

pub(super) fn path_to_id(root: &LayoutNode, target: &ElementId) -> Option<Vec<ElementId>> {
    let mut path = Vec::new();
    collect_path(root, target, &mut path).then_some(path)
}

fn collect_path(node: &LayoutNode, target: &ElementId, path: &mut Vec<ElementId>) -> bool {
    if let Some(id) = &node.id {
        path.push(id.clone());
        if id == target {
            return true;
        }
    }
    for child in &node.children {
        if collect_path(child, target, path) {
            return true;
        }
    }
    if node.id.is_some() {
        path.pop();
    }
    false
}

#[cfg(test)]
mod tests;
