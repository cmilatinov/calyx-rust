//! Dialogs, popovers and tooltips. They lie in the view, not in the element that
//! holds them, so they are laid out once the tree under them is placed.

use super::{clip_under, fit, place, place_in, size_in, LayoutNode};
use crate::context::UiContext;
use crate::dialog::DialogLayout;
use crate::element::Element;
use crate::geometry::{EdgeInsets, UiPoint, UiRect, UiSize};
use crate::popover::{PopoverRole, PopoverSide, PopoverWidget};
use crate::runtime::InteractionState;
use crate::style::{PointerEvents, Style, UiColor};
use crate::widgets::ElementId;

/// Adds the open dialogs, popovers and tooltips of `element` and those inside it to
/// `node`, which is placed. `viewport` is the view in points. The layer of a HUD
/// component inside it has its own already.
pub(super) fn lay_out(
    element: &Element,
    node: &mut LayoutNode,
    ui: &UiContext,
    viewport: UiRect,
    state: &InteractionState,
) {
    lay_out_in(None, element, node, ui, viewport, state);
}

/// [`lay_out`] for an element in the menu that lies at `menu`, if it is in one.
fn lay_out_in(
    menu: Option<UiRect>,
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
        let origin = Beside::tooltip(node.rect, menu).origin(&shown, size, view);
        place(tooltip, &mut shown, origin, size, state);
        Box::new(shown)
    });
    for dialog in element.dialogs.iter().filter(|it| state.is_open(it)) {
        let mut open = fit(dialog, ui, view.size(), viewport, state);
        let popover = dialog.widget.popover();
        if let Some(options) = dialog.widget.option_list() {
            let size = size_in(&open, view.size());
            let (origin, size) = options_beside(
                node.rect,
                open.style.margin,
                size,
                options.full_height,
                view,
            );
            place(dialog, &mut open, origin, size, state);
        } else if let Some(popover) = popover {
            let size = size_in(&open, view.size());
            let beside = Beside::popover(popover, &open.style, node.rect, ui.scale());
            let origin = beside.origin(&open, size, view);
            place(dialog, &mut open, origin, size, state);
        } else {
            let anchor = open.style.anchor;
            place_in(dialog, &mut open, view, anchor, state);
        }
        let widget = dialog.widget.dialog();
        open.dialog = Some(DialogLayout {
            view,
            dim: widget.map_or(UiColor::TRANSPARENT, |_| ui.theme().dialog_dim),
            closable: widget.is_none_or(|widget| widget.closable),
            popover: popover.map(|popover| popover.role),
            place: dialog.id.as_ref().map_or(0, |id| state.dialog_place(id)),
        });
        let in_menu = popover.is_some_and(|popover| popover.role.is_menu());
        let menu = in_menu.then_some(open.rect);
        lay_out_in(menu, dialog, &mut open, ui, viewport, state);
        node.dialogs.push(open);
    }
    for (element, child) in element.children.iter().zip(&mut node.children) {
        if element.theme.is_none() {
            lay_out_in(menu, element, child, ui, viewport, state);
        }
    }
}

/// Where a list of options with `margin` lies next to the element at `target`, and the
/// size it gets there. It is at least as wide as the element, and as high as it has
/// room. It lies below unless there is more room above and it needs that when it is
/// `full_height` high, so that it stays on one side while the player searches.
fn options_beside(
    target: UiRect,
    margin: EdgeInsets,
    size: UiSize,
    full_height: f32,
    view: UiRect,
) -> (UiPoint, UiSize) {
    let above = target.min.y - view.min.y - margin.vertical();
    let below = view.max.y - target.max.y - margin.vertical();
    let is_below = full_height <= below || below >= above;
    let room = if is_below { below } else { above };
    let size = UiSize::new(
        size.width
            .max(target.width())
            .min(view.width() - margin.horizontal())
            .max(0.0),
        size.height.min(room).max(0.0),
    );
    let x = target.min.x - margin.left;
    let furthest = view.max.x - size.width - margin.horizontal();
    let y = if is_below {
        target.max.y
    } else {
        target.min.y - size.height - margin.vertical()
    };
    (UiPoint::new(x.min(furthest).max(view.min.x), y), size)
}

