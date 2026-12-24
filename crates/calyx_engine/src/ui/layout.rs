use super::element::Element;
use super::geometry::{UiPoint, UiRect, UiSize};
use super::runtime::InteractionState;
use super::scroll_area::{ScrollAreaWidget, ScrollLayout};
use super::style::{AlignItems, JustifyContent, PointerEvents, Style, Theme, UiLength};
use super::widgets::{ElementId, UiLayoutKind, UiWidget};

/// Final layout node used for hit testing and paint generation.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutNode {
    pub id: Option<ElementId>,
    pub rect: UiRect,
    pub content_rect: UiRect,
    pub style: Style,
    /// Whether the pointer is over this element, as its hover style sees it,
    /// for widgets whose painting depends on more than the resolved style.
    pub hovered: bool,
    /// Whether this element holds the pointer press, as its pressed style
    /// sees it.
    pub pressed: bool,
    /// Whether this element holds keyboard focus.
    pub focused: bool,
    /// Whether this element holds keyboard focus that shows, as its focus
    /// style sees it.
    pub focus_visible: bool,
    /// Whether the default focus ring marks this element: its focus shows and
    /// it has no focus style of its own.
    pub focus_ring: bool,
    /// Whether Tab stops at this element, when it takes clicks.
    pub tab_stop: bool,
    /// The value and caret the runtime is editing, when this element is the
    /// focused text field.
    pub text_edit: Option<super::text_field::TextEditState>,
    /// What shows of the content, when this element is a scroll area.
    pub scroll: Option<ScrollLayout>,
    /// The events that go no further down than this element.
    pub stops_down: Vec<super::events::PointerEventKind>,
    /// The events that go no further up than this element.
    pub stops_up: Vec<super::events::PointerEventKind>,
    pub children: Vec<LayoutNode>,
}

impl LayoutNode {
    pub fn find(&self, id: &ElementId) -> Option<&LayoutNode> {
        if self.id.as_ref() == Some(id) {
            return Some(self);
        }
        self.children.iter().find_map(|child| child.find(id))
    }
}

#[derive(Clone, Copy)]
struct Constraints {
    max: UiSize,
}

pub fn layout_tree(
    root: &Element,
    viewport: UiRect,
    theme: &Theme,
    state: &InteractionState,
) -> LayoutNode {
    layout_node(
        root,
        Constraints {
            max: viewport.size(),
        },
        viewport.min,
        theme,
        state,
    )
}

