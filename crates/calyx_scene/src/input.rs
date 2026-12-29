use std::collections::BTreeMap;
use std::io::Error;
use std::path::Path;
use std::sync::Arc;

use crate as calyx_engine;
use crate::assets::error::{AssetError, AssetErrorKind};
use crate::assets::AssetHandle;
use crate::assets::{Asset, AssetRegistry, LoadedAsset};
use crate::registries::Registries;
use crate::scene::SceneHud;
use crate::ui::{
    DragValue, ElementId, FocusRequest, HudDrag, HudEvents, ScrollRequest, UiColor, UiEventRecord,
    UiInput, UiPoint, UiRect,
};
use crate::utils::TypeUuid;
use nalgebra_glm::{vec2, Vec2};
use serde::{Deserialize, Serialize};

/// The keys, mouse buttons and modifier keys that bindings and
/// [`Input::drag_delta`] name, so a game needs no egui of its own.
pub use egui::{Key, Modifiers, PointerButton};

mod gamepad;
mod gamepad_reader;

pub use self::gamepad::{GamepadAxisBinding, DEFAULT_DEAD_ZONE};
use self::gamepad::{HudGamepad, HudGamepadUse};
pub use self::gamepad_reader::GamepadReader;
pub use calyx_ui::gamepad::{
    ActionState, GamepadButton, GamepadFrame, GamepadState, GamepadStickAxis,
};

/// Name of the project asset (`input.cxinput`) holding the project's action map.
pub const PROJECT_ACTION_MAP_NAME: &str = "input";

/// Persistent input state that carries the action map and pointer history across frames.
#[derive(Clone, TypeUuid)]
#[uuid = "5b0a8e0f-3c1d-4a59-9d52-7f6b2a1c8e47"]
pub struct InputState {
    /// Pass and pointer position of the last cursor sample, used for cursor deltas.
    last_cursor_sample: Option<CursorSample>,
    /// Action map used to interpret raw egui input.
    action_map: ActionMapSource,
    /// What the host's last HUD frame reported, until the next [`Input`]
    /// takes it.
    hud: HudEvents,
    /// Where the game asked to move HUD focus, until the next HUD frame takes
    /// it.
    hud_focus_request: Option<FocusRequest>,
    /// The rows of HUD lists the game asked to show, for the next HUD frame.
    hud_scroll_requests: Vec<ScrollRequest>,
    /// The gamepad inputs that are the HUD's: while it uses the gamepad, and
    /// until the player lets go of what they held then.
    hud_gamepad: HudGamepad,
    /// The gamepad state of this frame and of the last.
    gamepad: GamepadFrame,
    /// Whether the game asked for the mouse since the host last looked.
    mouse_requested: bool,
    /// Whether the host's window holds the mouse for the game.
    mouse_captured: bool,
}

/// Cursor movement sampled during one egui pass, shared by every input surface in it.
#[derive(Clone, Copy)]
struct CursorSample {
    pass: u64,
    pos: Option<egui::Pos2>,
    delta: egui::Vec2,
}

/// Where the active action map lives.
#[derive(Clone)]
enum ActionMapSource {
    /// A map owned by the input state.
    Owned(Arc<ActionMap>),
    /// A project asset handle, so hot reloads reach the running input.
    Asset(AssetHandle<ActionMap>),
}

impl ActionMapSource {
    fn with<R>(&self, reader: impl FnOnce(&ActionMap) -> R) -> R {
        match self {
            Self::Owned(map) => reader(map),
            Self::Asset(map) => reader(&map.read()),
        }
    }
}

impl Default for InputState {
    fn default() -> Self {
        Self::new(ActionMap::default())
    }
}

impl InputState {
    /// Creates input state that interprets input through `action_map`.
    pub fn new(action_map: ActionMap) -> Self {
        Self {
            last_cursor_sample: None,
            action_map: ActionMapSource::Owned(Arc::new(action_map)),
            hud: HudEvents::default(),
            hud_focus_request: None,
            hud_scroll_requests: Vec::new(),
            hud_gamepad: HudGamepad::default(),
            gamepad: GamepadFrame::default(),
            mouse_requested: false,
            mouse_captured: false,
        }
    }

    /// Keeps the mouse for the game in this frame: the cursor hides and stays in
    /// place, and [`Input::pointer_motion`] goes on reporting how the mouse moves,
    /// as looking around in first person needs. A game calls it on every update
    /// for as long as it wants the mouse. In a frame without the call, while it is
    /// paused, and while its window or the editor's Game panel does not have the
    /// input, the mouse is free.
    ///
    /// ```ignore
    /// if !self.menu_open {
    ///     resources.input.capture_mouse();
    ///     self.look(input.pointer_motion());
    /// }
    /// ```
    pub fn capture_mouse(&mut self) {
        self.mouse_requested = true;
    }

    /// Whether the game holds the mouse, as of the last frame.
    pub fn mouse_is_captured(&self) -> bool {
        self.mouse_captured
    }

