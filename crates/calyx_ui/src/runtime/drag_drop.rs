//! The element the pointer drags to drop it on another one, and the picture of it
//! under the pointer.

use super::{FrameContext, UiRuntime};
use crate::drag_drop::{DragPhase, DragValue, DropTarget, HudDrag};
use crate::events::{UiInput, UiKey, UiKeyboardEvent};
use crate::geometry::{UiPoint, UiRect, UiSize};
use crate::layout::lay_out_picture;
use crate::paint::{collect_picture, PaintCommand};
use crate::widgets::ElementId;

/// How many points the pointer moves before a press becomes a drag.
const DRAG_DISTANCE: f32 = 4.0;
const PICTURE_OPACITY: f32 = 0.9;
/// The largest picture, in units of the HUD. What sticks out is cut off.
const LARGEST_PICTURE: UiSize = UiSize::new(240.0, 160.0);
/// How far right of and below the pointer the picture lies, in units of the HUD but at
/// least that many points. It leaves the pointer and the text of a row under it free.
const PICTURE_OFFSET: UiPoint = UiPoint { x: 12.0, y: 22.0 };
/// How far above the pointer the picture ends where the view has no room below.
const PICTURE_ABOVE: f32 = 8.0;

/// A press on a draggable element, and the drag it became.
#[derive(Clone, Debug)]
pub(super) struct DragDrop {
    source: ElementId,
    value: DragValue,
    /// Where the pointer went down and where it is, in points of the view.
    start: UiPoint,
    at: UiPoint,
    /// There is none before the press becomes a drag.
    picture: Option<Picture>,
}

/// What the source of a drag painted when that began, at the origin and in points of the
/// view. Only the paint commands are kept, as the source can leave the UI meanwhile.
#[derive(Clone, Debug, Default)]
struct Picture {
    commands: Vec<PaintCommand>,
    size: UiSize,
    /// How far from the pointer it lies.
    offset: UiPoint,
}

impl Picture {
    /// Where it lies in `view` with the pointer at `pointer`.
    fn origin(&self, pointer: UiPoint, view: UiRect) -> UiPoint {
        let below = pointer.y + self.offset.y;
        let y = if below + self.size.height <= view.max.y {
            below
        } else {
            pointer.y - PICTURE_ABOVE - self.size.height
        };
        let x = (pointer.x + self.offset.x).min(view.max.x - self.size.width);
        UiPoint::new(x.max(view.min.x), y.max(view.min.y))
    }
}

impl DragDrop {
    fn report(&self, phase: DragPhase, target: Option<DropTarget>) -> HudDrag {
        HudDrag {
            source: self.source.clone(),
            value: self.value.clone(),
            phase,
            target,
        }
    }
}

impl UiRuntime {
    /// Whether the player drags an element that can be dropped.
    pub(super) fn drags_element(&self) -> bool {
        let drag = self.drag_drop.as_ref();
        drag.is_some_and(|drag| drag.picture.is_some())
    }

    /// Makes a drag of a press on a draggable element once the pointer has moved far
    /// enough. Runs before the frame's release, as a slow frame can hold both.
    pub(super) fn start_drag(&mut self, input: &UiInput, frame: &FrameContext) {
        let Some(drag) = &mut self.drag_drop else {
            return;
        };
        drag.at = input.pointer_position.unwrap_or(drag.at);
        let (x, y) = (drag.at.x - drag.start.x, drag.at.y - drag.start.y);
        if drag.picture.is_none() && x.hypot(y) >= DRAG_DISTANCE {
            let picture = frame.picture(&drag.source);
            drag.picture = Some(picture.unwrap_or_default());
            self.state.tooltip_hover = None;
        }
    }

    /// Notes a press on a draggable element, and moves on or drops the dragged one.
    /// Runs after the frame's press and release. `path` leads to the element under the
    /// pointer.
    pub(super) fn update_drag_drop(
        &mut self,
        input: &UiInput,
        path: &[ElementId],
        frame: &mut FrameContext,
    ) {
        if self.starts_press(input) {
            self.drag_drop = self.press_draggable(input, frame);
            return;
        }
        let Some(drag) = &self.drag_drop else {
            return;
        };
        if drag.picture.is_none() {
            if !input.pointer_down {
                self.drag_drop = None;
            }
            return;
        }
        let target = input
            .pointer_position
            .and_then(|_| frame.drop_target(drag, path));
        if input.pointer_down {
            frame.drag = Some(drag.report(DragPhase::Moving, target));
            let (at, delta_time) = (drag.at, input.delta_time);
            self.scroll_at_edge(at, path, frame.layout, delta_time);
        } else {
            frame.drag = Some(drag.report(DragPhase::Dropped, target));
            self.drag_drop = None;
        }
    }