fn layout_node(
    element: &Element,
    constraints: Constraints,
    origin: UiPoint,
    theme: &Theme,
    state: &InteractionState,
) -> LayoutNode {
    let widget = element.widget.as_ref();
    let style = resolve_style(element, theme, state);
    let margin_origin = UiPoint::new(origin.x + style.margin.left, origin.y + style.margin.top);
    let margin_constraints = UiSize::new(
        (constraints.max.width - style.margin.horizontal()).max(0.0),
        (constraints.max.height - style.margin.vertical()).max(0.0),
    );
    let outer_size = resolve_size(widget, &style, margin_constraints);
    let rect = UiRect::from_min_size(margin_origin, outer_size);
    let content_rect = rect.inset(style.padding);

    let mut scroll = None;
    let children = match widget.layout_kind() {
        UiLayoutKind::Scroll => {
            let Some(area) = widget.scroll_area() else {
                unreachable!("only a scroll area lays out by scrolling");
            };
            let (shown, children) =
                layout_scroll(element, area, content_rect, style.gap, theme, state);
            scroll = Some(shown);
            children
        }
        UiLayoutKind::Row => layout_flex(element, content_rect, true, theme, state),
        UiLayoutKind::Column => layout_flex(element, content_rect, false, theme, state),
        UiLayoutKind::Stack => element
            .children
            .iter()
            .map(|child| {
                layout_node(
                    child,
                    Constraints {
                        max: content_rect.size(),
                    },
                    content_rect.min,
                    theme,
                    state,
                )
            })
            .collect(),
        UiLayoutKind::Center => element
            .children
            .iter()
            .map(|child| {
                let child_style = resolve_style(child, theme, state);
                let child_size =
                    resolve_size(child.widget.as_ref(), &child_style, content_rect.size());
                let child_origin = UiPoint::new(
                    content_rect.min.x + (content_rect.width() - child_size.width).max(0.0) * 0.5,
                    content_rect.min.y + (content_rect.height() - child_size.height).max(0.0) * 0.5,
                );
                layout_node(
                    child,
                    Constraints { max: child_size },
                    child_origin,
                    theme,
                    state,
                )
            })
            .collect(),
        _ => element
            .children
            .iter()
            .map(|child| {
                layout_node(
                    child,
                    Constraints {
                        max: content_rect.size(),
                    },
                    content_rect.min,
                    theme,
                    state,
                )
            })
            .collect(),
    };

    let id = element.id.as_ref();
    let focused = id.is_some() && state.focused.as_ref() == id;
    let focus_visible = focused && state.focus_visible;
    LayoutNode {
        id: element.id.clone(),
        rect,
        content_rect,
        style,
        hovered: id.is_some_and(|id| state.hovered.contains(id)),
        pressed: id.is_some() && state.pressed.as_ref() == id,
        focused,
        focus_visible,
        focus_ring: focus_visible && element.focus_style.is_none(),
        tab_stop: element.tab_stop,
        text_edit: state.text_edit.as_ref().filter(|_| focused).cloned(),
        scroll,
        stops_down: element.stops_down.clone(),
        stops_up: element.stops_up.clone(),
        children,
    }
}

pub fn resolve_style(element: &Element, theme: &Theme, state: &InteractionState) -> Style {
    let mut style = theme.default_style.clone();
    element.style.apply_to(&mut style);
    if let Some(id) = element.id.as_ref() {
        let hover_amount = if style.transition_duration <= f32::EPSILON {
            if state.hovered.contains(id) {
                1.0
            } else {
                0.0
            }
        } else {
            state.hover_transition(id)
        };
        if hover_amount > 0.0 {
            let base = style.clone();
            let mut target = base.clone();
            element.hover_style.apply_to(&mut target);
            style = Style::lerp(&base, &target, ease_transition(hover_amount));
        }

        if state.focus_visible && state.focused.as_ref() == Some(id) {
            if let Some(focus_style) = &element.focus_style {
                focus_style.apply_to(&mut style);
            }
        }

        let pressed_amount = if style.transition_duration <= f32::EPSILON {
            if state.pressed.as_ref() == Some(id) {
                1.0
            } else {
                0.0
            }
        } else {
            state.pressed_transition(id)
        };
        if pressed_amount > 0.0 {
            let base = style.clone();
            let mut target = base.clone();
            element.pressed_style.apply_to(&mut target);
            style = Style::lerp(&base, &target, ease_transition(pressed_amount));
        }
    }
    style.opacity = style.opacity.clamp(0.0, 1.0);
    style
}

fn ease_transition(amount: f32) -> f32 {
    let amount = amount.clamp(0.0, 1.0);
    amount * amount * (3.0 - 2.0 * amount)
}