/// Where a popover or a tooltip lies next to an element.
struct Beside {
    target: UiRect,
    side: PopoverSide,
    /// Which part of it, from 0 to 1, lies at the same part of the target along
    /// that side.
    align: f32,
    /// How far before that place it starts.
    lead: f32,
}

impl Beside {
    /// The place of a tooltip for the element at `target`. In a menu it lies beside
    /// the whole menu, so that it covers none of the items.
    fn tooltip(target: UiRect, menu: Option<UiRect>) -> Self {
        let (target, side) = match menu {
            Some(menu) => {
                let min = UiPoint::new(menu.min.x, target.min.y);
                let max = UiPoint::new(menu.max.x, target.max.y);
                (UiRect { min, max }, PopoverSide::Right)
            }
            None => (target, PopoverSide::Above),
        };
        Self {
            target,
            side,
            align: 0.5,
            lead: 0.0,
        }
    }

    /// The place of `popover`, whose node has `style`, for the element at `target`.
    /// One unit of its HUD takes `scale` points.
    fn popover(popover: &PopoverWidget, style: &Style, target: UiRect, scale: f32) -> Self {
        let at = popover.at.map(|point| point.scaled(1.0 / scale));
        let vertical = matches!(popover.side, PopoverSide::Below | PopoverSide::Above);
        Self {
            target: at.map_or(target, |point| UiRect {
                min: point,
                max: point,
            }),
            side: popover.side,
            align: 0.0,
            // Its margin only keeps it off the target and the edges of the view.
            lead: match popover.role {
                _ if vertical => style.margin.left,
                // The first item of a submenu lies level with the item it is for.
                PopoverRole::Submenu => style.margin.top + style.padding.top,
                _ => style.margin.top,
            },
        }
    }

    /// Where `node` goes with its margin when it is `size` large: on its side, or
    /// the opposite one when there is only room there, and moved to stay inside
    /// `view`.
    fn origin(&self, node: &LayoutNode, size: UiSize, view: UiRect) -> UiPoint {
        let (target, margin) = (self.target, node.style.margin);
        let outer = UiSize::new(
            size.width + margin.horizontal(),
            size.height + margin.vertical(),
        );
        // Each span is a start and an end along one axis.
        let next_to = |target: (f32, f32), view: (f32, f32), length: f32, after_first: bool| {
            let (before, after) = (target.0 - length, target.1);
            let (fits_before, fits_after) = (before >= view.0, after + length <= view.1);
            let is_after = if after_first {
                fits_after || !fits_before
            } else {
                fits_after && !fits_before
            };
            if is_after {
                after
            } else {
                before
            }
        };
        let along = |target: (f32, f32), length: f32| {
            target.0 + (target.1 - target.0 - length) * self.align - self.lead
        };
        let (target_x, target_y) = ((target.min.x, target.max.x), (target.min.y, target.max.y));
        let (x, y) = match self.side {
            PopoverSide::Below | PopoverSide::Above => {
                let after_first = self.side == PopoverSide::Below;
                let view = (view.min.y, view.max.y);
                (
                    along(target_x, outer.width),
                    next_to(target_y, view, outer.height, after_first),
                )
            }
            PopoverSide::Right | PopoverSide::Left => {
                let after_first = self.side == PopoverSide::Right;
                let view = (view.min.x, view.max.x);
                (
                    next_to(target_x, view, outer.width, after_first),
                    along(target_y, outer.height),
                )
            }
        };
        UiPoint::new(
            x.min(view.max.x - outer.width).max(view.min.x),
            y.min(view.max.y - outer.height).max(view.min.y),
        )
    }
}

/// The element whose tooltip the pointer at `point` brings up: the innermost
/// with a tooltip, of those nothing else covers there.
pub(crate) fn tooltip_under(root: &LayoutNode, point: UiPoint) -> Option<&ElementId> {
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
