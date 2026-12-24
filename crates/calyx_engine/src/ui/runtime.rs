//! The runtime: what a HUD keeps between frames, and the steps of one frame.

mod focus;
mod pointer;
mod scrolling;
mod sliders;
mod text_editing;
mod transitions;

use std::collections::{HashMap, HashSet};

use super::context::UiContext;
use super::element::Element;
use super::events::{ElementResponse, HudEvents, UiEventRecord, UiInput};
use super::geometry::UiRect;
use super::layout::{hit_test_path, layout_tree, LayoutNode};
use super::paint::{collect_paint_commands, PaintCommand};
use super::scroll_area::{ScrollDrag, ScrollPosition};
use super::slider::SliderDrag;
use super::text_field::TextEditState;
use super::theme::Theme;
use super::widgets::ElementId;

/// Cross-frame interaction state for a UI tree.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InteractionState {
    pub hovered: HashSet<ElementId>,
    pub pressed: Option<ElementId>,
    pub focused: Option<ElementId>,
    /// Whether the focused element shows its focus and uses the focus keys;
    /// see [`ElementResponse::focus_visible`].
    pub focus_visible: bool,
    /// The focused text field's value, caret and selection, while a text field
    /// holds focus.
    pub(crate) text_edit: Option<TextEditState>,
    /// Whether the focused text field was submitted and kept focus, so that
    /// it starts over from the value the game builds it with.
    restart_text_edit: bool,
    hover_transition: HashMap<ElementId, f32>,
    pressed_transition: HashMap<ElementId, f32>,
    captured: Option<ElementId>,
    previous_input: UiInput,
    drag_started: bool,
    /// Where each scroll area in the tree was scrolled to.
    scroll_positions: HashMap<ElementId, ScrollPosition>,
    scroll_drag: Option<ScrollDrag>,
    slider_drag: Option<SliderDrag>,
    /// The scroll area whose bar the pointer is over or drags.
    pub(super) lit_scroll_bar: Option<ElementId>,
}

impl InteractionState {
    /// Whether a tree has the same layout in this state as in `other`, going
    /// by everything [`layout_tree`] reads.
    fn lays_out_like(&self, other: &Self) -> bool {
        // Names every field, so that a new one has to be sorted here too.
        let Self {
            hovered,
            pressed,
            focused,
            focus_visible,
            text_edit,
            hover_transition,
            pressed_transition,
            scroll_positions,
            lit_scroll_bar,
            restart_text_edit: _,
            captured: _,
            previous_input: _,
            drag_started: _,
            scroll_drag: _,
            // The element holds the slider's value, not the state.
            slider_drag: _,
        } = self;
        *hovered == other.hovered
            && *pressed == other.pressed
            && *focused == other.focused
            && *focus_visible == other.focus_visible
            && *text_edit == other.text_edit
            && *hover_transition == other.hover_transition
            && *pressed_transition == other.pressed_transition
            && *scroll_positions == other.scroll_positions
            && *lit_scroll_bar == other.lit_scroll_bar
    }
}

/// Complete UI frame result.
#[derive(Clone, Debug)]
pub struct UiFrame {
    pub layout: LayoutNode,
    pub paint_commands: Vec<PaintCommand>,
    pub events: Vec<UiEventRecord>,
    pub responses: HashMap<ElementId, ElementResponse>,
    pub consumed_pointer: bool,
    /// Whether a text field held keyboard focus at the start or the end of
    /// the frame, so that the frame's keys are its and not the game's.
    pub captured_keyboard: bool,
    /// Whether an element visibly held keyboard focus at the start or the end
    /// of the frame, so that Tab, Enter, Space and Escape are the HUD's and
    /// not the game's.
    pub captured_focus_keys: bool,
    /// Whether a slider visibly held keyboard focus at the start or the end of
    /// the frame, so that Left and Right are the HUD's and not the game's.
    pub captured_slider_keys: bool,
    /// Whether the pointer was over a scroll area or dragged its bar, so that
    /// the wheel is the HUD's and not the game's.
    pub captured_wheel: bool,
    /// The text copied or cut from a text field in this frame. The host
    /// writes it to the system clipboard.
    pub copied_text: Option<String>,
}

impl UiFrame {
    /// The text field `id`'s value after this frame's edits, while it is
    /// focused and on the frame it loses focus.
    pub fn text(&self, id: impl Into<ElementId>) -> Option<&str> {
        self.responses
            .get(&id.into())
            .and_then(|response| response.text.as_deref())
    }

    /// Whether Enter submitted the text field `id` this frame.
    pub fn submitted(&self, id: impl Into<ElementId>) -> bool {
        self.response(id).submitted
    }

    /// The value the player moved the slider `id` to this frame, if they did.
    pub fn slider(&self, id: impl Into<ElementId>) -> Option<f32> {
        self.response(id).slider
    }

    /// The element holding keyboard focus at the end of the frame.
    pub fn focused(&self) -> Option<&ElementId> {
        self.responses
            .iter()
            .find(|(_, response)| response.focused)
            .map(|(id, _)| id)
    }

