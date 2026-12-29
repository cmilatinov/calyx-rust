//! The runtime: what a HUD keeps between frames, and the steps of one frame.

mod colors;
mod dialogs;
mod drag_drop;
mod focus;
mod focus_stops;
mod gamepad;
mod lists;
mod menus;
pub(super) mod motions;
mod numbers;
mod options;
mod pointer;
mod scrolling;
mod sliders;
mod splits;
mod text_editing;
mod tooltips;
mod transitions;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::context::{UiContext, WidgetMemory};
use super::cursor::UiCursor;
use super::drag_drop::{DragValue, HudDrag};
use super::element::Element;
use super::events::{
    ElementResponse, HudDialog, HudEvents, NumberChange, UiEventRecord, UiInput, UiKeyboardEvent,
};
use super::geometry::{UiPoint, UiRect};
use super::layout::{hit_test_path, layout_tree, LayoutNode};
use super::list::ListViews;
use super::number_field::{NumberDrag, NumberFieldWidget};
use super::paint::PaintCommand;
use super::scroll_area::{ScrollDrag, ScrollPosition};
use super::slider::SliderDrag;
use super::split::SplitDrag;
use super::style::UiColor;
use super::text_field::TextEditState;
use super::theme::Theme;
use super::vector_field::{axis_ids, changed_vector};
use super::widgets::ElementId;
use crate::gamepad::DirectionSource;
use colors::ColorDrag;
use drag_drop::DragDrop;
use lists::BuildUi;
use menus::MenuState;
use motions::Motions;
use numbers::NumberTurn;
use text_editing::TextHistory;
use transitions::{repaint, AnimatedStyle, Restyled};

/// Cross-frame interaction state for a UI tree.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InteractionState {
    pub hovered: HashSet<ElementId>,
    pub pressed: Option<ElementId>,
    pub focused: Option<ElementId>,
    /// Whether the focused element shows its focus and uses the focus keys;
    /// see [`ElementResponse::focus_visible`].
    pub focus_visible: bool,
    /// The gamepad direction the player holds, while it acts again and again. It
    /// does only while focus stays where that direction put it.
    direction_repeat: Option<DirectionRepeat>,
    /// The focused text field's value, caret and selection, while a text field
    /// holds focus.
    pub(crate) text_edit: Option<TextEditState>,
    /// Whether the focused text field was submitted and kept focus, so that
    /// it starts over from the value the game builds it with.
    restart_text_edit: bool,
    /// What each element with a transition shows.
    animated_styles: HashMap<ElementId, AnimatedStyle>,
    captured: Option<ElementId>,
    previous_input: UiInput,
    drag_started: bool,
    /// Where each scroll area in the tree was scrolled to.
    scroll_positions: HashMap<ElementId, ScrollPosition>,
    scroll_drag: Option<ScrollDrag>,
    slider_drag: Option<SliderDrag>,
    split_drag: Option<SplitDrag>,
    number_drag: Option<NumberDrag>,
    color_drag: Option<ColorDrag>,
    /// The row of the option that Enter picks, in the option list in front.
    pub(super) marked_option: Option<ElementId>,
    /// The scroll area whose bar the pointer is over or drags.
    pub(super) lit_scroll_bar: Option<ElementId>,
    /// The open dialogs and popovers in the order they opened, the last in front.
    dialogs: Vec<OpenDialog>,
    /// Whether the pointer went down outside the dialog in front.
    pressed_outside: bool,
    menu: MenuState,
    /// The element the secondary button went down on.
    right_pressed: Option<ElementId>,
    /// Whether the secondary button went down outside a popover. Once that closes,
    /// the press counts for what lies there.
    right_pressed_outside: bool,
    /// The element with a tooltip under the pointer, and for how many seconds
    /// it has been.
    tooltip_hover: Option<(ElementId, f32)>,
}

/// A gamepad direction that acts again while it is held.
#[derive(Clone, Copy, Debug, PartialEq)]
struct DirectionRepeat {
    source: DirectionSource,
    /// How many seconds until it acts again.
    wait: f32,
}

