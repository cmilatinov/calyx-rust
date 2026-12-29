use std::collections::HashMap;

use super::drag_drop::HudDrag;
use super::geometry::UiPoint;
use super::style::UiColor;
use super::vector_field::{axis_ids, changed_vector};
use super::widgets::ElementId;
use crate::gamepad::GamepadFrame;

/// Pointer event kind emitted by the UI runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointerEventKind {
    PointerEnter,
    PointerLeave,
    PointerMove,
    PointerDown,
    PointerUp,
    Click,
    /// The secondary button went down and came up over the same element.
    RightClick,
    DragStart,
    Drag,
    DragEnd,
}

/// Where an event is on its way when it reaches an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventPhase {
    /// On the way down to an element inside this one.
    Capture,
    /// At the element it started on.
    Target,
    /// On the way back up from an element inside this one.
    Bubble,
}

/// One pointer event reaching one element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiEventRecord {
    /// The element it reached.
    pub element_id: ElementId,
    pub kind: PointerEventKind,
    pub phase: EventPhase,
    /// The element it started on.
    pub target: ElementId,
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
    /// Left with Shift held.
    ShiftArrowLeft,
    /// Right with Shift held.
    ShiftArrowRight,
    /// Home with Shift held.
    ShiftHome,
    /// End with Shift held.
    ShiftEnd,
    /// Backspace with Ctrl held.
    CtrlBackspace,
    /// Delete with Ctrl held.
    CtrlDelete,
    /// Left with Ctrl held.
    CtrlArrowLeft,
    /// Right with Ctrl held.
    CtrlArrowRight,
    /// Left with Ctrl and Shift held.
    CtrlShiftArrowLeft,
    /// Right with Ctrl and Shift held.
    CtrlShiftArrowRight,
    Enter,
    Escape,
    Space,
    Tab,
    /// Tab with Shift held.
    ShiftTab,
}

/// One keyboard event of a UI frame, in the order the user made them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiKeyboardEvent {
    /// A key press, repeats included.
    Key(UiKey),
    /// Text typed on the keyboard, as the platform composed it, or pasted.
    Text(String),
    /// The shortcut that selects everything, Ctrl+A.
    SelectAll,
    /// The platform's copy shortcut.
    Copy,
    /// The platform's cut shortcut.
    Cut,
    /// The shortcut that takes back an edit, Ctrl+Z.
    Undo,
    /// The shortcut that makes an edit again, Ctrl+Y or Ctrl+Shift+Z.
    Redo,
}

/// Where game code moves keyboard focus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FocusRequest {
    /// To the element with this id.
    Focus(ElementId),
    /// Away from every element.
    Clear,
}

/// Which row of a [`List`](super::List) game code brings into view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScrollRequest {
    pub list: ElementId,
    /// The index of the row, or of the cell in a grid.
    pub row: usize,
}

/// Pointer, keyboard and gamepad input sample for one UI frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiInput {
    pub pointer_position: Option<UiPoint>,
    pub pointer_down: bool,
    pub secondary_down: bool,
    /// Whether the buttons came up in this frame without the player letting go, as the
    /// window lost the focus. What the pointer held is then neither clicked nor dropped.
    pub pointer_cancelled: bool,
    /// Whether Shift is held, which makes the steps of a number finer.
    pub shift_down: bool,
    /// Whether the primary button came up in this frame as the end of a
    /// double-click.
    pub double_clicked: bool,
    /// How far the wheel moved, in points. Positive moves the content down,
    /// towards its start.
    pub scroll: f32,
    pub delta_time: f32,
    /// The frame's key presses and typed text. The runtime hands them to the
    /// focused element only, except for Tab.
    pub keyboard: Vec<UiKeyboardEvent>,
    /// The D-pad and the left stick move focus, A clicks and B goes back.
    pub gamepad: GamepadFrame,
    /// Where the game asked to move focus since the last frame. A request
    /// that moves focus drops the frame's keyboard events and gamepad presses:
    /// they were made before the element had focus.
    pub focus_request: Option<FocusRequest>,
    /// The rows the game asked to show since the last frame. They apply before
    /// everything else in the frame, so that it can also focus something in such a
    /// row.
    pub scroll_requests: Vec<ScrollRequest>,
    /// Whether the game binds Tab, so that it only moves focus while an
    /// element [visibly](ElementResponse::focus_visible) holds it.
    pub game_binds_tab: bool,
    /// Whether the game binds a button of the D-pad, which then moves focus
    /// under the same condition as Tab.
    pub game_binds_dpad: bool,
    /// Whether the game binds the left stick, which then moves focus under the
    /// same condition as Tab.
    pub game_binds_left_stick: bool,
}

/// How the player changed a number field, for a game that changes several numbers
/// with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NumberChange {
    /// They typed this number, which all of them become.
    To(f64),
    /// They dragged or stepped it by this much, which each of them changes by.
    By(f64),
}