    /// What this frame hands the next game update.
    pub fn hud_events(&self) -> HudEvents {
        HudEvents {
            clicked: self.clicked_ids().cloned().collect(),
            pointer: self.events.clone(),
            text: self
                .responses
                .iter()
                .filter_map(|(id, response)| Some((id.clone(), response.text.clone()?)))
                .collect(),
            sliders: self
                .responses
                .iter()
                .filter_map(|(id, response)| Some((id.clone(), response.slider?)))
                .collect(),
            submitted: self
                .responses
                .iter()
                .filter(|(_, response)| response.submitted)
                .map(|(id, _)| id.clone())
                .collect(),
            keyboard_captured: self.captured_keyboard,
            focused: self.focused().cloned(),
            focus_keys_captured: self.captured_focus_keys,
            slider_keys_captured: self.captured_slider_keys,
            wheel_captured: self.captured_wheel,
        }
    }

    pub fn response(&self, id: impl Into<ElementId>) -> ElementResponse {
        self.responses.get(&id.into()).cloned().unwrap_or_default()
    }

    pub fn clicked(&self, id: impl Into<ElementId>) -> bool {
        self.response(id).clicked
    }

    pub fn hovered(&self, id: impl Into<ElementId>) -> bool {
        self.response(id).hovered
    }

    /// The elements clicked this frame, in no particular order.
    pub fn clicked_ids(&self) -> impl Iterator<Item = &ElementId> {
        self.responses
            .iter()
            .filter(|(_, response)| response.clicked)
            .map(|(id, _)| id)
    }
}

/// Runtime that resolves one UI tree per frame.
#[derive(Clone, Debug, Default)]
pub struct UiRuntime {
    pub state: InteractionState,
}

/// What the steps of one frame act on, and what they report.
struct FrameContext<'a> {
    root: &'a Element,
    ui: &'a UiContext,
    /// The tree as the player saw it when they made the frame's input.
    layout: &'a LayoutNode,
    events: Vec<UiEventRecord>,
    responses: HashMap<ElementId, ElementResponse>,
    copied_text: Option<String>,
}

impl FrameContext<'_> {
    fn response(&mut self, id: &ElementId) -> &mut ElementResponse {
        self.responses.entry(id.clone()).or_default()
    }
}

impl UiRuntime {
    /// Lays out and paints `root` in `viewport` with `theme`, measuring its text
    /// with `ui`, and tells what `input` did to it. The viewport, the input and
    /// the paint commands are in points, whatever scale the theme has.
    pub fn frame(
        &mut self,
        root: &Element,
        ui: &UiContext,
        viewport: UiRect,
        mut input: UiInput,
        theme: &Theme,
    ) -> UiFrame {
        let state_before = self.state.clone();
        let hit_layout = layout_tree(root, ui, viewport, theme, &self.state);
        let mut frame = FrameContext {
            root,
            ui,
            layout: &hit_layout,
            events: Vec::new(),
            responses: HashMap::new(),
            copied_text: None,
        };
        // The ids from the root to the element under the pointer.
        let path = input
            .pointer_position
            .and_then(|point| hit_test_path(&hit_layout, point))
            .unwrap_or_default();
        // A press on a disabled element is one on nothing.
        let under = path.last().and_then(|id| hit_layout.find(id));
        let press_path = match under {
            Some(node) if node.disabled => &[],
            _ => path.as_slice(),
        };
        let held_pointer = self.holds_pointer();
        let held_keyboard = self.state.text_edit.is_some();
        let held_focus_keys = self.state.focus_visible;
        let held_slider_keys = self.slider_has_focus(root);

        self.refresh_focus(&frame);
        self.update_hover(&input, &mut frame);
        self.update_move(&input, &path, &mut frame);
        let captured_wheel = self.update_scroll(&input, &path, &hit_layout);
        self.drag_selection(&input, &frame);
        self.update_press(&input, press_path, &mut frame);
        self.click_text(&input, press_path, &frame);
        self.drag_slider(&input, &mut frame);
        // The request comes after the press, so a press that made the game
        // focus an element does not take that focus away again.
        if let Some(request) = input.focus_request.take() {
            if self.apply_focus_request(request, &mut frame) {
                input.keyboard.clear();
            }
        }
        self.route_keyboard(&input, &mut frame);
        self.scroll_to_caret(&frame);
        self.update_transitions(root, theme, input.delta_time);
        self.state.previous_input = UiInput {
            keyboard: Vec::new(),
            ..input
        };

        let FrameContext {
            events,
            responses,
            copied_text,
            ..
        } = frame;
        // What the frame did shows in this frame, not the next one.
        let layout = if self.state.lays_out_like(&state_before) {
            hit_layout
        } else {
            layout_tree(root, ui, viewport, theme, &self.state)
        };
        let paint_commands = collect_paint_commands(root, &layout);
        UiFrame {
            layout,
            paint_commands,
            events,
            responses,
            consumed_pointer: !path.is_empty() || held_pointer || self.holds_pointer(),
            captured_keyboard: held_keyboard || self.state.text_edit.is_some(),
            captured_focus_keys: held_focus_keys || self.state.focus_visible,
            captured_slider_keys: held_slider_keys || self.slider_has_focus(root),
            captured_wheel,
            copied_text,
        }
    }
}

#[cfg(test)]
mod tests;