/// A dialog or a popover in the tree.
#[derive(Clone, Debug, PartialEq)]
struct OpenDialog {
    id: ElementId,
    /// Whether it is a submenu, which the runtime opens and closes.
    submenu: bool,
    /// What gets focus back when it closes.
    focus_before: HeldFocus,
}

/// Which element holds focus, and whether it shows.
#[derive(Clone, Debug, PartialEq)]
struct HeldFocus {
    id: Option<ElementId>,
    visible: bool,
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
            marked_option,
            // [`UiRuntime::update_transitions`] tells what they change.
            animated_styles: _,
            scroll_positions,
            lit_scroll_bar,
            restart_text_edit: _,
            captured: _,
            previous_input: _,
            drag_started: _,
            scroll_drag: _,
            direction_repeat: _,
            // The elements hold the values, not the state.
            slider_drag: _,
            split_drag: _,
            number_drag: _,
            color_drag: _,
            dialogs,
            pressed_outside: _,
            menu,
            right_pressed: _,
            right_pressed_outside: _,
            // Compared by the tooltip it shows, as its time always runs.
            tooltip_hover: _,
        } = self;
        *hovered == other.hovered
            && *pressed == other.pressed
            && *focused == other.focused
            && *focus_visible == other.focus_visible
            && *text_edit == other.text_edit
            && *marked_option == other.marked_option
            && *scroll_positions == other.scroll_positions
            && *lit_scroll_bar == other.lit_scroll_bar
            && *dialogs == other.dialogs
            && menu.submenus == other.menu.submenus
            && self.hovered_tooltip() == other.hovered_tooltip()
    }
}

/// Complete UI frame result.
#[derive(Clone, Debug)]
pub struct UiFrame {
    pub layout: LayoutNode,
    pub paint_commands: Vec<PaintCommand>,
    /// The index of the first paint command that lies over the rest of the HUD: those of
    /// dialogs, popovers and tooltips, and the picture of what is dragged.
    pub floating: usize,
    pub events: Vec<UiEventRecord>,
    pub responses: HashMap<ElementId, ElementResponse>,
    /// Where in the view the pointer is, in points, also over nothing.
    pub pointer: Option<UiPoint>,
    pub consumed_pointer: bool,
    /// Whether a text field held keyboard focus at the start or the end of the frame, a
    /// part of a color picker visibly held it, or a menu or an option list is open, so
    /// that the frame's keys are the HUD's and not the game's.
    pub captured_keyboard: bool,
    /// Whether an element visibly held keyboard focus at the start or the end
    /// of the frame, a draggable element, a number or a color is dragged, or a dialog or
    /// popover is open, so that Tab, Enter, Space and Escape, and the D-pad, the left
    /// stick, A and B of a gamepad, are the HUD's and not the game's.
    pub captured_focus_keys: bool,
    /// Whether a number field held focus at the start or the end of the frame, so that
    /// the right stick and the right trigger of a gamepad are the HUD's and not the
    /// game's.
    pub captured_right_stick: bool,
    /// Whether a slider visibly held keyboard focus at the start or the end of
    /// the frame, so that Left and Right are the HUD's and not the game's.
    pub captured_slider_keys: bool,
    /// Whether the pointer was over a scroll area or dragged its bar, or a
    /// dialog is open, so that the wheel is the HUD's and not the game's.
    pub captured_wheel: bool,
    /// The text copied or cut from a text field in this frame. The host
    /// writes it to the system clipboard.
    pub copied_text: Option<String>,
    /// The cursor of the element that holds the pointer, or else of the one under
    /// it. The host shows it. With `None` the HUD leaves the cursor alone.
    pub cursor: Option<UiCursor>,
    /// The dialog or popover in front, while one is open.
    pub dialog: Option<HudDialog>,
    /// The element the player drags, or let go of in this frame.
    pub drag: Option<HudDrag>,
}

impl UiFrame {
    /// Whether the player asked to close the dialog, popover or menu `id` this
    /// frame.
    pub fn close_requested(&self, id: impl Into<ElementId>) -> bool {
        let dialog = self.dialog.as_ref();
        dialog.is_some_and(|dialog| dialog.close_requested && dialog.id == id.into())
    }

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