fn layout_flex(
    element: &Element,
    content_rect: UiRect,
    horizontal: bool,
    theme: &Theme,
    state: &InteractionState,
) -> Vec<LayoutNode> {
    let parent_style = resolve_style(element, theme, state);
    let count = element.children.len();
    if count == 0 {
        return Vec::new();
    }
    let gap_total = parent_style.gap * count.saturating_sub(1) as f32;
    let main_available = if horizontal {
        content_rect.width()
    } else {
        content_rect.height()
    };
    let cross_available = if horizontal {
        content_rect.height()
    } else {
        content_rect.width()
    };

    let mut margin_total = 0.0;
    let child_styles: Vec<_> = element
        .children
        .iter()
        .map(|child| resolve_style(child, theme, state))
        .collect();
    let child_metrics: Vec<_> = element
        .children
        .iter()
        .zip(child_styles.iter())
        .map(|(child, style)| {
            margin_total += main_margin(style, horizontal);
            let child_size = child
                .widget
                .default_size(style, UiSize::new(main_available, cross_available));
            let main_length = if horizontal {
                style.width
            } else {
                style.height
            };
            let explicit_main = resolve_length(main_length, main_available);
            let basis = resolve_length(style.flex_basis, main_available)
                .or(explicit_main)
                .unwrap_or(if horizontal {
                    child_size.width
                } else {
                    child_size.height
                });
            let is_flex = matches!(main_length, UiLength::Fill) || style.flex_grow > 0.0;
            let shrink_weight = if is_flex {
                0.0
            } else {
                style.flex_shrink.max(0.0) * basis
            };
            (basis, is_flex, shrink_weight)
        })
        .collect();
    let fixed_total: f32 = child_metrics
        .iter()
        .filter_map(|(basis, is_flex, _)| (!is_flex).then_some(*basis))
        .sum();
    let flex_total: f32 = child_styles
        .iter()
        .zip(child_metrics.iter())
        .filter_map(|(style, (_, is_flex, _))| is_flex.then_some(style.flex_grow.max(1.0)))
        .sum();
    let shrink_total: f32 = child_metrics
        .iter()
        .map(|(_, _, shrink_weight)| *shrink_weight)
        .sum();
    let available_for_fixed = (main_available - margin_total - gap_total).max(0.0);
    let fixed_overflow = (fixed_total - available_for_fixed).max(0.0);
    let fixed_shrink_total = if shrink_total > 0.0 {
        fixed_overflow.min(fixed_total)
    } else {
        0.0
    };
    let fixed_used = fixed_total - fixed_shrink_total;
    let remaining = (main_available - fixed_used - margin_total - gap_total).max(0.0);
    let used_main =
        fixed_used + margin_total + gap_total + if flex_total > 0.0 { remaining } else { 0.0 };
    let space_between = if parent_style.justify_content == JustifyContent::SpaceBetween
        && count > 1
        && flex_total <= 0.0
    {
        (main_available - used_main).max(0.0) / count.saturating_sub(1) as f32
    } else {
        0.0
    };
    let mut cursor = match parent_style.justify_content {
        JustifyContent::Center => (main_available - used_main).max(0.0) * 0.5,
        JustifyContent::End => (main_available - used_main).max(0.0),
        _ => 0.0,
    };

    element
        .children
        .iter()
        .zip(child_styles.iter())
        .zip(child_metrics.iter())
        .map(|((child, style), (basis, is_flex, shrink_weight))| {
            let default = child
                .widget
                .default_size(style, UiSize::new(main_available, cross_available));
            let main = if *is_flex {
                remaining * style.flex_grow.max(1.0) / flex_total.max(1.0)
            } else if fixed_shrink_total > 0.0 && shrink_total > 0.0 {
                (*basis - fixed_shrink_total * *shrink_weight / shrink_total).max(0.0)
            } else {
                resolve_length(
                    if horizontal {
                        style.width
                    } else {
                        style.height
                    },
                    main_available,
                )
                .unwrap_or(if horizontal {
                    default.width
                } else {
                    default.height
                })
            };
            let main_margin = main_margin(style, horizontal);
            let cross_margin = cross_margin(style, horizontal);
            let cross = resolve_length(
                if horizontal {
                    style.height
                } else {
                    style.width
                },
                cross_available,
            )
            .unwrap_or(match parent_style.align_items {
                AlignItems::Stretch => (cross_available - cross_margin).max(0.0),
                _ => {
                    if horizontal {
                        default.height
                    } else {
                        default.width
                    }
                }
            });
            let allocated_cross = cross + cross_margin;
            let cross_offset = match parent_style.align_items {
                AlignItems::Center => (cross_available - allocated_cross).max(0.0) * 0.5,
                AlignItems::End => (cross_available - allocated_cross).max(0.0),
                _ => 0.0,
            };
            let origin = if horizontal {
                UiPoint::new(
                    content_rect.min.x + cursor,
                    content_rect.min.y + cross_offset,
                )
            } else {
                UiPoint::new(
                    content_rect.min.x + cross_offset,
                    content_rect.min.y + cursor,
                )
            };
            let allocated_main = main + main_margin;
            let size = if horizontal {
                UiSize::new(allocated_main, allocated_cross)
            } else {
                UiSize::new(allocated_cross, allocated_main)
            };
            cursor += allocated_main + parent_style.gap + space_between;
            layout_node(child, Constraints { max: size }, origin, theme, state)
        })
        .collect()
}