    /// Captures or frees the mouse of `ctx`'s window, as the game asked since the
    /// last call. A host calls it once a frame, after the update and before
    /// [`UiHost::show_cursor`](crate::ui::UiHost::show_cursor), with whether the
    /// game has the input.
    pub fn apply_mouse_capture(&mut self, ctx: &egui::Context, is_active: bool) {
        let requested = std::mem::take(&mut self.mouse_requested);
        let capture = requested && is_active && ctx.input(|input| input.focused);
        if capture != self.mouse_captured {
            // A window on X11 cannot lock the mouse, so it at least keeps it in.
            let grabs: &[_] = if capture {
                &[egui::CursorGrab::Confined, egui::CursorGrab::Locked]
            } else {
                &[egui::CursorGrab::None]
            };
            for &grab in grabs {
                ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(grab));
            }
            self.mouse_captured = capture;
        }
        if capture {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
    }

    /// Replaces the active action map, no longer following the project asset.
    pub fn set_action_map(&mut self, action_map: ActionMap) {
        self.action_map = ActionMapSource::Owned(Arc::new(action_map));
    }

    /// Follows the project's action map asset when one exists. A project without
    /// one keeps the current map; a map that fails to load is reported as an error
    /// and also leaves the current map in place. Hot reloads of the asset apply to
    /// later frames.
    pub fn load_project_action_map(&mut self, assets: &AssetRegistry) -> Result<(), AssetError> {
        match assets.load::<ActionMap>(PROJECT_ACTION_MAP_NAME) {
            Ok(action_map) => {
                self.action_map = ActionMapSource::Asset(action_map);
                Ok(())
            }
            Err(error) if error.kind == AssetErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Records this frame's gamepad state. A host calls it once a frame,
    /// before [`Input::from_ctx`] and whether or not the game is active: a
    /// button is just pressed or just released when it differs from the call
    /// before, so a pad that disconnects releases what it held.
    pub fn set_gamepad(&mut self, state: GamepadState) {
        self.gamepad.advance(state);
    }

    /// The gamepad in this frame and the last, for a UI of the host beside the game.
    pub fn gamepad(&self) -> GamepadFrame {
        self.gamepad
    }

    /// Records what the host's HUD frame reported: its pointer events and
    /// clicks, its text field edits and submits, the sliders moved, and which
    /// keys the HUD used. The next [`Input::from_ctx`] on this state takes them, so
    /// the scene update after that HUD frame sees each once, through
    /// [`Input::hud_clicked`], [`Input::hud_pointer_events`],
    /// [`Input::hud_text`], [`Input::hud_submitted`], [`Input::hud_slider`] and the like,
    /// and its bindings on keys the HUD used stay quiet. A call replaces anything no
    /// update took yet.
    pub fn set_hud_events(&mut self, events: HudEvents) {
        self.hud = events;
    }

    /// Focuses the HUD element `id` in the next HUD frame, also when it first
    /// appears in that frame; [`Input::hud_focused`] then reports it. The key
    /// press that made the game call this does not reach the element, so the
    /// key that opens a chat is not typed into it. An element that takes no
    /// clicks cannot be focused, and asking for one that already is changes
    /// nothing. The last call before the HUD frame wins.
    ///
    /// ```ignore
    /// if input.action("open_chat").just_pressed() {
    ///     resources.input.focus_hud("chat-message");
    /// }
    /// ```
    pub fn focus_hud(&mut self, id: impl Into<ElementId>) {
        self.hud_focus_request = Some(FocusRequest::Focus(id.into()));
    }

    /// Takes keyboard focus from the HUD in the next HUD frame.
    pub fn clear_hud_focus(&mut self) {
        self.hud_focus_request = Some(FocusRequest::Clear);
    }

    /// Scrolls the HUD list `list` in the next HUD frame as little as it takes to show
    /// the row with index `row`, or the last one when there are fewer. A
    /// [`focus_hud`](Self::focus_hud) on something in that row then works in the same
    /// frame.
    pub fn show_hud_row(&mut self, list: impl Into<ElementId>, row: usize) {
        let list = list.into();
        self.hud_scroll_requests.push(ScrollRequest { list, row });
    }

    /// The input of the next HUD frame: the pointer of `ctx`'s current pass,
    /// its keys and the gamepad while the game `is_active`, the focus change the
    /// game asked for, which this takes, and which of the inputs that move
    /// focus the action map binds. A host calls it once for each HUD frame.
    pub fn hud_input(&mut self, ctx: &egui::Context, is_active: bool) -> UiInput {
        let input = if is_active {
            SceneHud::input(ctx)
        } else {
            SceneHud::pointer_input(ctx)
        };
        let gamepad_active = gamepad_active(ctx, is_active);
        self.action_map.with(|map| UiInput {
            gamepad: if gamepad_active {
                self.gamepad
            } else {
                GamepadFrame::default()
            },
            focus_request: self.hud_focus_request.take(),
            scroll_requests: std::mem::take(&mut self.hud_scroll_requests),
            game_binds_tab: map.binds_tab(),
            game_binds_dpad: map.binds_dpad(),
            game_binds_left_stick: map.binds_left_stick(),
            ..input
        })
    }

    /// Returns cursor movement for the current egui pass, sampling the pointer once
    /// per pass so several input surfaces in one frame see the same delta.
    fn cursor_sample(&mut self, context: &egui::Context) -> CursorSample {
        let pass = context.cumulative_pass_nr();
        if let Some(sample) = self.last_cursor_sample.filter(|sample| sample.pass == pass) {
            return sample;
        }
        let pos = context.input(|input| input.pointer.latest_pos());
        let delta = match (self.last_cursor_sample.and_then(|s| s.pos), pos) {
            (Some(last), Some(pos)) => pos - last,
            _ => egui::Vec2::ZERO,
        };
        let sample = CursorSample { pass, pos, delta };
        self.last_cursor_sample = Some(sample);
        sample
    }
}

/// Releases the mouse buttons that are held when the window loses the focus, where the
/// pointer is or was before it left the window, as the system does with keys. The window may
/// never hear of a button that is released over another one, and it would stay down until the
/// next click. When the window does hear of it, that release is dropped, so that a press has
/// one. A host calls it for every frame, on all the input that egui gets then. The HUD takes
/// a release without the player for no click ([`UiInput::pointer_cancelled`]).
pub fn release_buttons_without_focus(ctx: &egui::Context, raw: &mut egui::RawInput) {
    let is_lost = |event: &egui::Event| matches!(event, egui::Event::WindowFocused(false));
    let is_release =
        |event: &egui::Event| matches!(event, egui::Event::PointerButton { pressed: false, .. });
    if !raw.events.iter().any(|it| is_lost(it) || is_release(it)) {
        return;
    }
    let (mut held, mut pos, mut is_gone) = ctx.input_for(raw.viewport_id, |input| {
        let mut held = MOUSE_BUTTONS.to_vec();
        held.retain(|&button| input.pointer.button_down(button));
        // This one stays when the pointer leaves the window.
        let pos = input.pointer.interact_pos().unwrap_or_default();
        (held, pos, input.pointer.latest_pos().is_none())
    });
    let mut events = Vec::with_capacity(raw.events.len() + held.len());
    for event in std::mem::take(&mut raw.events) {
        match &event {
            egui::Event::PointerMoved(to) => (pos, is_gone) = (*to, false),
            egui::Event::PointerGone => is_gone = true,
            egui::Event::PointerButton {
                pos: at,
                button,
                pressed,
                ..
            } => {
                let was_held = held.contains(button);
                held.retain(|held| held != button);
                if *pressed {
                    held.push(*button);
                } else if !was_held {
                    continue;
                }
                (pos, is_gone) = (*at, false);
            }
            _ => {}
        }
        let is_lost = is_lost(&event);
        events.push(event);
        if is_lost && !held.is_empty() {
            events.extend(held.drain(..).map(|button| egui::Event::PointerButton {
                pos,
                button,
                pressed: false,
                modifiers: raw.modifiers,
            }));
            // Egui takes the pointer to be where a button was released.
            events.extend(is_gone.then_some(egui::Event::PointerGone));
        }
    }
    raw.events = events;
}

const MOUSE_BUTTONS: [PointerButton; egui::NUM_POINTER_BUTTONS] = [
    PointerButton::Primary,
    PointerButton::Secondary,
    PointerButton::Middle,
    PointerButton::Extra1,
    PointerButton::Extra2,
];

/// Whether the game gets the gamepad. Gamepads are read whichever window has the
/// keyboard, so the host's has to be focused.
fn gamepad_active(ctx: &egui::Context, is_active: bool) -> bool {
    is_active && ctx.input(|input| input.focused)
}

/// Read-only input view for the current frame.
pub struct Input<'a> {
    context: &'a egui::Context,
    res: Option<&'a egui::Response>,
    is_active: bool,
    action_map: ActionMapSource,
    cursor_delta: egui::Vec2,
    hud: HudEvents,
    /// Without what the HUD has, and at rest while the game does not hold input
    /// focus.
    gamepad: GamepadFrame,
}

impl<'a> Input<'a> {
    /// Creates a frame input wrapper from egui state, advancing the pointer history
    /// kept in `state` and taking the HUD events it holds. Inactive input drops
    /// those events.
    ///
    /// Gamepads are read whichever window has the keyboard, so their bindings
    /// also need the host's window to be focused. As with a key, a button
    /// held while input is inactive gives no edge when it becomes active: it
    /// is then pressed, but not just pressed.
    pub fn from_ctx(
        context: &'a egui::Context,
        res: Option<&'a egui::Response>,
        state: &mut InputState,
        is_active: bool,
    ) -> Self {
        let cursor_delta = state.cursor_sample(context).delta;
        let hud = std::mem::take(&mut state.hud);
        let uses = HudGamepadUse {
            focus: hud.focus_keys_captured,
            number: hud.right_stick_captured,
        };
        state.hud_gamepad = state.hud_gamepad.next(uses, &state.gamepad);
        Self {
            context,
            res,
            is_active,
            action_map: state.action_map.clone(),
            cursor_delta: if is_active {
                cursor_delta
            } else {
                egui::Vec2::ZERO
            },
            hud: if is_active { hud } else { HudEvents::default() },
            gamepad: if gamepad_active(context, is_active) {
                state.hud_gamepad.hide_from(state.gamepad)
            } else {
                GamepadFrame::default()
            },
        }
    }