    /// The shares that the player gave the panes of the split `id` this frame, if they
    /// moved one of its lines. They add up to 1.
    pub fn split(&self, id: impl Into<ElementId>) -> Option<&[f32]> {
        self.responses
            .get(&id.into())
            .and_then(|response| response.split.as_deref())
    }

    /// The value dragged over the element `id`, which takes it, and the pointer's
    /// place in that element, from 0 to 1 along each side.
    pub fn dragged_over(&self, id: impl Into<ElementId>) -> Option<(&DragValue, UiPoint)> {
        self.drag.as_ref()?.over(&id.into())
    }

    /// The value dropped on the element `id` this frame, and the place as in
    /// [`Self::dragged_over`].
    pub fn dropped_on(&self, id: impl Into<ElementId>) -> Option<(&DragValue, UiPoint)> {
        self.drag.as_ref()?.dropped_on(&id.into())
    }

    /// The number the player set in the number field `id` this frame, if they did.
    pub fn number(&self, id: impl Into<ElementId>) -> Option<f64> {
        self.response(id).number
    }

    /// How the player changed the number field `id` this frame, if they did. A game
    /// that shows several numbers in one field changes each of them this way.
    pub fn number_change(&self, id: impl Into<ElementId>) -> Option<NumberChange> {
        let response = self.response(id);
        let by = response.number_by.map(NumberChange::By);
        by.or(response.number.map(NumberChange::To))
    }

    /// `values` with the parts the player set in the vector field `id` this frame, or
    /// `None` when they set none.
    pub fn vector<const N: usize>(
        &self,
        id: impl Into<ElementId>,
        values: [f64; N],
    ) -> Option<[f64; N]> {
        let number = |axis: &ElementId| self.responses.get(axis)?.number;
        changed_vector(&id.into(), values, number)
    }

    /// The id of the option the player picked in the option list `id` this frame, if
    /// they picked one.
    pub fn picked(&self, id: impl Into<ElementId>) -> Option<&str> {
        self.responses.get(&id.into())?.picked.as_deref()
    }

    /// The color the player set in the color picker `id` this frame, if they did.
    pub fn color(&self, id: impl Into<ElementId>) -> Option<UiColor> {
        self.response(id).color
    }

    /// Whether the player finished changing the number field, the color picker or a
    /// part of the vector field `id` this frame: they let go of it, typed a value or
    /// took back the drag with Escape. The frame also reports the last change, if there
    /// is one.
    pub fn edit_ended(&self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        let response = |id: &ElementId| self.responses.get(id);
        let ended = |id: &ElementId| response(id).is_some_and(|response| response.edit_ended);
        ended(&id) || axis_ids(&id).any(|axis| ended(&axis))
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
            right_clicked: self
                .responses
                .iter()
                .find_map(|(id, response)| Some((id.clone(), response.right_clicked?))),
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
            splits: self
                .responses
                .iter()
                .filter_map(|(id, response)| Some((id.clone(), response.split.clone()?)))
                .collect(),
            drag: self.drag.clone(),
            numbers: self
                .responses
                .iter()
                .filter_map(|(id, response)| Some((id.clone(), response.number?)))
                .collect(),
            color: self
                .responses
                .iter()
                .find_map(|(id, response)| Some((id.clone(), response.color?))),
            picked: self
                .responses
                .iter()
                .find_map(|(id, response)| Some((id.clone(), response.picked.clone()?))),
            edits_ended: self
                .responses
                .iter()
                .filter(|(_, response)| response.edit_ended)
                .map(|(id, _)| id.clone())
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
            right_stick_captured: self.captured_right_stick,
            wheel_captured: self.captured_wheel,
            dialog: self.dialog.clone(),
        }
    }

    pub fn response(&self, id: impl Into<ElementId>) -> ElementResponse {
        self.responses.get(&id.into()).cloned().unwrap_or_default()
    }

    pub fn clicked(&self, id: impl Into<ElementId>) -> bool {
        self.response(id).clicked
    }

    /// Whether a click on the element `id` this frame ended a double-click. It is also
    /// one of the [`Self::clicked`].
    pub fn double_clicked(&self, id: impl Into<ElementId>) -> bool {
        self.response(id).double_clicked
    }

    /// Where a right click on the element `id` landed this frame, in points of
    /// the view, if there was one.
    pub fn right_clicked(&self, id: impl Into<ElementId>) -> Option<UiPoint> {
        self.response(id).right_clicked
    }

    /// Whether the focused text field got an undo or redo shortcut this frame, so
    /// that the host leaves it alone.
    pub fn captured_undo(&self) -> bool {
        let is_undo = |event: &UiKeyboardEvent| {
            matches!(event, UiKeyboardEvent::Undo | UiKeyboardEvent::Redo)
        };
        let mut fields = self.responses.values().filter(|it| it.text.is_some());
        fields.any(|field| field.keyboard.iter().any(is_undo))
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
    /// Not part of the state, as the layout and the input do not know of them.
    motions: Motions,
    /// The edits of the focused text field. Not part of the state, which every
    /// frame copies.
    text_history: TextHistory,
    /// The list the focused text field is in.
    text_list: Option<ElementId>,
    /// What the lists of the last layout show, for the code that builds the next UI.
    lists: Arc<ListViews>,
    /// The element the pointer drags. Not part of the state, as the layout does not
    /// know of it.
    drag_drop: Option<DragDrop>,
    /// Not part of the state, as the elements were built from it.
    memory: Arc<WidgetMemory>,
    /// The number field whose text is edited, as it was when that began. A list need not
    /// build it any more when the edit ends.
    edited_number: Option<NumberFieldWidget>,
    /// The number the right stick of a gamepad changes.
    number_turn: Option<NumberTurn>,
}

