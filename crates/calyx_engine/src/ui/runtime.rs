use std::collections::{HashMap, HashSet};

use super::events::{
    ElementResponse, EventPhase, FocusRequest, HudEvents, PointerEventKind, UiEventRecord, UiInput,
    UiKey, UiKeyboardEvent,
};
use super::geometry::{UiPoint, UiRect};
use super::layout::{
    clickable_nodes, hit_test_path, hover_hit_ids, layout_tree, resolve_style, takes_clicks,
    LayoutNode,
};
use super::paint::{collect_paint_commands, PaintCommand};
use super::scroll_area::{ScrollDrag, ScrollLayout, ScrollPosition};
use super::style::{ScreenClass, StyleRegistry, Theme};
use super::text_field::{TextEditState, TextFieldWidget};
use super::widgets::{ElementId, UiArena, UiNodeHandle};

const TRANSITION_EPSILON: f32 = 0.0001;

/// Cross-frame interaction state for a UI tree.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InteractionState {
    pub hovered: HashSet<ElementId>,
    pub pressed: Option<ElementId>,
    pub focused: Option<ElementId>,
    /// Whether the focused element shows its focus and uses the focus keys;
    /// see [`ElementResponse::focus_visible`].
    pub focus_visible: bool,
    /// The focused text field's value and caret, while a text field holds
    /// focus.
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
    /// The scroll area whose bar the pointer is over or drags.
    pub(super) lit_scroll_bar: Option<ElementId>,
}

impl InteractionState {
    pub fn hover_transition(&self, id: &ElementId) -> f32 {
        self.hover_transition.get(id).copied().unwrap_or(0.0)
    }

    pub fn pressed_transition(&self, id: &ElementId) -> f32 {
        self.pressed_transition.get(id).copied().unwrap_or(0.0)
    }

    pub(super) fn scroll_position(&self, id: &ElementId) -> Option<ScrollPosition> {
        self.scroll_positions.get(id).copied()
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
    /// Whether the pointer was over a scroll area or dragged its bar, so that
    /// the wheel is the HUD's and not the game's.
    pub captured_wheel: bool,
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
            text: self
                .responses
                .iter()
                .filter_map(|(id, response)| Some((id.clone(), response.text.clone()?)))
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
    pub styles: StyleRegistry,
}

impl UiRuntime {
    pub fn with_styles(styles: StyleRegistry) -> Self {
        Self {
            styles,
            ..Default::default()
        }
    }