    /// Whether an action binding reads input while the HUD uses the keyboard: a
    /// text field and an open menu take every keyboard binding, any other element
    /// with visible focus and an open dialog or popover the keys focus uses, and a
    /// slider also Left and Right.
    fn binding_allowed(&self, binding: &InputBinding) -> bool {
        let taken = (self.hud.keyboard_captured && binding.reads_keyboard())
            || (self.hud.focus_keys_captured && binding.reads_focus_key())
            || (self.hud.slider_keys_captured && binding.reads_slider_key());
        !taken
    }

    /// Reads egui input when input is active.
    fn read<R: Default>(&self, reader: impl FnOnce(&egui::InputState) -> R) -> R {
        if !self.is_active {
            return R::default();
        }
        self.context.input(reader)
    }

    /// Resolves a named action into a frame-local [`ActionState`].
    pub fn action(&self, name: &str) -> ActionState {
        if !self.is_active {
            return ActionState::default();
        }

        self.context.input(|input| {
            self.action_map.with(|map| {
                map.action_with(name, input, &self.gamepad, |binding| {
                    self.binding_allowed(binding)
                })
                .unwrap_or_default()
            })
        })
    }

    /// Resolves a named axis into a scalar value.
    pub fn axis(&self, name: &str) -> f32 {
        if !self.is_active {
            return 0.0;
        }

        self.context.input(|input| {
            self.action_map.with(|map| {
                map.axis_with(name, input, &self.gamepad, |binding| {
                    self.binding_allowed(binding)
                })
                .unwrap_or_default()
            })
        })
    }