/// What the steps of one frame act on, and what they report.
struct FrameContext<'a> {
    root: &'a Element,
    ui: &'a UiContext,
    theme: &'a Theme,
    /// The tree as the player saw it when they made the frame's input.
    layout: &'a LayoutNode,
    /// The part of `layout` that takes the keys: the dialog or popover in front, or
    /// all of it.
    top: &'a LayoutNode,
    /// What takes the pointer, from the front: `top`, and under a submenu the menus
    /// that lead to it.
    layers: Vec<&'a LayoutNode>,
    /// The one of `layers` under the pointer.
    under_pointer: Option<&'a LayoutNode>,
    /// The view, in points.
    viewport: UiRect,
    /// Whether the player asked to close the dialog or popover in front.
    close_requested: bool,
    events: Vec<UiEventRecord>,
    responses: HashMap<ElementId, ElementResponse>,
    /// The fields whose number or color a step, typing or the end of a drag changed.
    edited: Vec<ElementId>,
    copied_text: Option<String>,
    drag: Option<HudDrag>,
}

impl FrameContext<'_> {
    fn response(&mut self, id: &ElementId) -> &mut ElementResponse {
        self.responses.entry(id.clone()).or_default()
    }

    /// Ends the edits that are over in this frame, as those by steps and typing are at
    /// once. Those that took each other back changed nothing, so they have no end.
    fn end_edits(&mut self) {
        for id in std::mem::take(&mut self.edited) {
            let response = self.response(&id);
            response.edit_ended |= response.number.is_some() || response.color.is_some();
        }
    }
}

impl UiRuntime {
    /// [`Self::frame`] for the UI that `build` makes with the context it is given, which
    /// also tells its widgets what the runtime keeps for them.
    ///
    /// A frame calls it again when it turns out to show rows of a [`List`](super::List)
    /// that are not built, such as the first frame of a list and one in which it is
    /// scrolled or gets larger. It also does when the player picks a color in a
    /// [`ColorPicker`](super::ColorPicker) or searches an
    /// [`OptionList`](super::OptionList).
    pub fn build_frame(
        &mut self,
        ui: &UiContext,
        viewport: UiRect,
        input: UiInput,
        theme: &Theme,
        mut build: impl FnMut(&UiContext) -> Element,
    ) -> UiFrame {
        let root = build(&self.context(ui));
        self.run_frame(&root, ui, viewport, input, theme, Some(&mut build))
    }

