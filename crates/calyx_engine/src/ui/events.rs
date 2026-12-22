use std::collections::HashMap;

use super::geometry::UiPoint;
use super::widgets::ElementId;

/// Pointer event kind emitted by the UI runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointerEventKind {
    PointerEnter,
    PointerLeave,
    PointerMove,
    PointerDown,
    PointerUp,
    Click,
    DragStart,
    Drag,
    DragEnd,
}

/// Event dispatch phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventPhase {
    Capture,
    Target,
    Bubble,
}

/// One dispatched event record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiEventRecord {
    pub element_id: ElementId,
    pub kind: PointerEventKind,
    pub phase: EventPhase,
}

/// A key the runtime UI reacts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiKey {
    Backspace,
    Delete,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Home,
    End,
    Enter,
    Escape,
    Tab,
}

/// One keyboard event of a UI frame, in the order the user made them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiKeyboardEvent {
    /// A key press, repeats included.
    Key(UiKey),
    /// Text typed on the keyboard, as the platform composed it.
    Text(String),
}

/// Pointer and keyboard input sample for one UI frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiInput {
    pub pointer_position: Option<UiPoint>,
    pub pointer_down: bool,
    pub delta_time: f32,
    /// The frame's key presses and typed text. The runtime hands them to the
    /// focused element only.
    pub keyboard: Vec<UiKeyboardEvent>,
}

/// Per-element response for the current frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ElementResponse {
    pub hovered: bool,
    pub pressed: bool,
    pub clicked: bool,
    pub dragged: bool,
    /// Whether the element holds keyboard focus at the end of the frame.
    pub focused: bool,
    /// The frame's keyboard events, on the element that held focus when they
    /// arrived.
    pub keyboard: Vec<UiKeyboardEvent>,
    /// A text field's value after this frame's edits, while it is focused and
    /// on the frame it loses focus.
    pub text: Option<String>,
    /// Whether this frame's edits changed a text field's value.
    pub changed: bool,
    /// Whether Enter submitted a text field this frame.
    pub submitted: bool,
}

/// What a HUD frame hands the next game update: the elements clicked, the
/// text fields being edited or submitted, and whether a field held the
/// keyboard.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudEvents {
    /// The elements clicked, in no particular order.
    pub clicked: Vec<ElementId>,
    /// Each text field's value, while it is focused and on the frame it loses
    /// focus.
    pub text: HashMap<ElementId, String>,
    /// The text fields Enter submitted.
    pub submitted: Vec<ElementId>,
    /// Whether a text field held keyboard focus during the frame, so that the
    /// frame's keys are the field's and not the game's.
    pub keyboard_captured: bool,
}
