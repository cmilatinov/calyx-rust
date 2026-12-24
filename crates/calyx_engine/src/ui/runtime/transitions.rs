//! The styles on their way to another one, for elements with an id and a
//! [`Transition`](crate::ui::Transition).

use super::{InteractionState, UiRuntime};
use crate::ui::element::Element;
use crate::ui::layout::{resolve_style, LayoutNode};
use crate::ui::style::Style;
use crate::ui::theme::Theme;
use crate::ui::widgets::ElementId;

/// The style an element shows, and where it is heading.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct AnimatedStyle {
    shown: Style,
    /// `None` while the element shows the style it is given.
    change: Option<Box<StyleChange>>,
    /// Whether the element was met on the current walk through the tree.
    seen: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct StyleChange {
    from: Style,
    to: Style,
    /// In seconds.
    elapsed: f32,
}

/// What a frame has to do again after its transitions moved on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Restyled {
    Nothing,
    /// The new styles take the same space.
    Paint,
    Layout,
}

impl AnimatedStyle {
    /// Shows `style` at once, as an element does that enters the tree.
    fn resting(style: Style) -> Self {
        Self {
            shown: style,
            change: None,
            seen: true,
        }
    }

    /// Moves on by `delta_time` towards `target`. A new target starts a change
    /// from the style on screen.
    fn advance(&mut self, target: Style, delta_time: f32) -> Restyled {
        let heading = self.change.as_ref().map_or(&self.shown, |it| &it.to);
        if *heading != target {
            self.change = Some(Box::new(StyleChange {
                from: self.shown.clone(),
                to: target,
                elapsed: 0.0,
            }));
        }
        let Some(change) = &mut self.change else {
            return Restyled::Nothing;
        };
        change.elapsed += delta_time;
        let shown = match change.to.transition.progress(change.elapsed) {
            Some(amount) => Style::lerp(&change.from, &change.to, amount),
            None => {
                let end = change.to.clone();
                self.change = None;
                end
            }
        };
        let restyled = if shown == self.shown {
            Restyled::Nothing
        } else if shown.lays_out_like(&self.shown) {
            Restyled::Paint
        } else {
            Restyled::Layout
        };
        self.shown = shown;
        restyled
    }
}

impl InteractionState {
    /// The style the element `id` has on screen, when it has a transition.
    pub(in crate::ui) fn animated_style(&self, id: &ElementId) -> Option<&Style> {
        self.animated_styles.get(id).map(|style| &style.shown)
    }
}

impl UiRuntime {
    /// Moves every transition in `root` on by `delta_time`, and forgets the
    /// styles of elements that left the tree or lost their transition.
    pub(super) fn update_transitions(
        &mut self,
        root: &Element,
        theme: &Theme,
        delta_time: f32,
    ) -> Restyled {
        let restyled = self.update_element_transitions(root, theme, delta_time.max(0.0));
        let styles = &mut self.state.animated_styles;
        styles.retain(|_, style| std::mem::take(&mut style.seen));
        restyled
    }

    fn update_element_transitions(
        &mut self,
        element: &Element,
        theme: &Theme,
        delta_time: f32,
    ) -> Restyled {
        let theme = element.theme.as_deref().unwrap_or(theme);
        let mut restyled = Restyled::Nothing;
        let mut tooltip = None;
        if let Some(id) = &element.id {
            if element.has_transition(theme) {
                let target = resolve_style(element, theme, &self.state);
                match self.state.animated_styles.get_mut(id) {
                    Some(style) => {
                        style.seen = true;
                        restyled = style.advance(target, delta_time);
                    }
                    None => {
                        let style = AnimatedStyle::resting(target);
                        self.state.animated_styles.insert(id.clone(), style);
                    }
                }
            } else if !self.state.animated_styles.is_empty()
                // Removing hashes the id, also when there is nothing to remove.
                && self.state.animated_styles.remove(id).is_some()
            {
                restyled = Restyled::Layout;
            }
            tooltip = element.tooltip.as_deref();
            tooltip = tooltip.filter(|_| self.state.shows_tooltip(id));
        }
        for child in element.children_and_dialogs().chain(tooltip) {
            let child = self.update_element_transitions(child, theme, delta_time);
            restyled = restyled.max(child);
        }
        restyled
    }
}

/// Gives the elements of `node` the colors and shapes `state` shows them with.
/// They take no other space than before.
pub(super) fn repaint(node: &mut LayoutNode, state: &InteractionState) {
    let id = node.id.as_ref();
    if let Some(shown) = id.and_then(|id| state.animated_style(id)) {
        node.style.take_paint_from(shown);
    }
    let tooltip = node.tooltip.as_deref_mut();
    let inside = node.children.iter_mut().chain(&mut node.dialogs);
    for child in inside.chain(tooltip) {
        repaint(child, state);
    }
}

#[cfg(test)]
mod tests;