/// Stacks the children of a scroll area at their own heights, moved up by how
/// far it is scrolled. Percentages and `Fill` are of the part in view.
fn layout_scroll(
    element: &Element,
    area: &ScrollAreaWidget,
    view: UiRect,
    gap: f32,
    theme: &Theme,
    state: &InteractionState,
) -> (ScrollLayout, Vec<LayoutNode>) {
    let children = &element.children;
    let heights: Vec<f32> = children
        .iter()
        .map(|child| {
            let style = resolve_style(child, theme, state);
            let height = resolve_length(style.height, view.height())
                .unwrap_or_else(|| child.widget.default_size(&style, view.size()).height);
            height + style.margin.vertical()
        })
        .collect();
    let gaps = gap * children.len().saturating_sub(1) as f32;
    let id = element.id.as_ref();
    let shown = ScrollLayout::new(
        area,
        view,
        heights.iter().sum::<f32>() + gaps,
        id.and_then(|id| state.scroll_position(id)),
        id.is_some() && state.lit_scroll_bar.as_ref() == id,
    );
    let mut top = view.min.y - shown.offset;
    let children = children
        .iter()
        .zip(heights)
        .map(|(child, height)| {
            let origin = UiPoint::new(view.min.x, top);
            top += height + gap;
            let max = UiSize::new(view.width(), height.max(view.height()));
            layout_node(child, Constraints { max }, origin, theme, state)
        })
        .collect();
    (shown, children)
}

fn main_margin(style: &Style, horizontal: bool) -> f32 {
    if horizontal {
        style.margin.horizontal()
    } else {
        style.margin.vertical()
    }
}

fn cross_margin(style: &Style, horizontal: bool) -> f32 {
    if horizontal {
        style.margin.vertical()
    } else {
        style.margin.horizontal()
    }
}

fn resolve_size(widget: &dyn UiWidget, style: &Style, max: UiSize) -> UiSize {
    let default = widget.default_size(style, max);
    let width = resolve_length(style.width, max.width).unwrap_or(default.width);
    let height = resolve_length(style.height, max.height).unwrap_or(default.height);
    apply_constraints(UiSize::new(width, height), style, max)
}

fn apply_constraints(mut size: UiSize, style: &Style, max: UiSize) -> UiSize {
    if let Some(value) = resolve_length(style.min_width, max.width) {
        size.width = size.width.max(value);
    }
    if let Some(value) = resolve_length(style.min_height, max.height) {
        size.height = size.height.max(value);
    }
    if let Some(value) = resolve_length(style.max_width, max.width) {
        size.width = size.width.min(value);
    }
    if let Some(value) = resolve_length(style.max_height, max.height) {
        size.height = size.height.min(value);
    }
    size.width = size.width.min(max.width).max(0.0);
    size.height = size.height.min(max.height).max(0.0);
    size
}

fn resolve_length(length: UiLength, parent: f32) -> Option<f32> {
    match length {
        UiLength::Auto => None,
        UiLength::Px(value) => Some(value.max(0.0)),
        UiLength::Percent(value) => Some(parent * value.clamp(0.0, 1.0)),
        UiLength::Fill => Some(parent.max(0.0)),
    }
}

/// Returns the deepest interactive path under `point`, front-most children first.
pub fn hit_test_path(root: &LayoutNode, point: super::geometry::UiPoint) -> Option<Vec<ElementId>> {
    hit_test_path_clipped(root, point, None)
}