    pub fn frame(
        &mut self,
        arena: &UiArena,
        root: UiNodeHandle,
        viewport: UiRect,
        mut input: UiInput,
        theme: &Theme,
    ) -> UiFrame {
        let hit_layout = layout_tree(arena, root, viewport, theme, &self.styles, &self.state);
        let mut events = Vec::new();
        let mut responses: HashMap<ElementId, ElementResponse> = HashMap::new();
        let target_path = input
            .pointer_position
            .and_then(|point| hit_test_path(&hit_layout, point));
        let hover_ids = input
            .pointer_position
            .map(|point| hover_hit_ids(&hit_layout, point))
            .unwrap_or_default();
        let target = self
            .state
            .captured
            .clone()
            .or_else(|| target_path.as_ref().and_then(|path| path.last().cloned()));
        let had_pointer_capture = self.state.captured.is_some() || self.state.pressed.is_some();
        let had_keyboard = self.state.text_edit.is_some();
        let had_focus_keys = self.state.focus_visible;

        self.refresh_focus(arena, &hit_layout);

        self.update_hover(&hover_ids, &mut events, &mut responses);

        if input.pointer_position != self.state.previous_input.pointer_position {
            if let Some(path) = target_path.as_ref() {
                dispatch_path(
                    &hit_layout,
                    path,
                    PointerEventKind::PointerMove,
                    &mut events,
                );
            }
        }

        let pressed_now = input.pointer_down && !self.state.previous_input.pointer_down;
        let path = target_path.as_deref().unwrap_or_default();
        let captured_wheel = self.update_scroll(&input, pressed_now, path, &hit_layout);
        let drags_scroll_bar = self.state.scroll_drag.is_some();

        if pressed_now && !drags_scroll_bar {
            // A press focuses the element under it, and a press anywhere else
            // takes focus away.
            let pressed = target_path.as_ref().and_then(|path| path.last().cloned());
            self.set_focus(pressed, false, arena, &hit_layout, &mut responses);
            if let Some(path) = target_path.as_ref() {
                if let Some(id) = path.last() {
                    self.state.pressed = Some(id.clone());
                    self.state.captured = Some(id.clone());
                    responses.entry(id.clone()).or_default().pressed = true;
                }
                dispatch_path(
                    &hit_layout,
                    path,
                    PointerEventKind::PointerDown,
                    &mut events,
                );
            }
        }

        if input.pointer_down
            && !drags_scroll_bar
            && self.state.previous_input.pointer_down
            && input.pointer_position != self.state.previous_input.pointer_position
        {
            if let Some(id) = target.as_ref() {
                let path = path_to_id(&hit_layout, id).unwrap_or_else(|| vec![id.clone()]);
                if !self.state.drag_started {
                    dispatch_path(&hit_layout, &path, PointerEventKind::DragStart, &mut events);
                    self.state.drag_started = true;
                }
                dispatch_path(&hit_layout, &path, PointerEventKind::Drag, &mut events);
                responses.entry(id.clone()).or_default().dragged = true;
            }
        }

        if !input.pointer_down && self.state.previous_input.pointer_down {
            if let Some(id) = self.state.pressed.clone() {
                let path = path_to_id(&hit_layout, &id).unwrap_or_else(|| vec![id.clone()]);
                dispatch_path(&hit_layout, &path, PointerEventKind::PointerUp, &mut events);
                if target_path
                    .as_ref()
                    .is_some_and(|path| path.last() == Some(&id))
                {
                    dispatch_path(&hit_layout, &path, PointerEventKind::Click, &mut events);
                    responses.entry(id.clone()).or_default().clicked = true;
                }
                if self.state.drag_started {
                    dispatch_path(&hit_layout, &path, PointerEventKind::DragEnd, &mut events);
                }
            }
            self.state.pressed = None;
            self.state.captured = None;
            self.state.drag_started = false;
        }

        for id in &self.state.hovered {
            responses.entry(id.clone()).or_default().hovered = true;
        }
        if let Some(id) = &self.state.pressed {
            responses.entry(id.clone()).or_default().pressed = true;
        }

        // The request comes after the press, so a press that made the game
        // focus an element does not take that focus away again.
        if let Some(request) = input.focus_request.take() {
            if self.apply_focus_request(request, arena, &hit_layout, &mut responses) {
                input.keyboard.clear();
            }
        }
        self.route_keyboard(&input, arena, &hit_layout, &mut events, &mut responses);
        if let Some(id) = &self.state.focused {
            let response = responses.entry(id.clone()).or_default();
            response.focused = true;
            response.focus_visible = self.state.focus_visible;
        }
        let captured_keyboard = had_keyboard || self.state.text_edit.is_some();
        let captured_focus_keys = had_focus_keys || self.state.focus_visible;

        self.update_style_transitions(arena, root, viewport, theme, input.delta_time);
        self.state.previous_input = UiInput {
            keyboard: Vec::new(),
            ..input
        };
        let layout = layout_tree(arena, root, viewport, theme, &self.styles, &self.state);
        let paint_commands = collect_paint_commands(arena, &layout);
        let consumed_pointer = target_path.is_some()
            || had_pointer_capture
            || self.state.captured.is_some()
            || self.state.pressed.is_some();
        UiFrame {
            layout,
            paint_commands,
            events,
            responses,
            consumed_pointer,
            captured_keyboard,
            captured_focus_keys,
            captured_wheel,
        }
    }

    /// Scrolls with the wheel the innermost area under the pointer that has
    /// something to scroll to, or follows the bar the pointer holds. A press
    /// on a bar leaves focus where it is. Returns whether the wheel is the
    /// HUD's.
    fn update_scroll(
        &mut self,
        input: &UiInput,
        pressed: bool,
        path: &[ElementId],
        layout: &LayoutNode,
    ) -> bool {
        self.state
            .scroll_positions
            .retain(|id, _| scroll_at(layout, id).is_some());
        let under: Vec<_> = path
            .iter()
            .rev()
            .filter_map(|id| Some((id, scroll_at(layout, id)?)))
            .collect();
        if !input.pointer_down {
            self.state.scroll_drag = None;
        } else if let (true, Some(point)) = (pressed, input.pointer_position) {
            self.state.scroll_drag = under.iter().find_map(|(id, area)| area.grab(id, point));
            if let Some(drag) = &self.state.scroll_drag {
                self.state.captured = Some(drag.id.clone());
            }
        }
        if let Some(drag) = self.state.scroll_drag.clone() {
            self.drag_scroll_bar(&drag, input.pointer_position, layout);
            self.state.lit_scroll_bar = Some(drag.id);
            return true;
        }
        let on_bar = |area: &ScrollLayout| {
            let point = input.pointer_position;
            area.track()
                .zip(point)
                .is_some_and(|(track, point)| track.contains(point))
        };
        self.state.lit_scroll_bar = under
            .iter()
            .find(|(_, area)| on_bar(area))
            .map(|(id, _)| (*id).clone());
        let scrolls = under.iter().find(|(_, area)| area.max_offset() > 0.0);
        if let Some((id, area)) = scrolls.filter(|_| input.scroll != 0.0) {
            let position = area.scrolled_to(area.offset - input.scroll);
            self.state.scroll_positions.insert((*id).clone(), position);
        }
        !under.is_empty()
    }

