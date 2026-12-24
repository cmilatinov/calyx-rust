//! How far each element is into its hover and pressed styles, for elements
//! whose style has a transition duration.

use std::collections::{HashMap, HashSet};

use super::{InteractionState, UiRuntime};
use crate::ui::element::Element;
use crate::ui::layout::resolve_style;
use crate::ui::theme::Theme;
use crate::ui::widgets::ElementId;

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
    /// elements that left the tree or lost their transition. No theme sets a
    /// transition's duration, so `theme` serves for every element, whatever
    /// theme it is painted in.
    pub(super) fn update_transitions(&mut self, root: &Element, theme: &Theme, delta_time: f32) {
        let mut seen = HashSet::new();
        self.update_element_transitions(root, theme, delta_time.max(0.0), &mut seen);
        self.state
            .hover_transition
            .retain(|id, amount| seen.contains(id) && *amount > 0.0);
        self.state
            .pressed_transition
            .retain(|id, amount| seen.contains(id) && *amount > 0.0);
    }

    fn update_element_transitions<'a>(
        &mut self,
        element: &'a Element,
        theme: &Theme,
        delta_time: f32,
        seen: &mut HashSet<&'a ElementId>,
    ) {
        if let Some(id) = element.id.as_ref().filter(|_| element.has_transition()) {
            seen.insert(id);
            let style = resolve_style(element, theme, &self.state);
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

        for child in element.children_and_dialogs() {
            self.update_element_transitions(child, theme, delta_time, seen);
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