    /// Whether the window of the game has the focus and the game has the input. A button that
    /// is released in the frame in which that ends was not let go of by the player.
    pub fn has_focus(&self) -> bool {
        self.read(|input| input.focused)
    }

    /// Returns pointer movement since the previous frame.
    pub fn cursor_delta(&self) -> Vec2 {
        to_vector(self.cursor_delta)
    }

    /// Returns the pointer position used for interaction this frame, while input is
    /// active, in the coordinates of [`Self::surface_rect`].
    pub fn pointer_pos(&self) -> Option<UiPoint> {
        self.read(|input| input.pointer.interact_pos().map(to_point))
    }

    /// Returns raw pointer motion reported by the device this frame, while input is
    /// active. Unlike [`Self::cursor_delta`], it keeps reporting while the cursor is
    /// confined.
    pub fn pointer_motion(&self) -> Vec2 {
        self.read(|input| to_vector(input.pointer.motion().unwrap_or_default()))
    }

    /// Returns smoothed scroll movement this frame, while input is active. It
    /// is zero while the pointer is over a HUD
    /// [`ScrollArea`](crate::ui::ScrollArea) and while a HUD dialog is open, which
    /// take the wheel.
    pub fn scroll_delta(&self) -> Vec2 {
        if self.hud.wheel_captured {
            return Vec2::zeros();
        }
        self.read(|input| to_vector(input.smooth_scroll_delta))
    }

    /// Returns how far the pointer dragged this input surface this frame, when
    /// `button` is dragging it and input is active.
    pub fn drag_delta(&self, button: PointerButton) -> Option<Vec2> {
        let res = self.res.filter(|_| self.is_active)?;
        res.dragged_by(button).then(|| to_vector(res.drag_delta()))
    }

    /// Whether the HUD element `id` was clicked in the HUD frame the host drew
    /// before this update, while input is active. A click is a primary press
    /// and release over the same element, as
    /// [`UiRuntime::frame`](crate::ui::UiRuntime::frame) reports it, or Enter,
    /// Space or A on a gamepad while the element visibly holds focus. A click on an element
    /// inside `id` does not count; [`Self::hud_pointer_events`] has those.
    pub fn hud_clicked(&self, id: &str) -> bool {
        self.hud
            .clicked
            .iter()
            .any(|clicked| clicked.as_str() == id)
    }

    /// Where in the view a right click on the HUD element `id` landed in the HUD
    /// frame the host drew before this update, while input is active, or `None`
    /// when there was none. A [`Menu`](crate::ui::Menu) opens there with
    /// [`at`](crate::ui::Menu::at). As with [`Self::hud_clicked`], one on an
    /// element inside `id` does not count. For those,
    /// [`Self::hud_pointer_events`] has the event and [`Self::pointer_pos`] the
    /// place.
    pub fn hud_right_clicked(&self, id: &str) -> Option<UiPoint> {
        let clicked = self.hud.right_clicked.as_ref();
        let clicked = clicked.filter(|(clicked, _)| clicked.as_str() == id);
        clicked.map(|(_, point)| *point)
    }