    fn drag_scroll_bar(&mut self, drag: &ScrollDrag, point: Option<UiPoint>, layout: &LayoutNode) {
        let position = scroll_at(layout, &drag.id)
            .zip(point)
            .and_then(|(area, point)| area.dragged_to(drag, point));
        if let Some(position) = position {
            self.state
                .scroll_positions
                .insert(drag.id.clone(), position);
        }
    }

    /// Takes focus from an element that no longer takes clicks, such as one
    /// that left the tree, and starts a submitted text field over.
    fn refresh_focus(&mut self, arena: &UiArena, layout: &LayoutNode) {
        let Some(node) = self.state.focused.as_ref().and_then(|id| layout.find(id)) else {
            self.drop_focus();
            return;
        };
        if !takes_clicks(layout, node) {
            self.drop_focus();
        } else if std::mem::take(&mut self.state.restart_text_edit) {
            self.state.text_edit = arena
                .widget(node.widget)
                .text_field()
                .map(|field| TextEditState::new(&field.value));
        }
    }

    /// Moves keyboard focus to `next`, showing it when it is `visible` or a
    /// text field. A text field taking focus starts editing the value it was
    /// built with; one losing it reports the value it was left with.
    fn set_focus(
        &mut self,
        next: Option<ElementId>,
        visible: bool,
        arena: &UiArena,
        layout: &LayoutNode,
        responses: &mut HashMap<ElementId, ElementResponse>,
    ) {
        if self.state.focused != next {
            self.release_focus(responses);
            self.state.text_edit = next
                .as_ref()
                .and_then(|id| text_field_at(arena, layout, id))
                .map(|field| TextEditState::new(&field.value));
            self.state.focused = next;
        }
        self.state.focus_visible =
            self.state.focused.is_some() && (visible || self.state.text_edit.is_some());
    }

    fn release_focus(&mut self, responses: &mut HashMap<ElementId, ElementResponse>) {
        if let (Some(id), Some(edit)) = (&self.state.focused, &self.state.text_edit) {
            responses.entry(id.clone()).or_default().text = Some(edit.value.clone());
        }
        self.drop_focus();
    }

    fn drop_focus(&mut self) {
        self.state.focused = None;
        self.state.focus_visible = false;
        self.state.text_edit = None;
        self.state.restart_text_edit = false;
    }

    /// Moves focus where the game asked, and returns whether that changed
    /// anything. An element that takes no clicks cannot be focused.
    fn apply_focus_request(
        &mut self,
        request: FocusRequest,
        arena: &UiArena,
        layout: &LayoutNode,
        responses: &mut HashMap<ElementId, ElementResponse>,
    ) -> bool {
        let next = match request {
            FocusRequest::Clear => None,
            FocusRequest::Focus(id) => {
                if !layout
                    .find(&id)
                    .is_some_and(|node| takes_clicks(layout, node))
                {
                    log::debug!("HUD element '{}' cannot take focus", id.as_str());
                    return false;
                }
                Some(id)
            }
        };
        let visible = next.is_some();
        if self.state.focused == next && self.state.focus_visible == visible {
            return false;
        }
        self.set_focus(next, visible, arena, layout, responses);
        true
    }