    /// Lays out and paints `root` in `viewport` with `theme`, measuring its text
    /// with `ui`, and tells what `input` did to it. The viewport, the input and
    /// the paint commands are in points, whatever scale the theme has.
    ///
    /// A UI with a [`List`](super::List), a [`ColorPicker`](super::ColorPicker) or an
    /// [`OptionList`](super::OptionList) goes through [`Self::build_frame`] instead.
    pub fn frame(
        &mut self,
        root: &Element,
        ui: &UiContext,
        viewport: UiRect,
        input: UiInput,
        theme: &Theme,
    ) -> UiFrame {
        self.run_frame(root, ui, viewport, input, theme, None)
    }

    fn run_frame(
        &mut self,
        root: &Element,
        ui: &UiContext,
        viewport: UiRect,
        mut input: UiInput,
        theme: &Theme,
        mut build: Option<BuildUi>,
    ) -> UiFrame {
        let lay_out =
            |root: &Element, runtime: &Self| layout_tree(root, ui, viewport, theme, &runtime.state);
        let had_gamepad = self.state.focus_visible || self.state.top_dialog().is_some();
        let dialog_change = self.refresh_dialogs(root);
        let has_dialog = self.state.top_dialog().is_some();
        let hit_layout = lay_out(root, self);
        let (mut rebuilt, mut hit_layout) = self.complete_rows(hit_layout, ui, &mut build, lay_out);
        let scroll_requests = std::mem::take(&mut input.scroll_requests);
        let shows_rows = self.show_rows(&scroll_requests, &hit_layout);
        if shows_rows {
            let layout = lay_out(rebuilt.as_ref().unwrap_or(root), self);
            let (again, layout) = self.complete_rows(layout, ui, &mut build, lay_out);
            rebuilt = again.or(rebuilt);
            hit_layout = layout;
        }
        let root = rebuilt.as_ref().unwrap_or(root);
        // Nothing compares the animated styles, so they are not copied.
        let animated_styles = std::mem::take(&mut self.state.animated_styles);
        let state_before = self.state.clone();
        let memory_before = self.memory.clone();
        self.state.animated_styles = animated_styles;
        let layers = self.state.input_layers(&hit_layout);
        // Only the game closes the last of them.
        let closing = layers[layers.len() - 1];
        let pointed = input.pointer_position.and_then(|point| {
            let contains = |layer: &&LayoutNode| layer.in_view(layer.rect).contains(point);
            Some((layers.iter().copied().find(contains)?, point))
        });
        let mut frame = FrameContext {
            root,
            ui,
            theme,
            layout: &hit_layout,
            top: layers[0],
            layers,
            under_pointer: pointed.map(|(layer, _)| layer),
            viewport,
            close_requested: false,
            events: Vec::new(),
            responses: HashMap::new(),
            edited: Vec::new(),
            copied_text: None,
            drag: None,
        };
        // The ids from the root to the element under the pointer.
        let path = pointed
            .and_then(|(layer, point)| hit_test_path(layer, point))
            .unwrap_or_default();
        // A press on a disabled element is one on nothing.
        let under = path.last().zip(pointed);
        let under = under.and_then(|(id, (layer, _))| layer.find(id));
        let press_path = match under {
            Some(node) if node.disabled => &[],
            _ => path.as_slice(),
        };
        let held_pointer = self.holds_pointer();
        let held_keyboard = self.state.text_edit.is_some();
        let held_focus_keys = self.state.focus_visible;
        let held_drag = self.drags_element() || self.drags_value();
        let held_slider_keys = self.slider_has_focus(root);
        let held_color_keys = self.color_part_has_focus(root);
        let held_right_stick = self.edited_number.is_some();

        self.refresh_focus(&mut frame);
        let opened = dialog_change.is_some();
        if let Some(change) = dialog_change {
            self.change_dialog(change, &mut input, &mut frame);
        }
        if input.pointer_cancelled {
            self.let_go(&mut frame);
        }
        if self.pointer_moved(&input) || self.starts_press(&input) {
            self.state.menu.by_keys = false;
        }
        self.refresh_options(&input, &path, opened, &mut frame);
        let held_by_menu = frame.in_menu() || frame.option_list().is_some();
        self.update_hover(&input, &mut frame);
        self.hover_menu(&input, &path, &mut frame);
        if !self.drags_element() {
            self.update_tooltip(&input, &frame);
        }
        self.update_move(&input, &path, &mut frame);
        let captured_wheel = self.update_scroll(&input, &path, &hit_layout);
        self.drag_selection(&input, &frame);
        self.click_outside(&input, &path, &mut frame);
        self.start_drag(&input, &frame);
        let held_drag = held_drag || self.drags_element();
        self.cancel_drag_by_key(&mut input, &mut frame);
        self.update_press(&input, press_path, &mut frame);
        self.update_right_press(&input, press_path, &mut frame);
        self.click_text(&input, press_path, &frame);
        self.drag_slider(&input, &mut frame);
        self.drag_split(&input, &mut frame);
        self.update_drag_drop(&input, &path, &mut frame);
        self.drag_number(&input, &mut frame);
        self.drag_color(&input, &mut frame);
        // The request comes after the press, so a press that made the game
        // focus an element does not take that focus away again.
        if let Some(request) = input.focus_request.take() {
            if self.apply_focus_request(request, &mut frame) {
                input.keyboard.clear();
                input.gamepad = Default::default();
            }
        }
        self.route_keyboard(&input, &mut frame);
        self.route_gamepad(&input, had_gamepad, &mut frame);
        self.pick_menu_item(&mut frame);
        self.leave_scrolled_field(&state_before, &mut frame);
        self.pick_clicked_option(&mut frame);
        frame.end_edits();
        self.keep_color_drag(&frame);
        self.report_focus(&mut frame);
        self.scroll_to_caret(&frame);
        let cursor = self.cursor(&path, &frame);
        let restyled = self.update_transitions(root, theme, input.delta_time);
        let delta_time = input.delta_time;
        let pointer = input.pointer_position;
        self.state.previous_input = UiInput {
            keyboard: Vec::new(),
            ..input
        };

        let FrameContext {
            events,
            responses,
            copied_text,
            close_requested,
            drag,
            ..
        } = frame;
        let dialog = closing.id.clone().zip(closing.dialog.as_ref());
        let dialog = dialog.map(|(id, dialog)| HudDialog {
            id,
            closable: dialog.closable,
            close_requested,
        });
        // What the frame did shows in this frame, not the next one.
        let mut rebuilt = None;
        if let Some(build) = build.as_mut().filter(|_| self.memory != memory_before) {
            rebuilt = Some(build(&self.context(ui)));
        }
        let layout = if rebuilt.is_some()
            || restyled == Restyled::Layout
            || !self.state.lays_out_like(&state_before)
        {
            let layout = lay_out(rebuilt.as_ref().unwrap_or(root), self);
            let (again, layout) = self.complete_rows(layout, ui, &mut build, lay_out);
            rebuilt = again.or(rebuilt);
            layout
        } else {
            if restyled == Restyled::Paint {
                repaint(&mut hit_layout, &self.state);
            }
            hit_layout
        };
        self.note_painted_rows(&layout);
        let root = rebuilt.as_ref().unwrap_or(root);
        let (mut paint_commands, floating) = self.paint(root, &layout, viewport, delta_time);
        self.paint_dragged(&mut paint_commands, viewport);
        UiFrame {
            layout,
            paint_commands,
            floating,
            events,
            responses,
            pointer,
            consumed_pointer: !path.is_empty()
                || held_pointer
                || self.holds_pointer()
                || has_dialog,
            captured_keyboard: held_keyboard
                || self.state.text_edit.is_some()
                || held_by_menu
                || held_color_keys
                || self.color_part_has_focus(root),
            captured_focus_keys: held_focus_keys
                || self.state.focus_visible
                || has_dialog
                || held_drag,
            captured_slider_keys: held_slider_keys || self.slider_has_focus(root),
            captured_right_stick: held_right_stick || self.edited_number.is_some(),
            captured_wheel: captured_wheel || has_dialog,
            copied_text,
            cursor,
            dialog,
            drag,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