    /// The pointer events that reached the HUD element `id` in the HUD frame
    /// the host drew before this update, in order, while input is active.
    ///
    /// An event other than an enter or a leave goes from the root down to the
    /// element it started on and back up, so an element also gets the events
    /// of those inside it, once in the capture phase and once in the bubble
    /// phase. An element on the way can stop it with
    /// [`Element::stop_going_down`](crate::ui::Element::stop_going_down) or
    /// [`Element::stop_going_up`](crate::ui::Element::stop_going_up).
    ///
    /// ```ignore
    /// // A row clicked anywhere but on a button that stops its clicks.
    /// let opened = input.hud_pointer_events("row").any(|event| {
    ///     event.kind == PointerEventKind::Click && event.phase != EventPhase::Capture
    /// });
    /// ```
    pub fn hud_pointer_events<'i>(
        &'i self,
        id: &'i str,
    ) -> impl Iterator<Item = &'i UiEventRecord> {
        self.hud
            .pointer
            .iter()
            .filter(move |event| event.element_id.as_str() == id)
    }

    /// The HUD text field `id`'s value as the HUD frame the host drew before
    /// this update left it, while the field is focused and on the frame it
    /// loses focus; `None` otherwise. A game that stores it builds the field
    /// with the stored value, so the field keeps it once it loses focus.
    pub fn hud_text(&self, id: &str) -> Option<&str> {
        self.hud
            .text
            .iter()
            .find(|(field, _)| field.as_str() == id)
            .map(|(_, value)| value.as_str())
    }

    /// The value the player moved the HUD slider `id` to in the HUD frame the
    /// host drew before this update, or `None` when they did not. A game that
    /// stores it builds the slider with the stored value, which moves it.
    pub fn hud_slider(&self, id: &str) -> Option<f32> {
        self.hud
            .sliders
            .iter()
            .find(|(slider, _)| slider.as_str() == id)
            .map(|(_, value)| *value)
    }

    /// The shares the player gave the panes of the HUD split `id` in the HUD frame the
    /// host drew before this update, or `None` when they moved none of its lines. A
    /// game that stores them builds the split with them, which moves the line.
    pub fn hud_split(&self, id: &str) -> Option<&[f32]> {
        let mut splits = self.hud.splits.iter();
        let (_, shares) = splits.find(|(split, _)| split.as_str() == id)?;
        Some(shares)
    }

    /// The HUD element the player dragged or let go of in the HUD frame the host drew
    /// before this update.
    pub fn hud_drag(&self) -> Option<&HudDrag> {
        self.hud.drag.as_ref()
    }

    /// The value dragged over the HUD element `id`, which takes it, and the pointer's
    /// place in that element, from 0 at its left and top edge to 1 at the others.
    pub fn hud_dragged_over(&self, id: &str) -> Option<(&DragValue, UiPoint)> {
        self.hud_drag()?.over(&id.into())
    }

    /// The value the player dropped on the HUD element `id`, and the place as in
    /// [`Self::hud_dragged_over`].
    pub fn hud_dropped_on(&self, id: &str) -> Option<(&DragValue, UiPoint)> {
        self.hud_drag()?.dropped_on(&id.into())
    }

    /// The number the player set in the HUD number field `id` in the HUD frame the host
    /// drew before this update, or `None` when they did not. A game that stores it
    /// builds the field with the stored number.
    pub fn hud_number(&self, id: &str) -> Option<f64> {
        self.hud.numbers.get(&id.into()).copied()
    }

    /// `values` with the parts the player set in the HUD vector field `id` in the HUD
    /// frame the host drew before this update, or `None` when they set none.
    pub fn hud_vector<const N: usize>(&self, id: &str, values: [f64; N]) -> Option<[f64; N]> {
        self.hud.vector(&id.into(), values)
    }

    /// The color the player set in the HUD color picker `id` in the HUD frame the host
    /// drew before this update, or `None` when they did not.
    pub fn hud_color(&self, id: &str) -> Option<UiColor> {
        let color = self.hud.color.as_ref();
        let color = color.filter(|(picker, _)| picker.as_str() == id);
        color.map(|(_, color)| *color)
    }

    /// The id of the option the player picked in the HUD option list `id` in the HUD frame
    /// the host drew before this update, or `None` when they picked none.
    pub fn hud_picked(&self, id: &str) -> Option<&str> {
        let (list, option) = self.hud.picked.as_ref()?;
        (list.as_str() == id).then_some(option)
    }

    /// Whether the player finished changing the HUD number field, vector field or color
    /// picker `id` in the HUD frame the host drew before this update. They let go of it,
    /// typed a value, or took back a drag with Escape. The same frame reports the last
    /// change. An editor makes one undo step of all changes up to then.
    pub fn hud_edit_ended(&self, id: &str) -> bool {
        self.hud.edit_ended(&id.into())
    }

    /// Whether the player asked to close the HUD dialog, popover or menu `id` with
    /// Escape, B on a gamepad, a click outside it or a pick from the menu in the HUD
    /// frame the host drew before this update. The game closes it by leaving it out of its HUD. A dialog that is not
    /// [`closable`](crate::ui::Dialog::closable) never asks.
    pub fn hud_close_requested(&self, id: &str) -> bool {
        let dialog = self.hud.dialog.as_ref();
        dialog.is_some_and(|dialog| dialog.close_requested && dialog.id.as_str() == id)
    }

    /// The value Enter submitted from the HUD text field `id` in the HUD
    /// frame the host drew before this update, if it did.
    pub fn hud_submitted(&self, id: &str) -> Option<&str> {
        self.hud
            .submitted
            .iter()
            .any(|field| field.as_str() == id)
            .then(|| self.hud_text(id))
            .flatten()
    }

    /// Whether a HUD text field or an open menu held the keyboard in the HUD frame
    /// the host drew before this update. While it does, actions and axes ignore their
    /// keyboard bindings.
    pub fn hud_keyboard_captured(&self) -> bool {
        self.hud.keyboard_captured
    }

    /// Whether the HUD element `id` held keyboard focus at the end of the HUD
    /// frame the host drew before this update.
    pub fn hud_focused(&self, id: &str) -> bool {
        self.hud
            .focused
            .as_ref()
            .is_some_and(|focused| focused.as_str() == id)
    }

    /// Returns the screen rectangle of this input surface, when one is bound.
    pub fn surface_rect(&self) -> Option<UiRect> {
        self.res.map(|res| UiRect {
            min: to_point(res.rect.min),
            max: to_point(res.rect.max),
        })
    }
}