    /// Hands the frame's keyboard events, in order, to the element holding
    /// focus when each arrives: Tab moves focus, a text field takes the other
    /// keys as edits, and Enter, Space and Escape act on any other element.
    fn route_keyboard(
        &mut self,
        input: &UiInput,
        arena: &UiArena,
        layout: &LayoutNode,
        events: &mut Vec<UiEventRecord>,
        responses: &mut HashMap<ElementId, ElementResponse>,
    ) {
        for event in &input.keyboard {
            if let Some(id) = &self.state.focused {
                let response = responses.entry(id.clone()).or_default();
                response.keyboard.push(event.clone());
            }
            let tab_moves_focus = self.state.focus_visible || !input.game_binds_tab;
            match event {
                UiKeyboardEvent::Key(key @ (UiKey::Tab | UiKey::ShiftTab)) => {
                    if tab_moves_focus {
                        self.move_focus(*key == UiKey::ShiftTab, arena, layout, responses);
                    }
                }
                _ if self.state.text_edit.is_some() => {
                    if self.edit_text(event, arena, layout, responses) {
                        break;
                    }
                }
                UiKeyboardEvent::Key(UiKey::Enter | UiKey::Space) if self.state.focus_visible => {
                    self.click_focused(layout, events, responses);
                }
                UiKeyboardEvent::Key(UiKey::Escape) => self.drop_focus(),
                _ => {}
            }
        }
        if let (Some(id), Some(edit)) = (&self.state.focused, &self.state.text_edit) {
            responses.entry(id.clone()).or_default().text = Some(edit.value.clone());
        }
    }

    /// Moves focus to the next tab stop in tree order, or the previous one,
    /// wrapping around.
    fn move_focus(
        &mut self,
        backwards: bool,
        arena: &UiArena,
        layout: &LayoutNode,
        responses: &mut HashMap<ElementId, ElementResponse>,
    ) {
        let nodes = clickable_nodes(layout);
        let focused = nodes
            .iter()
            .position(|node| node.id.is_some() && node.id == self.state.focused);
        let (before, after) = match focused {
            Some(index) => (&nodes[..index], &nodes[index + 1..]),
            None => (&nodes[..], &nodes[..]),
        };
        let is_stop = |node: &&&LayoutNode| node.tab_stop;
        let next = if backwards {
            before.iter().rev().chain(after.iter().rev()).find(is_stop)
        } else {
            after.iter().chain(before).find(is_stop)
        };
        // With no other stop, focus stays where it is and shows.
        let next = next
            .and_then(|node| node.id.clone())
            .or_else(|| self.state.focused.clone());
        self.set_focus(next, true, arena, layout, responses);
    }

    /// Applies `event` to the focused text field, and returns whether that
    /// submitted it or released its focus.
    fn edit_text(
        &mut self,
        event: &UiKeyboardEvent,
        arena: &UiArena,
        layout: &LayoutNode,
        responses: &mut HashMap<ElementId, ElementResponse>,
    ) -> bool {
        let (Some(id), Some(edit)) = (&self.state.focused, &mut self.state.text_edit) else {
            return false;
        };
        let field = text_field_at(arena, layout, id);
        let outcome = edit.apply(
            std::slice::from_ref(event),
            field.and_then(|field| field.max_chars),
        );
        let response = responses.entry(id.clone()).or_default();
        response.changed |= outcome.changed;
        response.submitted |= outcome.submitted;
        if outcome.submitted && field.is_some_and(|field| field.keep_focus_on_submit) {
            self.state.restart_text_edit = true;
        } else if outcome.ended {
            self.release_focus(responses);
        }
        outcome.ended
    }

    /// Clicks the focused element, as a pointer press and release over it
    /// does.
    fn click_focused(
        &self,
        layout: &LayoutNode,
        events: &mut Vec<UiEventRecord>,
        responses: &mut HashMap<ElementId, ElementResponse>,
    ) {
        let Some(path) = self
            .state
            .focused
            .as_ref()
            .and_then(|id| path_to_id(layout, id))
        else {
            return;
        };
        dispatch_path(layout, &path, PointerEventKind::Click, events);
        if let Some(id) = path.last() {
            responses.entry(id.clone()).or_default().clicked = true;
        }
    }

    fn update_hover(
        &mut self,
        next: &[ElementId],
        events: &mut Vec<UiEventRecord>,
        responses: &mut HashMap<ElementId, ElementResponse>,
    ) {
        let next: HashSet<_> = next.iter().cloned().collect();
        if self.state.hovered == next {
            return;
        }
        for id in self.state.hovered.difference(&next) {
            events.push(UiEventRecord {
                element_id: id.clone(),
                kind: PointerEventKind::PointerLeave,
                phase: EventPhase::Target,
            });
        }
        for id in next.difference(&self.state.hovered) {
            events.push(UiEventRecord {
                element_id: id.clone(),
                kind: PointerEventKind::PointerEnter,
                phase: EventPhase::Target,
            });
            responses.entry(id.clone()).or_default().hovered = true;
        }
        self.state.hovered = next;
    }