    fn press_draggable(&self, input: &UiInput, frame: &FrameContext) -> Option<DragDrop> {
        let source = self.state.pressed.as_ref()?;
        let options = frame.root.find(source)?.drag_drop.as_ref()?;
        let start = input.pointer_position?;
        Some(DragDrop {
            source: source.clone(),
            value: options.value.clone()?,
            start,
            at: start,
            picture: None,
        })
    }

    /// Ends the drag without a drop.
    pub(super) fn cancel_drag(&mut self, frame: &mut FrameContext) {
        let drag = self.drag_drop.take();
        if let Some(drag) = drag.filter(|drag| drag.picture.is_some()) {
            frame.drag = Some(drag.report(DragPhase::Cancelled, None));
        }
    }

    /// Cancels the drag when Escape is among the frame's keys. That Escape does
    /// nothing else, and letting go of the button, in this frame or later, is no click
    /// and no drop.
    pub(super) fn cancel_drag_by_key(&mut self, input: &mut UiInput, frame: &mut FrameContext) {
        let is_escape = |event: &UiKeyboardEvent| *event == UiKeyboardEvent::Key(UiKey::Escape);
        if self.drags_element() && input.keyboard.iter().any(is_escape) {
            input.keyboard.retain(|event| !is_escape(event));
            self.release(&[], frame);
            self.cancel_drag(frame);
        }
    }

    /// Adds the picture of the dragged element over everything in `commands`.
    pub(super) fn paint_dragged(&self, commands: &mut Vec<PaintCommand>, view: UiRect) {
        let Some(drag) = &self.drag_drop else {
            return;
        };
        let Some(picture) = &drag.picture else {
            return;
        };
        let origin = picture.origin(drag.at, view);
        for command in &picture.commands {
            let mut command = command.clone();
            command.place(1.0, origin);
            command.fade(PICTURE_OPACITY);
            commands.push(command);
        }
    }
}

impl FrameContext<'_> {
    /// A picture of the element `source`, only as wide as its content.
    fn picture(&self, source: &ElementId) -> Option<Picture> {
        let element = self.root.find(source)?;
        let theme = self.root.theme_of(source, self.theme)?;
        let ui = self.ui.with_theme(theme, self.viewport.size());
        let node = self.layout.find(source)?;
        let options = element.drag_drop.as_ref();
        let element = options
            .and_then(|options| options.picture.as_ref())
            .unwrap_or(element);
        let node = lay_out_picture(element, node, LARGEST_PICTURE, &ui, self.viewport);
        Some(Picture {
            commands: collect_picture(element, &node),
            size: node.in_view(node.rect).size(),
            offset: PICTURE_OFFSET.scaled(node.scale.max(1.0)),
        })
    }

    /// The innermost element on `path` that takes what `drag` carries. Over its source
    /// there is none, so that a drag that goes nowhere changes nothing.
    fn drop_target(&self, drag: &DragDrop, path: &[ElementId]) -> Option<DropTarget> {
        let accepts = |id: &&ElementId| {
            let element = self.root.find(id).filter(|element| !element.disabled);
            let options = element.and_then(|element| element.drag_drop.as_ref());
            options.is_some_and(|options| options.accepts.contains(&drag.value.kind))
        };
        if path.contains(&drag.source) {
            return None;
        }
        let id = path.iter().rev().find(accepts)?;
        let node = self.layout.find(id)?;
        let rect = node.in_view(node.rect);
        let part = |at: f32, start: f32, length: f32| ((at - start) / length).clamp(0.0, 1.0);
        Some(DropTarget {
            id: id.clone(),
            at: UiPoint::new(
                part(drag.at.x, rect.min.x, rect.width()),
                part(drag.at.y, rect.min.y, rect.height()),
            ),
        })
    }
}

#[cfg(test)]
mod tests;