fn hit_test_path_clipped(
    root: &LayoutNode,
    point: super::geometry::UiPoint,
    clip: Option<UiRect>,
) -> Option<Vec<ElementId>> {
    if !root.rect.contains(point) {
        return None;
    }
    if clip.is_some_and(|clip| !clip.contains(point)) {
        return None;
    }
    let clip = if root.style.clip {
        Some(match clip {
            Some(clip) => intersect_rects(clip, root.content_rect)?,
            None => root.content_rect,
        })
    } else {
        clip
    };
    if clip.is_some_and(|clip| !clip.contains(point)) {
        return None;
    }
    let interactive = root.style.pointer_events == PointerEvents::Auto;
    let bar = root.scroll.as_ref().and_then(ScrollLayout::track);
    if interactive && bar.is_some_and(|bar| bar.contains(point)) {
        return root.id.as_ref().map(|id| vec![id.clone()]);
    }
    for child in root.children.iter().rev() {
        if let Some(mut path) = hit_test_path_clipped(child, point, clip) {
            if let Some(id) = &root.id {
                path.insert(0, id.clone());
            }
            return Some(path);
        }
    }
    if interactive {
        root.id.as_ref().map(|id| vec![id.clone()])
    } else {
        None
    }
}

/// The elements that take clicks, in tree order.
pub(super) fn clickable_nodes(root: &LayoutNode) -> Vec<&LayoutNode> {
    fn collect<'a>(root: &'a LayoutNode, node: &'a LayoutNode, found: &mut Vec<&'a LayoutNode>) {
        if takes_clicks(root, node) {
            found.push(node);
        }
        for child in &node.children {
            collect(root, child, found);
        }
    }
    let mut found = Vec::new();
    collect(root, root, &mut found);
    found
}

/// Whether a click at the center of `node` reaches it or an element inside
/// it, so an element that is clipped away, empty or covered by another, such
/// as one under a modal dialog, does not take clicks.
pub(super) fn takes_clicks(root: &LayoutNode, node: &LayoutNode) -> bool {
    let Some(id) = &node.id else {
        return false;
    };
    let UiRect { min, max } = node.rect;
    let center = UiPoint::new((min.x + max.x) * 0.5, (min.y + max.y) * 0.5);
    node.style.pointer_events == PointerEvents::Auto
        && node.rect.width() > 0.0
        && node.rect.height() > 0.0
        && hit_test_path(root, center).is_some_and(|path| path.contains(id))
}

/// Returns every element under `point` for hover styling and hover response state.
///
/// Hover intentionally ignores pointer event blocking so overlays can react while also
/// allowing background elements beneath them to react to hover.
pub fn hover_hit_ids(root: &LayoutNode, point: super::geometry::UiPoint) -> Vec<ElementId> {
    let mut ids = Vec::new();
    collect_hover_hits(root, point, None, &mut ids);
    ids
}

fn collect_hover_hits(
    node: &LayoutNode,
    point: super::geometry::UiPoint,
    clip: Option<UiRect>,
    ids: &mut Vec<ElementId>,
) {
    if !node.rect.contains(point) {
        return;
    }
    if clip.is_some_and(|clip| !clip.contains(point)) {
        return;
    }
    let clip = if node.style.clip {
        match clip {
            Some(clip) => intersect_rects(clip, node.content_rect),
            None => Some(node.content_rect),
        }
    } else {
        clip
    };
    if clip.is_some_and(|clip| !clip.contains(point)) {
        return;
    }
    if let Some(id) = &node.id {
        ids.push(id.clone());
    }
    for child in &node.children {
        collect_hover_hits(child, point, clip, ids);
    }
}

fn intersect_rects(a: UiRect, b: UiRect) -> Option<UiRect> {
    let min = UiPoint::new(a.min.x.max(b.min.x), a.min.y.max(b.min.y));
    let max = UiPoint::new(a.max.x.min(b.max.x), a.max.y.min(b.max.y));
    (min.x <= max.x && min.y <= max.y).then_some(UiRect { min, max })
}
