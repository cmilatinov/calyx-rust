//! Dragging an element onto another one: what it carries, which elements take it,
//! and what a frame reports of it.

use super::element::Element;
use super::geometry::UiPoint;
use super::widgets::ElementId;

/// What a dragged element carries: a kind, by which the elements it is dropped on
/// take it or not, and a value of that kind, such as an id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragValue {
    pub kind: String,
    pub value: String,
}

/// What an element turned on for dragging and dropping.
#[derive(Default)]
pub(super) struct DragDropOptions {
    pub(super) value: Option<DragValue>,
    /// The kinds of value that can be dropped on it.
    pub(super) accepts: Vec<String>,
    /// What the pointer shows in place of a picture of the element.
    pub(super) picture: Option<Element>,
}

impl Element {
    /// Lets the player drag the element onto one that takes this `kind` of value
    /// with [`accept_drops`](Element::accept_drops). It needs an id. A picture of it, only
    /// as wide as its content, follows below the pointer, whose cursor is a closed hand.
    ///
    /// The drag begins once the pointer has moved 4 points. Before that the press is
    /// still a click, and after it no longer. It has to start on the element itself,
    /// so a button, a field or a slider with an id inside it keeps its presses.
    /// Escape cancels it.
    ///
    /// ```ignore
    /// // build_hud
    /// ListRow::new(text(&object.name)).build().id(&row_id)
    ///     .draggable("object", object.id.to_string())
    ///     .accept_drops(["object"])
    ///
    /// // update
    /// if let Some((value, at)) = input.hud_dropped_on(&row_id) {
    ///     // In the upper quarter of the row it goes before it.
    ///     self.move_object(&value.value, object.id, at.y < 0.25);
    /// }
    /// ```
    pub fn draggable(mut self, kind: impl Into<String>, value: impl Into<String>) -> Self {
        self.drag_drop.get_or_insert_default().value = Some(DragValue {
            kind: kind.into(),
            value: value.into(),
        });
        self
    }

    /// What follows the pointer while the player drags the element, in place of a
    /// picture of it, such as the element without its buttons. It gets the height of the
    /// element, and is at most as wide.
    pub fn drag_picture(mut self, picture: Element) -> Self {
        self.drag_drop.get_or_insert_default().picture = Some(picture);
        self
    }

    /// Lets the player drop dragged values of these `kinds` on the element. It needs
    /// an id. The innermost element under the pointer that takes the value gets it.
    /// An element is never a target for itself.
    pub fn accept_drops<K: Into<String>>(mut self, kinds: impl IntoIterator<Item = K>) -> Self {
        let options = self.drag_drop.get_or_insert_default();
        options.accepts.extend(kinds.into_iter().map(Into::into));
        self
    }
}

/// An element the player drags, in a frame in which it is dragged or let go.
#[derive(Clone, Debug, PartialEq)]
pub struct HudDrag {
    /// The element dragged. It may have left the UI since, such as a row that was
    /// scrolled out of its list.
    pub source: ElementId,
    pub value: DragValue,
    pub phase: DragPhase,
    /// The element under the pointer that takes the value. A drop without one does
    /// nothing by itself.
    pub target: Option<DropTarget>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragPhase {
    /// The pointer still holds it.
    Moving,
    /// The player let go of it in this frame.
    Dropped,
    /// Escape, a dialog that opened or a window that lost the focus ended the drag in this
    /// frame.
    Cancelled,
}

/// The element a dragged value is over or dropped on.
#[derive(Clone, Debug, PartialEq)]
pub struct DropTarget {
    pub id: ElementId,
    /// The pointer's place in the element, from 0 at its left and top edge to 1 at
    /// its right and bottom edge.
    pub at: UiPoint,
}

impl HudDrag {
    /// The value and the pointer's place in `id` while it is over that element.
    pub fn over(&self, id: &ElementId) -> Option<(&DragValue, UiPoint)> {
        self.target_in(DragPhase::Moving, id)
    }

    /// The value and the pointer's place in `id` when it was dropped on that element.
    pub fn dropped_on(&self, id: &ElementId) -> Option<(&DragValue, UiPoint)> {
        self.target_in(DragPhase::Dropped, id)
    }

    fn target_in(&self, phase: DragPhase, id: &ElementId) -> Option<(&DragValue, UiPoint)> {
        let target = self.target.as_ref()?;
        (self.phase == phase && target.id == *id).then_some((&self.value, target.at))
    }
}