fn to_vector(vector: egui::Vec2) -> Vec2 {
    vec2(vector.x, vector.y)
}

fn to_point(point: egui::Pos2) -> UiPoint {
    UiPoint::new(point.x, point.y)
}

/// Asset-backed mapping from action names to bindings and axes. The default map
/// binds nothing: a project ships its bindings as the `input.cxinput` asset.
#[derive(Clone, Debug, Default, Serialize, Deserialize, TypeUuid)]
#[uuid = "ff8bf335-7c0b-4e70-a2f9-4d64d2c2d12d"]
pub struct ActionMap {
    // Ordered, so saving a map writes the same file each time and the
    // inspector lists the names in one order.
    actions: BTreeMap<String, Vec<InputBinding>>,
    axes: BTreeMap<String, AxisBinding>,
}

impl Asset for ActionMap {
    fn asset_name() -> &'static str
    where
        Self: Sized,
    {
        "Action Map"
    }

    fn file_extensions() -> &'static [&'static str]
    where
        Self: Sized,
    {
        &["cxinput"]
    }

    fn from_file(
        assets: &Registries,
        path: &Path,
    ) -> Result<LoadedAsset<Self>, crate::assets::error::AssetError>
    where
        Self: Sized,
    {
        LoadedAsset::<Self>::from_json_file(assets, path)
    }

    fn to_file(&self, path: &Path) -> Result<(), Error> {
        AssetRegistry::write_to_file(self, path)
    }
}

impl ActionMap {
    /// Creates an empty action map.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `binding` to the named action.
    pub fn bind_action(&mut self, name: impl Into<String>, binding: InputBinding) {
        self.actions.entry(name.into()).or_default().push(binding);
    }

    /// Replaces the bindings for the named action.
    pub fn set_action_bindings(
        &mut self,
        name: impl Into<String>,
        bindings: impl IntoIterator<Item = InputBinding>,
    ) {
        self.actions
            .insert(name.into(), bindings.into_iter().collect());
    }

    /// Sets the two digital bindings of a signed axis, replacing the ones it
    /// has. Its gamepad bindings stay.
    pub fn bind_axis(
        &mut self,
        name: impl Into<String>,
        positive: InputBinding,
        negative: InputBinding,
    ) {
        let axis = self.axes.entry(name.into()).or_default();
        axis.positive = Some(positive);
        axis.negative = Some(negative);
    }

    /// Adds a stick or a pair of gamepad buttons to the named axis.
    pub fn bind_gamepad_axis(&mut self, name: impl Into<String>, binding: GamepadAxisBinding) {
        self.axes
            .entry(name.into())
            .or_default()
            .gamepad
            .push(binding);
    }

    /// Every action's bindings, by name, for an editor.
    pub fn actions_mut(&mut self) -> impl Iterator<Item = (&str, &mut Vec<InputBinding>)> {
        self.actions
            .iter_mut()
            .map(|(name, bindings)| (name.as_str(), bindings))
    }

    /// Every axis's bindings, by name, for an editor.
    pub fn axes_mut(&mut self) -> impl Iterator<Item = (&str, &mut AxisBinding)> {
        self.axes
            .iter_mut()
            .map(|(name, axis)| (name.as_str(), axis))
    }

    /// Resolves a named action from raw egui input, with no gamepad.
    pub fn action(&self, name: &str, input: &egui::InputState) -> Option<ActionState> {
        self.action_with(name, input, &GamepadFrame::default(), |_| true)
    }

    /// Resolves a named axis from raw egui input, with no gamepad.
    pub fn axis(&self, name: &str, input: &egui::InputState) -> Option<f32> {
        self.axis_with(name, input, &GamepadFrame::default(), |_| true)
    }

