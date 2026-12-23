//! How far each element is into its hover and pressed styles, for elements
//! whose style has a transition duration.

use std::collections::{HashMap, HashSet};

use super::{InteractionState, UiRuntime};
use crate::ui::layout::resolve_style;
use crate::ui::style::Theme;
use crate::ui::widgets::{ElementId, UiArena, UiNodeHandle};

const TRANSITION_EPSILON: f32 = 0.0001;

impl InteractionState {
    pub fn hover_transition(&self, id: &ElementId) -> f32 {
        self.hover_transition.get(id).copied().unwrap_or(0.0)
    }

    pub fn pressed_transition(&self, id: &ElementId) -> f32 {
        self.pressed_transition.get(id).copied().unwrap_or(0.0)
    }
}

impl UiRuntime {
    /// Moves every transition on by `delta_time`, and forgets those of
    /// elements that left the tree.
    pub(super) fn update_transitions(
        &mut self,
        arena: &UiArena,
        root: UiNodeHandle,
        theme: &Theme,
        delta_time: f32,
    ) {
        let mut seen = HashSet::new();
        self.update_node_transitions(arena, root, theme, delta_time.max(0.0), &mut seen);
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
        delta_time: f32,
        seen: &mut HashSet<ElementId>,
    ) {
        let node_data = arena.node(node);
        if let Some(id) = &node_data.id {
            seen.insert(id.clone());
            let style = resolve_style(arena, node, theme, &self.state);
            update_transition_amount(
                &mut self.state.hover_transition,
                id,
                self.state.hovered.contains(id),
                delta_time,
                style.transition_duration,
            );
            update_transition_amount(
                &mut self.state.pressed_transition,
                id,
                self.state.pressed.as_ref() == Some(id),
                delta_time,
                style.transition_duration,
            );
        }

        for &child in &node_data.children {
            self.update_node_transitions(arena, child, theme, delta_time, seen);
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

#[cfg(test)]
mod tests;