/// Per-element response for the current frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ElementResponse {
    pub hovered: bool,
    pub pressed: bool,
    /// Whether a click that started on the element reached it.
    pub clicked: bool,
    /// Whether that click ended a double-click.
    pub double_clicked: bool,
    /// Where in the view, in points, a right click on the element landed.
    pub right_clicked: Option<UiPoint>,
    pub dragged: bool,
    /// Whether the element holds keyboard focus at the end of the frame.
    pub focused: bool,
    /// Whether the element's keyboard focus shows: it is a text field, or
    /// Tab, a gamepad or game code focused it. Focus from a pointer press on any other
    /// element does not show, and is then only where Tab starts from.
    pub focus_visible: bool,
    /// The frame's keyboard events, on the element that held focus when they
    /// arrived.
    pub keyboard: Vec<UiKeyboardEvent>,
    /// A text field's value after this frame's edits, while it is focused and
    /// on the frame it loses focus.
    pub text: Option<String>,
    /// Whether this frame's edits changed a text field's value.
    pub changed: bool,
    /// The value the player moved a slider to in this frame, unless the game
    /// built it with that value.
    pub slider: Option<f32>,
    /// The shares of a split whose line the player moved in this frame. They add up
    /// to 1.
    pub split: Option<Vec<f32>>,
    /// The number the player set in a number field in this frame.
    pub number: Option<f64>,
    /// How much a drag, an arrow key or a gamepad changed that number, or `None` when
    /// the player typed it.
    pub number_by: Option<f64>,
    /// The color the player set in a color picker in this frame.
    pub color: Option<UiColor>,
    /// Whether the player finished changing a number field or a color picker in this
    /// frame.
    pub edit_ended: bool,
    /// The id of the option the player picked in an option list in this frame.
    pub picked: Option<String>,
    /// Whether Enter submitted a text field this frame.
    pub submitted: bool,
}

/// The dialog or popover in front at the end of a frame, which alone takes input.
/// While a submenu is in front, it is the menu that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HudDialog {
    pub id: ElementId,
    /// Whether the player can ask to close it.
    pub closable: bool,
    /// Whether Escape, B on a gamepad, a click outside or a picked menu item asked
    /// to close it in this frame.
    pub close_requested: bool,
}

/// What a HUD frame hands the next game update: the elements clicked, the
/// pointer events, the text fields being edited or submitted, the sliders
/// moved, the element holding keyboard focus, and which keys the HUD used.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudEvents {
    /// The elements clicked, in no particular order.
    pub clicked: Vec<ElementId>,
    /// The element right-clicked, and where in the view, in points.
    pub right_clicked: Option<(ElementId, UiPoint)>,
    /// Every pointer event at every element it reached, in order.
    pub pointer: Vec<UiEventRecord>,
    /// Each text field's value, while it is focused and on the frame it loses
    /// focus.
    pub text: HashMap<ElementId, String>,
    /// The value of each slider the player moved.
    pub sliders: HashMap<ElementId, f32>,
    /// The shares of each split of which the player moved a line.
    pub splits: HashMap<ElementId, Vec<f32>>,
    /// The element the player drags, or let go of in the frame.
    pub drag: Option<HudDrag>,
    /// The number the player set in each number field.
    pub numbers: HashMap<ElementId, f64>,
    /// Whether a number field held focus during the frame, so that the right stick and
    /// the right trigger of a gamepad are the HUD's and not the game's.
    pub right_stick_captured: bool,
    /// The color picker in which the player set a color.
    pub color: Option<(ElementId, UiColor)>,
    /// The number fields and color pickers that the player finished changing.
    pub edits_ended: Vec<ElementId>,
    /// The option list in which the player picked an option, and the id of that.
    pub picked: Option<(ElementId, String)>,
    /// The text fields Enter submitted.
    pub submitted: Vec<ElementId>,
    /// Whether a text field held keyboard focus or a menu was open during the
    /// frame, so that the frame's keys are the HUD's and not the game's.
    pub keyboard_captured: bool,
    /// The element holding keyboard focus at the end of the frame.
    pub focused: Option<ElementId>,
    /// Whether an element visibly held keyboard focus, a draggable element was dragged
    /// or a dialog or popover was open during the frame, so that Tab, Enter, Space and Escape, and the D-pad, the
    /// left stick, A and B of a gamepad, are the HUD's and not the game's.
    pub focus_keys_captured: bool,
    /// Whether a slider visibly held keyboard focus during the frame, so that
    /// Left and Right are the HUD's and not the game's.
    pub slider_keys_captured: bool,
    /// Whether the pointer was over a scroll area or dragged its bar, or a
    /// dialog is open, so that the wheel is the HUD's and not the game's.
    pub wheel_captured: bool,
    /// The dialog or popover in front, while one is open.
    pub dialog: Option<HudDialog>,
}

impl HudEvents {
    /// `values` with the parts the player set in the vector field `id`, or `None` when
    /// they set none.
    pub fn vector<const N: usize>(&self, id: &ElementId, values: [f64; N]) -> Option<[f64; N]> {
        changed_vector(id, values, |axis| self.numbers.get(axis).copied())
    }

    /// Whether the player finished changing the number field, the color picker or a
    /// part of the vector field `id`.
    pub fn edit_ended(&self, id: &ElementId) -> bool {
        let ended = |id: &ElementId| self.edits_ended.contains(id);
        ended(id) || axis_ids(id).any(|axis| ended(&axis))
    }
}