    /// The bindings of every action, and the two digital ones of every axis.
    fn digital_bindings(&self) -> impl Iterator<Item = &InputBinding> {
        let axes = self.axes.values();
        let of_axes = axes.flat_map(|axis| axis.positive.iter().chain(&axis.negative));
        self.actions.values().flatten().chain(of_axes)
    }

    fn gamepad_axis_bindings(&self) -> impl Iterator<Item = &GamepadAxisBinding> {
        self.axes.values().flat_map(|axis| &axis.gamepad)
    }

    /// Whether an action or axis reads Tab, so that the HUD leaves it to the
    /// game.
    fn binds_tab(&self) -> bool {
        self.digital_bindings()
            .any(|binding| binding.hud_key() == Some(Key::Tab))
    }

    /// Whether an action or axis reads a button of the directional pad.
    fn binds_dpad(&self) -> bool {
        let digital = |binding: &InputBinding| match binding {
            InputBinding::GamepadButton(button) => button.on_dpad(),
            _ => false,
        };
        let axis = |binding: &GamepadAxisBinding| match binding {
            GamepadAxisBinding::Buttons { positive, negative } => {
                positive.on_dpad() || negative.on_dpad()
            }
            GamepadAxisBinding::Stick { .. } => false,
        };
        self.digital_bindings().any(digital) || self.gamepad_axis_bindings().any(axis)
    }

    /// Whether an axis reads the left stick.
    fn binds_left_stick(&self) -> bool {
        self.gamepad_axis_bindings().any(|binding| {
            use GamepadStickAxis::{LeftX, LeftY};
            matches!(
                binding,
                GamepadAxisBinding::Stick {
                    axis: LeftX | LeftY,
                    ..
                }
            )
        })
    }

    /// Resolves a named action from the bindings `allowed` accepts.
    fn action_with(
        &self,
        name: &str,
        input: &egui::InputState,
        gamepad: &GamepadFrame,
        allowed: impl Fn(&InputBinding) -> bool,
    ) -> Option<ActionState> {
        let bindings = self.actions.get(name)?;
        Some(
            bindings
                .iter()
                .filter(|binding| allowed(binding))
                .fold(ActionState::default(), |state, binding| {
                    state | binding.action_state(input, gamepad)
                }),
        )
    }

    /// Resolves a named axis, counting only the bindings `allowed` accepts.
    fn axis_with(
        &self,
        name: &str,
        input: &egui::InputState,
        gamepad: &GamepadFrame,
        allowed: impl Fn(&InputBinding) -> bool,
    ) -> Option<f32> {
        self.axes.get(name).map(|axis| {
            let side = |binding: &Option<InputBinding>| {
                binding
                    .as_ref()
                    .is_some_and(|binding| allowed(binding) && binding.is_down(input, gamepad))
                    as u8 as f32
            };
            let digital = side(&axis.positive) - side(&axis.negative);
            let from_gamepad: f32 = axis
                .gamepad
                .iter()
                .map(|binding| binding.value(gamepad))
                .sum();
            (digital + from_gamepad).clamp(-1.0, 1.0)
        })
    }
}

/// A signed axis: the sum of its bindings, held to `-1` to `1`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AxisBinding {
    /// Binding that contributes `+1`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positive: Option<InputBinding>,
    /// Binding that contributes `-1`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub negative: Option<InputBinding>,
    /// Sticks and gamepad button pairs that move the axis too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gamepad: Vec<GamepadAxisBinding>,
}

/// Discrete input binding backed by a key, a pointer button or a gamepad
/// button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputBinding {
    /// Keyboard key with no modifier requirements.
    Key(Key),
    /// Pointer button with no modifier requirements.
    PointerButton(PointerButton),
    /// Keyboard key gated by modifier requirements.
    ModifiedKey {
        /// Trigger key.
        key: Key,
        /// Modifier requirements.
        modifiers: ModifierBinding,
    },
    /// Pointer button gated by modifier requirements.
    ModifiedPointerButton {
        /// Trigger button.
        button: PointerButton,
        /// Modifier requirements.
        modifiers: ModifierBinding,
    },
    /// Modifier keys held on their own; down while every given modifier is held.
    /// Egui reports no edges for modifiers, so the action is never just pressed or
    /// just released.
    Modifier(Modifiers),
    /// Gamepad button on any connected pad.
    GamepadButton(GamepadButton),
}

impl InputBinding {
    /// Creates an exact key/modifier combination.
    pub fn key_combo(key: Key, modifiers: Modifiers) -> Self {
        Self::ModifiedKey {
            key,
            modifiers: ModifierBinding::exact(modifiers),
        }
    }

    /// Creates an exact pointer-button/modifier combination.
    pub fn pointer_button_combo(button: PointerButton, modifiers: Modifiers) -> Self {
        Self::ModifiedPointerButton {
            button,
            modifiers: ModifierBinding::exact(modifiers),
        }
    }

