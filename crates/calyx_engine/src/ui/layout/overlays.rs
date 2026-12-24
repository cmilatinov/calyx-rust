//! Dialogs and tooltips. They lie in the view, not in the element that holds
//! them, so they are laid out once the tree under them is placed.

use super::{clip_under, fit, place, place_in, size_in, LayoutNode};
use crate::ui::context::UiContext;
use crate::ui::dialog::DialogLayout;
use crate::ui::element::Element;
use crate::ui::geometry::{UiPoint, UiRect, UiSize};
use crate::ui::runtime::InteractionState;
use crate::ui::style::PointerEvents;
use crate::ui::widgets::ElementId;

/// Adds the dialogs and the shown tooltips of `element` and those inside it to
/// `node`, which is placed. `viewport` is the view in points. The layer of a HUD
/// component inside it has its own already.
pub(super) fn lay_out(
    element: &Element,
    node: &mut LayoutNode,
    ui: &UiContext,
    viewport: UiRect,
    state: &InteractionState,
) {
    let view = viewport.scaled(1.0 / ui.scale());
    let id = element.id.as_ref();
    let shown = element.tooltip.as_ref();
    let shown = shown.filter(|_| id.is_some_and(|id| state.shows_tooltip(id)));
    node.tooltip = shown.map(|tooltip| {
        let mut shown = fit(tooltip, ui, view.size(), viewport, state);
        let size = size_in(&shown, view.size());
        let origin = tooltip_origin(&shown, size, node.rect, view);
        place(tooltip, &mut shown, origin, size, state);
        Box::new(shown)
    });
    for dialog in &element.dialogs {
        let mut open = fit(dialog, ui, view.size(), viewport, state);
        let anchor = open.style.anchor;
        place_in(dialog, &mut open, view, anchor, state);
        open.dialog = dialog.widget.dialog().map(|widget| DialogLayout {
            view,
            dim: ui.theme().dialog_dim,
            closable: widget.closable,
            place: dialog.id.as_ref().map_or(0, |id| state.dialog_place(id)),
        });
        lay_out(dialog, &mut open, ui, viewport, state);
        node.dialogs.push(open);
    }
    for (element, child) in element.children.iter().zip(&mut node.children) {
        if element.theme.is_none() {
            lay_out(element, child, ui, viewport, state);
        }
    }
}

/// Where a tooltip of `size` goes for the element at `target`: above it, or
/// below when there is only room there, and moved to stay inside `view`. Its
/// margin keeps it off both.
fn tooltip_origin(tooltip: &LayoutNode, size: UiSize, target: UiRect, view: UiRect) -> UiPoint {
    let margin = tooltip.style.margin;
    let outer = UiSize::new(
        size.width + margin.horizontal(),
        size.height + margin.vertical(),
    );
    let above = target.min.y - outer.height;
    let fits_below = target.max.y + outer.height <= view.max.y;
    let y = if above < view.min.y && fits_below {
        target.max.y
    } else {
        above
    };
    let x = (target.min.x + target.max.x - outer.width) * 0.5;
    UiPoint::new(
        x.min(view.max.x - outer.width).max(view.min.x),
        y.min(view.max.y - outer.height).max(view.min.y),
    )
}

/// The element whose tooltip the pointer at `point` brings up: the innermost
/// with a tooltip, of those nothing else covers there.
pub(in crate::ui) fn tooltip_under(root: &LayoutNode, point: UiPoint) -> Option<&ElementId> {
    tooltip_in(root, point, None).flatten()
}

/// `None` when nothing in `node` is at `point`, and `Some(None)` when an element
/// without a tooltip is, which covers those behind it.
fn tooltip_in(
    node: &LayoutNode,
    point: UiPoint,
    clip: Option<UiRect>,
) -> Option<Option<&ElementId>> {
    let clip = clip_under(node, point, clip)?;
    let id = node.id.as_ref();
    let own = id.filter(|_| node.has_tooltip);
    let mut in_front = node.children.iter().rev();
    if let Some(inside) = in_front.find_map(|child| tooltip_in(child, point, clip)) {
        return Some(inside.or(own));
    }
    let covers = id.is_some() && node.style.pointer_events == PointerEvents::Auto;
    (covers || own.is_some()).then_some(own)
}