    fn update_style_transitions(
        &mut self,
        arena: &UiArena,
        root: UiNodeHandle,
        viewport: UiRect,
        theme: &Theme,
        delta_time: f32,
    ) {
        let screen_class = ScreenClass::from_width(viewport.width());
        let mut seen = HashSet::new();
        self.update_node_transitions(
            arena,
            root,
            theme,
            screen_class,
            delta_time.max(0.0),
            &mut seen,
        );
        self.state
            .hover_transition
            .retain(|id, amount| seen.contains(id) && *amount > 0.0);
        self.state
            .pressed_transition
            .retain(|id, amount| seen.contains(id) && *amount > 0.0);
    }

    fn update_node_transitions(
        &mut self,
        arena: &UiArena,
        node: UiNodeHandle,
        theme: &Theme,
        screen_class: ScreenClass,
        delta_time: f32,
        seen: &mut HashSet<ElementId>,
    ) {
        let node_data = arena.node(node);
        let id = node_data.id.clone();
        let children = node_data.children.clone();

        if let Some(id) = id {
            seen.insert(id.clone());
            let style = resolve_style(arena, node, theme, &self.styles, &self.state, screen_class);
            update_transition_amount(
                &mut self.state.hover_transition,
                &id,
                self.state.hovered.contains(&id),
                delta_time,
                style.transition_duration,
            );
            update_transition_amount(
                &mut self.state.pressed_transition,
                &id,
                self.state.pressed.as_ref() == Some(&id),
                delta_time,
                style.transition_duration,
            );
        }

        for child in children {
            self.update_node_transitions(arena, child, theme, screen_class, delta_time, seen);
        }
    }
}

fn update_transition_amount(
    transitions: &mut HashMap<ElementId, f32>,
    id: &ElementId,
    active: bool,
    delta_time: f32,
    duration: f32,
) {
    if duration <= TRANSITION_EPSILON {
        transitions.remove(id);
        return;
    }

    let current = transitions.get(id).copied().unwrap_or(0.0);
    let step = delta_time / duration;
    let next = if active {
        (current + step).min(1.0)
    } else {
        (current - step).max(0.0)
    };
    if next > 0.0 {
        transitions.insert(id.clone(), next);
    } else {
        transitions.remove(id);
    }
}

fn dispatch_path(
    layout: &LayoutNode,
    path: &[ElementId],
    kind: PointerEventKind,
    events: &mut Vec<UiEventRecord>,
) {
    for id in path.iter().take(path.len().saturating_sub(1)) {
        events.push(UiEventRecord {
            element_id: id.clone(),
            kind,
            phase: EventPhase::Capture,
        });
        if node_for_id(layout, id).is_some_and(|node| node.stop_propagation.contains(&kind)) {
            return;
        }
    }
    if let Some(target) = path.last() {
        events.push(UiEventRecord {
            element_id: target.clone(),
            kind,
            phase: EventPhase::Target,
        });
        if node_for_id(layout, target).is_some_and(|node| node.stop_propagation.contains(&kind)) {
            return;
        }
    }
    for id in path.iter().take(path.len().saturating_sub(1)).rev() {
        events.push(UiEventRecord {
            element_id: id.clone(),
            kind,
            phase: EventPhase::Bubble,
        });
        if node_for_id(layout, id).is_some_and(|node| node.stop_propagation.contains(&kind)) {
            return;
        }
    }
}

fn text_field_at<'a>(
    arena: &'a UiArena,
    layout: &LayoutNode,
    id: &ElementId,
) -> Option<&'a TextFieldWidget> {
    layout
        .find(id)
        .and_then(|node| arena.widget(node.widget).text_field())
}

fn scroll_at<'a>(layout: &'a LayoutNode, id: &ElementId) -> Option<&'a ScrollLayout> {
    layout.find(id)?.scroll.as_ref()
}

fn node_for_id<'a>(node: &'a LayoutNode, id: &ElementId) -> Option<&'a LayoutNode> {
    node.find(id)
}

fn path_to_id(root: &LayoutNode, target: &ElementId) -> Option<Vec<ElementId>> {
    let mut path = Vec::new();
    if collect_path(root, target, &mut path) {
        Some(path)
    } else {
        None
    }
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

#[allow(dead_code)]
fn ids_in_tree(root: &LayoutNode) -> HashSet<ElementId> {
    let mut ids = HashSet::new();
    collect_ids(root, &mut ids);
    ids
}

fn collect_ids(node: &LayoutNode, ids: &mut HashSet<ElementId>) {
    if let Some(id) = &node.id {
        ids.insert(id.clone());
    }
    for child in &node.children {
        collect_ids(child, ids);
    }
}

#[cfg(test)]
mod tests;