    /// Creates a key binding with an explicit modifier matcher.
    pub fn key_with_modifiers(key: Key, modifiers: ModifierBinding) -> Self {
        Self::ModifiedKey { key, modifiers }
    }

    /// Creates a pointer button binding with an explicit modifier matcher.
    pub fn pointer_button_with_modifiers(
        button: PointerButton,
        modifiers: ModifierBinding,
    ) -> Self {
        Self::ModifiedPointerButton { button, modifiers }
    }

    /// Whether the binding reads the keyboard: a key, with or without
    /// modifiers, or modifiers alone.
    fn reads_keyboard(&self) -> bool {
        matches!(
            self,
            Self::Key(_) | Self::ModifiedKey { .. } | Self::Modifier(_)
        )
    }

    /// The key the binding reads, unless it needs Ctrl or Cmd held: the HUD
    /// leaves those combinations alone.
    fn hud_key(&self) -> Option<Key> {
        match self {
            Self::Key(key) => Some(*key),
            Self::ModifiedKey { key, modifiers }
                if !modifiers.modifiers.ctrl
                    && !modifiers.modifiers.command
                    && !modifiers.modifiers.mac_cmd =>
            {
                Some(*key)
            }
            _ => None,
        }
    }

    /// Whether the binding reads a key that a focused HUD element uses.
    fn reads_focus_key(&self) -> bool {
        matches!(
            self.hud_key(),
            Some(Key::Tab | Key::Enter | Key::Space | Key::Escape)
        )
    }

    /// Whether the binding reads a key that a focused HUD slider uses.
    fn reads_slider_key(&self) -> bool {
        matches!(self.hud_key(), Some(Key::ArrowLeft | Key::ArrowRight))
    }

    fn is_down(&self, input: &egui::InputState, gamepad: &GamepadFrame) -> bool {
        match self {
            Self::Key(key) => input.key_down(*key),
            Self::PointerButton(button) => input.pointer.button_down(*button),
            Self::ModifiedKey { key, modifiers } => {
                modifiers.matches(input.modifiers) && input.key_down(*key)
            }
            Self::ModifiedPointerButton { button, modifiers } => {
                modifiers.matches(input.modifiers) && input.pointer.button_down(*button)
            }
            Self::Modifier(modifiers) => {
                ModifierBinding::requiring(*modifiers).matches(input.modifiers)
            }
            Self::GamepadButton(button) => gamepad.is_down(*button),
        }
    }

    fn action_state(&self, input: &egui::InputState, gamepad: &GamepadFrame) -> ActionState {
        match self {
            Self::Key(key) => ActionState {
                pressed: input.key_down(*key),
                just_pressed: input.key_pressed(*key),
                just_released: input.key_released(*key),
            },
            Self::PointerButton(button) => ActionState {
                pressed: input.pointer.button_down(*button),
                just_pressed: input.pointer.button_pressed(*button),
                just_released: input.pointer.button_released(*button),
            },
            Self::ModifiedKey { key, modifiers } => {
                if modifiers.matches(input.modifiers) {
                    ActionState {
                        pressed: input.key_down(*key),
                        just_pressed: input.key_pressed(*key),
                        just_released: input.key_released(*key),
                    }
                } else {
                    ActionState::default()
                }
            }
            Self::ModifiedPointerButton { button, modifiers } => {
                if modifiers.matches(input.modifiers) {
                    ActionState {
                        pressed: input.pointer.button_down(*button),
                        just_pressed: input.pointer.button_pressed(*button),
                        just_released: input.pointer.button_released(*button),
                    }
                } else {
                    ActionState::default()
                }
            }
            Self::Modifier(_) => ActionState {
                pressed: self.is_down(input, gamepad),
                ..ActionState::default()
            },
            Self::GamepadButton(button) => gamepad.button(*button),
        }
    }
}

/// Modifier matcher used by combo input bindings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModifierBinding {
    /// Required modifier state.
    pub modifiers: Modifiers,
    /// Whether modifiers beyond the required set are allowed.
    pub allow_extra: bool,
}

impl ModifierBinding {
    /// Matches modifiers exactly.
    pub const fn exact(modifiers: Modifiers) -> Self {
        Self {
            modifiers,
            allow_extra: false,
        }
    }

    /// Requires `modifiers` while allowing additional active modifiers.
    pub const fn requiring(modifiers: Modifiers) -> Self {
        Self {
            modifiers,
            allow_extra: true,
        }
    }

    fn matches(self, active: Modifiers) -> bool {
        let required_match = (!self.modifiers.alt || active.alt)
            && (!self.modifiers.ctrl || active.ctrl)
            && (!self.modifiers.shift || active.shift)
            && (!self.modifiers.mac_cmd || active.mac_cmd)
            && (!self.modifiers.command || active.command);

        if self.allow_extra {
            return required_match;
        }

        required_match
            && active.alt == self.modifiers.alt
            && active.ctrl == self.modifiers.ctrl
            && active.shift == self.modifiers.shift
            && active.mac_cmd == self.modifiers.mac_cmd
            && active.command == self.modifiers.command
    }
}

#[cfg(test)]
mod tests;
