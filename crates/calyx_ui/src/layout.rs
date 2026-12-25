use super::context::UiContext;
use super::cursor::UiCursor;
use super::dialog::DialogLayout;
use super::element::Element;
use super::fitted_text::shrink_to_fit;
use super::geometry::{EdgeInsets, UiPoint, UiRect, UiSize};
use super::paint::FocusRing;
use super::runtime::InteractionState;
use super::scroll_area::ScrollLayout;
use super::split::SplitWidget;
use super::style::{
    AlignItems, Anchor, Border, JustifyContent, PointerEvents, Style, UiColor, UiLength,
};
use super::theme::{ScrollBarLook, StateLook, Theme, WidgetKind};
use super::widgets::{ElementId, UiLayoutKind, UiWidget};

mod grid;
mod overlays;
mod split;
mod wrapping_row;

pub use grid::GridColumns;
pub(super) use overlays::tooltip_under;

/// How far sizes may miss the space they share, which leaves rounding out.
const SHARE_EPSILON: f32 = 0.001;
/// How far a child may miss the end of a line and still fit on it, so that
/// rounding does not break a line that was measured to fit.
const FIT_EPSILON: f32 = 0.01;

/// Final layout node used for hit testing and paint generation. Its rectangles and its style are in
/// units of the HUD it is in.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutNode {
    pub id: Option<ElementId>,
    pub rect: UiRect,
    pub content_rect: UiRect,
    /// How many points of the view a unit of this element's HUD takes.
    pub scale: f32,
    /// The size that fits the element's content within its own limits. Its
    /// parent reads it to choose the size of `rect`.
    fit: UiSize,
    /// Whether this element or one inside it wraps its text, starts new lines
    /// when it is full or shrinks its text to fit, all of which depend on its
    /// final width.
    wraps: bool,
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
    /// The default focus ring, when it marks this element: its focus shows and
    /// neither a focus style nor the look of a text field or a menu item marks it.
    pub focus_ring: Option<FocusRing>,
    /// The theme's fill behind selected text.
    pub selection_color: UiColor,
    /// The theme's look of a scrollbar.
    scroll_bar: ScrollBarLook,
    /// Whether the player cannot use this element now.
    pub disabled: bool,
    /// The cursor over this element: the one the game set, or else its widget's
    /// while it is not disabled.
    pub cursor: Option<UiCursor>,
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
    /// How this element lies over the view, when it is a dialog or a popover.
    pub dialog: Option<DialogLayout>,
    /// The open dialogs and popovers among the children of the element.
    pub dialogs: Vec<LayoutNode>,
    /// Whether the element has a tooltip to show.
    has_tooltip: bool,
    /// The element's tooltip, while it shows.
    pub tooltip: Option<Box<LayoutNode>>,
}

impl LayoutNode {
    /// `rect`, which is in the units of this element, in points of the view.
    pub(super) fn in_view(&self, rect: UiRect) -> UiRect {
        rect.scaled(self.scale)
    }

    /// Whether the element takes clicks where nothing clips or covers it.
    pub(super) fn could_take_clicks(&self) -> bool {
        self.id.is_some()
            && self.style.pointer_events == PointerEvents::Auto
            && !self.disabled
            && self.rect.width() > 0.0
            && self.rect.height() > 0.0
    }

    /// How many elements there are in this one, itself included.
    pub(super) fn count(&self) -> usize {
        let tooltip = self.tooltip.as_deref();
        let inside = self.children.iter().chain(&self.dialogs).chain(tooltip);
        1 + inside.map(LayoutNode::count).sum::<usize>()
    }

    pub fn find(&self, id: &ElementId) -> Option<&LayoutNode> {
        if self.id.as_ref() == Some(id) {
            return Some(self);
        }
        let tooltip = self.tooltip.as_deref();
        let mut inside = self.children.iter().chain(&self.dialogs).chain(tooltip);
        inside.find_map(|child| child.find(id))
    }
}

/// Lays out `root` in `viewport`: measures every element from the leaves up,
/// then places them from the root down. In between, elements around ones
/// that wrap get the height that fits their final width. `viewport` is in
/// points, and the layout in the units of `theme`'s scale there.
pub fn layout_tree(
    root: &Element,
    ui: &UiContext,
    viewport: UiRect,
    theme: &Theme,
    state: &InteractionState,
) -> LayoutNode {
    let ui = &ui.with_theme(theme, viewport.size());
    let view = viewport.scaled(1.0 / ui.scale());
    let mut node = fit(root, ui, view.size(), viewport, state);
    let size = size_in(&node, view.size());
    place(root, &mut node, view.min, size, state);
    overlays::lay_out(root, &mut node, ui, viewport, state);
    node
}

/// `element` at rest, only as wide as its content and at most `largest`, at the origin.
/// `node` is its node in the tree, and `ui` has its theme.
pub(super) fn lay_out_picture(
    element: &Element,
    node: &LayoutNode,
    largest: UiSize,
    ui: &UiContext,
    viewport: UiRect,
) -> LayoutNode {
    let state = &InteractionState::default();
    let area = node.rect.size();
    let mut picture = measure(element, ui, area, viewport, state);
    // A row is a part of the surface it lies on, which the picture leaves.
    if element.kind == WidgetKind::ListRow && !picture.style.background.is_visible() {
        let panel = ui.theme().popover;
        picture.style.background = panel.background;
        picture.style.border = Border::solid(panel.border, ui.theme().borders.thin);
    }
    let size = UiSize::new(
        picture.fit.width.min(area.width).min(largest.width),
        area.height.min(largest.height),
    );
    fit_height(element, ui, &mut picture, size.width, size.height);
    let margin = picture.style.margin;
    let origin = UiPoint::new(-margin.left, -margin.top);
    place(element, &mut picture, origin, size, state);
    picture
}

/// The node of `element` with its size in an area of size `area`, not yet placed.
/// `viewport` is the view in points.
fn fit(
    element: &Element,
    ui: &UiContext,
    area: UiSize,
    viewport: UiRect,
    state: &InteractionState,
) -> LayoutNode {
    let mut node = measure(element, ui, area, viewport, state);
    let width = size_in(&node, area).width;
    fit_height(element, ui, &mut node, width, area.height);
    node
}

/// The node of `element` with its style and its fitting size, not yet placed.
/// `parent` is the most space the parent's content can have, and `viewport` the
/// view in points.
fn measure(
    element: &Element,
    ui: &UiContext,
    parent: UiSize,
    viewport: UiRect,
    state: &InteractionState,
) -> LayoutNode {
    let theme = ui.theme();
    let id = element.id.as_ref();
    let animated = id.and_then(|id| state.animated_style(id));
    let style = animated.map_or_else(|| resolve_style(element, theme, state), Style::clone);
    let room = UiSize::new(
        content_room(&style, Axis::Horizontal, parent.width),
        content_room(&style, Axis::Vertical, parent.height),
    );
    let children: Vec<_> = element
        .children
        .iter()
        .map(|child| match &child.theme {
            Some(theme) => {
                let mut layer = layout_tree(child, ui, viewport, theme, state);
                // It is done, so nothing around it fits it again.
                layer.wraps = false;
                layer
            }
            None => measure(child, ui, room, viewport, state),
        })
        .collect();
    let fit = fitting_size(element.widget.as_ref(), ui, &style, &children, room, parent);

    let focused = id.is_some() && state.focused.as_ref() == id;
    let focus_visible = focused && state.focus_visible;
    let shows_focus = element.widget.text_field().is_some() || element.kind == WidgetKind::MenuItem;
    // A number is dragged until its text is edited.
    let cursor = if focused && state.text_edit.is_some() {
        Some(UiCursor::Text)
    } else {
        element.kind.cursor()
    };
    // The parts of a vector field get no style of their own from the game, so they have
    // the ring in a theme whose look for text fields does not show focus.
    let look_lacks_focus = element.widget.number_field().is_some()
        && element
            .look_in(theme)
            .is_none_or(|look| look.focused == look.resting);
    let marked_by_look = shows_focus && element.style.border.is_none() && !look_lacks_focus;
    let has_ring = focus_visible && element.focus_style.is_none() && !marked_by_look;
    LayoutNode {
        id: element.id.clone(),
        rect: UiRect::ZERO,
        content_rect: UiRect::ZERO,
        scale: ui.scale(),
        fit,
        wraps: style.text_wrap
            || wraps_children(element.widget.as_ref())
            || element.widget.min_font_size().is_some()
            || children.iter().any(|child| child.wraps),
        style,
        hovered: id.is_some_and(|id| state.hovered.contains(id)),
        pressed: id.is_some() && state.pressed.as_ref() == id,
        focused,
        focus_visible,
        focus_ring: has_ring.then(|| FocusRing::new(ui)),
        selection_color: theme.selection,
        scroll_bar: theme.scroll_bar,
        disabled: element.disabled,
        cursor: element
            .cursor
            .or_else(|| cursor.filter(|_| !element.disabled)),
        tab_stop: element.tab_stop,
        text_edit: state.text_edit.as_ref().filter(|_| focused).cloned(),
        scroll: None,
        stops_down: element.stops_down.clone(),
        stops_up: element.stops_up.clone(),
        children,
        dialog: None,
        dialogs: Vec::new(),
        has_tooltip: element.tooltip.is_some(),
        tooltip: None,
    }
}

/// The most an element's content can have along `axis` in a parent with
/// `parent` for its own content.
fn content_room(style: &Style, axis: Axis, parent: f32) -> f32 {
    let space = (parent - axis.edges(style.margin)).max(0.0);
    let outer = resolve_length(axis.length(style), parent, space).unwrap_or(space);
    (axis.limit(style, outer, parent) - axis.edges(style.padding)).max(0.0)
}

/// The size that fits the widget's own content and `children`, within the
/// limits of `style`. A pixel size replaces it. A percentage or `Fill` does
/// not, as it depends on the parent, whose size may depend on this one.
fn fitting_size(
    widget: &dyn UiWidget,
    ui: &UiContext,
    style: &Style,
    children: &[LayoutNode],
    room: UiSize,
    parent: UiSize,
) -> UiSize {
    let fixed = |axis: Axis| match axis.length(style) {
        UiLength::Px(size) => Some(size.max(0.0)),
        _ => None,
    };
    let (width, height) = (fixed(Axis::Horizontal), fixed(Axis::Vertical));
    let own = if width.is_some() && height.is_some() {
        UiSize::ZERO
    } else {
        widget.content_size(ui, style, room)
    };
    let kind = widget.layout_kind();
    let main_axis = main_axis(kind);
    // The size of children that lie in several lines.
    let lines = match kind {
        UiLayoutKind::WrappingRow => Some(wrapping_row::fitting_size(style, children, room.width)),
        UiLayoutKind::Grid => {
            let grid = grid_columns(widget);
            Some(grid::fitting_size(grid, style, children, room.width))
        }
        _ => None,
    };
    let fit = |axis: Axis, fixed: Option<f32>| {
        let size = fixed.unwrap_or_else(|| {
            let children = if let Some(lines) = lines {
                axis.of(lines)
            } else if main_axis == Some(axis) {
                let lengths = children.iter().map(|child| {
                    let fit = match child.style.flex_basis {
                        UiLength::Px(basis) => {
                            axis.limit(&child.style, basis.max(0.0), axis.of(room))
                        }
                        _ => axis.of(child.fit),
                    };
                    fit + axis.edges(child.style.margin)
                });
                lengths.sum::<f32>() + gaps(style, children)
            } else {
                children
                    .iter()
                    .map(|child| axis.of(child.fit) + axis.edges(child.style.margin))
                    .fold(0.0, f32::max)
            };
            axis.of(own).max(children) + axis.edges(style.padding)
        });
        axis.limit(style, size, axis.of(parent))
    };
    UiSize::new(fit(Axis::Horizontal, width), fit(Axis::Vertical, height))
}

/// Fits the height of `node` to its final `width`, and the font size of text
/// that shrinks. Measuring wrapped its content at the most space there could
/// be, and siblings may have left it less.
/// `parent_height` is the most height the parent's content can have.
fn fit_height(
    element: &Element,
    ui: &UiContext,
    node: &mut LayoutNode,
    width: f32,
    parent_height: f32,
) {
    if !node.wraps {
        return;
    }
    let room = UiSize::new(
        (width - node.style.padding.horizontal()).max(0.0),
        content_room(&node.style, Axis::Vertical, parent_height),
    );
    let widths = child_widths(element, node, room.width);
    for ((element, child), width) in element.children.iter().zip(&mut node.children).zip(widths) {
        fit_height(element, ui, child, width, room.height);
    }
    if let Some(min) = element.widget.min_font_size() {
        // Text that measured no wider than this fits. A limit hides how wide it
        // measured.
        let limited =
            matches!(node.style.width, UiLength::Px(_)) || node.style.max_width != UiLength::Auto;
        if !node.style.text_wrap && (limited || width < node.fit.width) {
            shrink_to_fit(element.widget.as_ref(), ui, &mut node.style, room, min);
            return;
        }
    }
    // Text as wide as it measured keeps its lines.
    if !node.children.is_empty() || width < node.fit.width {
        let widget = element.widget.as_ref();
        let parent = UiSize::new(width, parent_height);
        node.fit.height =
            fitting_size(widget, ui, &node.style, &node.children, room, parent).height;
    }
}

/// The widths [`place`] gives the children of `node` when its content is
/// `width` wide.
fn child_widths(element: &Element, node: &LayoutNode, width: f32) -> Vec<f32> {
    let children = node.children.iter();
    match element.widget.layout_kind() {
        UiLayoutKind::Row => flex_sizes(&node.style, &node.children, Axis::Horizontal, width),
        UiLayoutKind::WrappingRow => wrapping_row::child_widths(&node.style, &node.children, width),
        UiLayoutKind::Grid => {
            let grid = grid_columns(element.widget.as_ref());
            grid::child_widths(grid, &node.style, &node.children, width)
        }
        UiLayoutKind::Split => split::child_widths(split_of(element), node, width),
        UiLayoutKind::Column | UiLayoutKind::Scroll => {
            // The bar of a list may show.
            let bar_space = element.widget.scroll_area();
            let bar_space = bar_space.map_or(0.0, |area| area.bar_space(node.scroll_bar));
            let width = (width - bar_space).max(0.0);
            children
                .map(|child| cross_size(child, node.style.align_items, Axis::Horizontal, width))
                .collect()
        }
        UiLayoutKind::Leaf | UiLayoutKind::Stack | UiLayoutKind::Center => children
            .map(|child| length_in(child, Axis::Horizontal, width))
            .collect(),
    }
}

/// Gives `node` its rectangle, `size` large at `origin` within its margin, and
/// places its children in it.
fn place(
    element: &Element,
    node: &mut LayoutNode,
    origin: UiPoint,
    size: UiSize,
    state: &InteractionState,
) {
    let margin = node.style.margin;
    let min = UiPoint::new(origin.x + margin.left, origin.y + margin.top);
    node.rect = UiRect::from_min_size(min, size);
    node.content_rect = node.rect.inset(node.style.padding);
    let content = node.content_rect;
    match element.widget.layout_kind() {
        UiLayoutKind::Row => place_flex(element, node, Axis::Horizontal, state),
        UiLayoutKind::Column => place_flex(element, node, Axis::Vertical, state),
        UiLayoutKind::WrappingRow => wrapping_row::place_children(element, node, state),
        UiLayoutKind::Grid => {
            let grid = grid_columns(element.widget.as_ref());
            grid::place_children(grid, element, node, state);
        }
        UiLayoutKind::Scroll => place_scrolled(element, node, state),
        UiLayoutKind::Split => split::place_children(split_of(element), element, node, state),
        kind => {
            for (element, child) in element.children.iter().zip(&mut node.children) {
                let anchor = if kind == UiLayoutKind::Center {
                    Anchor::Center
                } else {
                    child.style.anchor
                };
                place_in(element, child, content, anchor, state);
            }
        }
    }
}

/// Places `child` at the `anchor` of `area`, moved by its offset. It is no
/// larger than the area. The layer of a HUD component already lies over the
/// whole view.
fn place_in(
    element: &Element,
    child: &mut LayoutNode,
    area: UiRect,
    anchor: Anchor,
    state: &InteractionState,
) {
    if element.theme.is_some() {
        return;
    }
    let size = size_in(child, area.size());
    let (margin, offset) = (child.style.margin, child.style.offset);
    let (free_x, free_y) = (
        area.width() - size.width - margin.horizontal(),
        area.height() - size.height - margin.vertical(),
    );
    let (x, y) = anchor.fraction();
    let origin = UiPoint::new(
        area.min.x + free_x.max(0.0) * x + offset.x,
        area.min.y + free_y.max(0.0) * y + offset.y,
    );
    place(element, child, origin, size, state);
}

/// Places the children of a row or column in the lengths they share.
fn place_flex(element: &Element, node: &mut LayoutNode, axis: Axis, state: &InteractionState) {
    let LayoutNode {
        style, children, ..
    } = node;
    let line = Line {
        axis,
        content: node.content_rect,
        scrolled: 0.0,
    };
    let space = axis.of(node.content_rect.size());
    // Most rows and columns share nothing, and need no list of the lengths.
    if keep_own_lengths(style, children, axis, space) {
        let size =
            |_, child: &LayoutNode| axis.limit(&child.style, own_length(child, axis, space), space);
        place_line(&element.children, children, style, line, size, state);
    } else {
        let sizes = flex_sizes(style, children, axis, space);
        let size = |index: usize, _: &LayoutNode| sizes[index];
        place_line(&element.children, children, style, line, size, state);
    }
}

/// Whether the children of a row or column whose content is `parent` long all
/// get their own lengths: none of them fills, and there is room for all.
fn keep_own_lengths(style: &Style, children: &[LayoutNode], axis: Axis, parent: f32) -> bool {
    let mut space = parent - gaps(style, children);
    let mut needed = 0.0;
    for child in children {
        if fills(child, axis) {
            return false;
        }
        space -= axis.edges(child.style.margin);
        needed += axis.limit(&child.style, own_length(child, axis, parent), parent);
    }
    needed <= space
}

/// Whether `child` takes a share of what the others leave in a row or column.
fn fills(child: &LayoutNode, axis: Axis) -> bool {
    axis.length(&child.style) == UiLength::Fill || child.style.flex_grow > 0.0
}

/// The length of a `child` that does not fill, before its limits and before
/// it shrinks, in a row or column whose content is `parent` long.
fn own_length(child: &LayoutNode, axis: Axis, parent: f32) -> f32 {
    resolve_length(child.style.flex_basis, parent, parent)
        .or(resolve_length(axis.length(&child.style), parent, parent))
        .unwrap_or(axis.of(child.fit))
}

/// Places the children of a scroll area at their own heights, moved up by how
/// far it is scrolled. Percentages and `Fill` are of the part in view.
fn place_scrolled(element: &Element, node: &mut LayoutNode, state: &InteractionState) {
    let Some(area) = element.widget.scroll_area() else {
        unreachable!("only a scroll area lays out by scrolling");
    };
    let view = node.content_rect;
    let heights: Vec<f32> = node
        .children
        .iter()
        .map(|child| {
            let style = &child.style;
            let space = (view.height() - style.margin.vertical()).max(0.0);
            let height = resolve_length(style.height, view.height(), space);
            Axis::Vertical.limit(style, height.unwrap_or(child.fit.height), view.height())
        })
        .collect();
    let margins: f32 = node
        .children
        .iter()
        .map(|child| child.style.margin.vertical())
        .sum();
    let id = element.id.as_ref();
    let shown = ScrollLayout::new(
        area,
        node.scroll_bar,
        view,
        heights.iter().sum::<f32>() + margins + gaps(&node.style, &node.children),
        id.and_then(|id| state.scroll_position(id)),
        id.is_some() && state.lit_scroll_bar.as_ref() == id,
    );
    let line = Line {
        axis: Axis::Vertical,
        content: shown.content_view(),
        scrolled: shown.offset,
    };
    place_line(
        &element.children,
        &mut node.children,
        &node.style,
        line,
        |index, _| heights[index],
        state,
    );
    node.scroll = Some(shown);
}

/// Where children lie one after another.
struct Line {
    axis: Axis,
    content: UiRect,
    /// How far before the start of `content` the first child lies.
    scrolled: f32,
}

/// Places `children` along `line`, as the `style` of their parent says. `size`
/// tells the length of the child with an index along it.
fn place_line(
    elements: &[Element],
    children: &mut [LayoutNode],
    style: &Style,
    line: Line,
    size: impl Fn(usize, &LayoutNode) -> f32,
    state: &InteractionState,
) {
    let Line {
        axis,
        content,
        scrolled,
    } = line;
    let cross_axis = axis.cross();
    let (main_space, cross_space) = (axis.of(content.size()), cross_axis.of(content.size()));
    let margins: f32 = children
        .iter()
        .map(|child| axis.edges(child.style.margin))
        .sum();
    let sizes = children.iter().enumerate();
    let sizes = sizes.map(|(index, child)| size(index, child));
    let used = sizes.sum::<f32>() + margins + gaps(style, children);
    let free = (main_space - used).max(0.0);
    let (start, between) = match style.justify_content {
        JustifyContent::Start => (0.0, 0.0),
        JustifyContent::Center => (free * 0.5, 0.0),
        JustifyContent::End => (free, 0.0),
        JustifyContent::SpaceBetween => {
            (0.0, free / children.len().saturating_sub(1).max(1) as f32)
        }
    };
    let mut cursor = start - scrolled;
    for (index, (element, child)) in elements.iter().zip(children).enumerate() {
        let main = size(index, child);
        let cross = cross_size(child, style.align_items, cross_axis, cross_space);
        let margin = cross_axis.edges(child.style.margin);
        let cross_free = (cross_space - cross - margin).max(0.0);
        let cross_start = match style.align_items {
            AlignItems::Start | AlignItems::Stretch => 0.0,
            AlignItems::Center => cross_free * 0.5,
            AlignItems::End => cross_free,
        };
        let offset = axis.size(cursor, cross_start);
        let origin = UiPoint::new(content.min.x + offset.width, content.min.y + offset.height);
        cursor += main + axis.edges(child.style.margin) + style.gap + between;
        place(element, child, origin, axis.size(main, cross), state);
    }
}

/// The size of `child` across a row or column, along `axis`, where the content
/// of its parent is `parent` long.
fn cross_size(child: &LayoutNode, align: AlignItems, axis: Axis, parent: f32) -> f32 {
    let style = &child.style;
    let space = (parent - axis.edges(style.margin)).max(0.0);
    let size = resolve_length(axis.length(style), parent, space);
    let size = size.unwrap_or(match align {
        AlignItems::Stretch => space,
        _ => axis.of(child.fit).min(space),
    });
    axis.limit(style, size, parent)
}

/// One child of a row or column while its length is worked out.
struct FlexItem {
    /// Its length before the children share what is left or missing.
    base: f32,
    /// Its part in what is left.
    grow: f32,
    /// Its part in what is missing.
    shrink: f32,
    size: f32,
    /// How much longer its limits make it than its part would.
    excess: f32,
    /// Whether a limit decided `size`.
    settled: bool,
}

/// The lengths along `axis` of the children of a row or column whose content
/// is `parent` long. Children that fill share what the others leave, and when
/// there is too little space the others shrink. What a child's limits keep it
/// from taking or giving goes to the rest.
fn flex_sizes(style: &Style, children: &[LayoutNode], axis: Axis, parent: f32) -> Vec<f32> {
    let mut space = parent - gaps(style, children);
    let mut needed = 0.0;
    let mut items: Vec<_> = children
        .iter()
        .map(|child| {
            let style = &child.style;
            let fills = fills(child, axis);
            let base = if fills {
                0.0
            } else {
                own_length(child, axis, parent)
            };
            space -= axis.edges(style.margin);
            needed += axis.limit(style, base, parent);
            FlexItem {
                base,
                grow: if fills { style.flex_grow.max(1.0) } else { 0.0 },
                shrink: style.flex_shrink.max(0.0) * base,
                size: 0.0,
                excess: 0.0,
                settled: false,
            }
        })
        .collect();
    let space = space.max(0.0);
    let growing = needed <= space;
    let part = |item: &FlexItem| if growing { item.grow } else { item.shrink };
    // Every round but the last settles at least one child.
    for _ in 0..=items.len() {
        let taken: f32 = items
            .iter()
            .map(|item| if item.settled { item.size } else { item.base })
            .sum();
        let left = if growing {
            (space - taken).max(0.0)
        } else {
            (space - taken).min(0.0)
        };
        let open = items.iter().filter(|item| !item.settled);
        let parts: f32 = open.map(part).sum();
        let mut excess = 0.0;
        for (item, child) in items.iter_mut().zip(children) {
            if item.settled {
                continue;
            }
            let share = if parts > 0.0 {
                left * part(item) / parts
            } else {
                0.0
            };
            let wanted = item.base + share;
            item.size = axis.limit(&child.style, wanted.max(0.0), parent);
            item.excess = item.size - wanted;
            excess += item.excess;
        }
        if excess.abs() <= SHARE_EPSILON {
            break;
        }
        for item in items.iter_mut().filter(|item| !item.settled) {
            item.settled = item.excess * excess > 0.0;
        }
    }
    items.into_iter().map(|item| item.size).collect()
}

/// The size of `node`, without its margin, in a parent with `parent` for its
/// content.
fn size_in(node: &LayoutNode, parent: UiSize) -> UiSize {
    UiSize::new(
        length_in(node, Axis::Horizontal, parent.width),
        length_in(node, Axis::Vertical, parent.height),
    )
}

/// The size of `node` along `axis`, as in [`size_in`].
fn length_in(node: &LayoutNode, axis: Axis, parent: f32) -> f32 {
    let style = &node.style;
    let space = (parent - axis.edges(style.margin)).max(0.0);
    let size = resolve_length(axis.length(style), parent, space);
    axis.limit(style, size.unwrap_or(axis.of(node.fit)), parent)
        .min(space)
}

/// The direction a widget puts its children after one another in, if it does.
fn main_axis(kind: UiLayoutKind) -> Option<Axis> {
    match kind {
        UiLayoutKind::Row => Some(Axis::Horizontal),
        UiLayoutKind::Column | UiLayoutKind::Scroll => Some(Axis::Vertical),
        UiLayoutKind::Leaf
        | UiLayoutKind::Stack
        | UiLayoutKind::Center
        | UiLayoutKind::WrappingRow
        | UiLayoutKind::Grid
        | UiLayoutKind::Split => None,
    }
}

/// Whether the number of lines `widget` puts its children in depends on its width.
fn wraps_children(widget: &dyn UiWidget) -> bool {
    match widget.layout_kind() {
        UiLayoutKind::WrappingRow => true,
        UiLayoutKind::Grid => matches!(grid_columns(widget), GridColumns::AtLeast(_)),
        _ => false,
    }
}

fn grid_columns(widget: &dyn UiWidget) -> &GridColumns {
    let Some(columns) = widget.grid_columns() else {
        unreachable!("only a grid lays out in columns");
    };
    columns
}

fn split_of(element: &Element) -> &SplitWidget {
    let Some(split) = element.widget.split() else {
        unreachable!("only a split lays out in panes");
    };
    split
}

/// The space `style` keeps between `children`, in all.
fn gaps(style: &Style, children: &[LayoutNode]) -> f32 {
    style.gap * children.len().saturating_sub(1) as f32
}

#[derive(Clone, Copy, PartialEq)]
enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    fn cross(self) -> Self {
        match self {
            Self::Horizontal => Self::Vertical,
            Self::Vertical => Self::Horizontal,
        }
    }

    fn of(self, size: UiSize) -> f32 {
        match self {
            Self::Horizontal => size.width,
            Self::Vertical => size.height,
        }
    }

    /// The size `main` long along this axis and `cross` along the other.
    fn size(self, main: f32, cross: f32) -> UiSize {
        match self {
            Self::Horizontal => UiSize::new(main, cross),
            Self::Vertical => UiSize::new(cross, main),
        }
    }

    fn edges(self, edges: EdgeInsets) -> f32 {
        match self {
            Self::Horizontal => edges.horizontal(),
            Self::Vertical => edges.vertical(),
        }
    }

    fn length(self, style: &Style) -> UiLength {
        match self {
            Self::Horizontal => style.width,
            Self::Vertical => style.height,
        }
    }

    /// `size` within the minimum and maximum of `style`, whose percentages are
    /// of `parent`. The maximum wins over the minimum.
    fn limit(self, style: &Style, size: f32, parent: f32) -> f32 {
        let (min, max) = match self {
            Self::Horizontal => (style.min_width, style.max_width),
            Self::Vertical => (style.min_height, style.max_height),
        };
        let min = resolve_length(min, parent, parent).unwrap_or(0.0);
        let max = resolve_length(max, parent, parent).unwrap_or(f32::INFINITY);
        size.max(min).min(max)
    }
}

/// `length` in points: a percentage of `parent`, and `Fill` all of `space`.
fn resolve_length(length: UiLength, parent: f32, space: f32) -> Option<f32> {
    match length {
        UiLength::Auto => None,
        UiLength::Px(value) => Some(value.max(0.0)),
        UiLength::Percent(value) => Some(parent * value.clamp(0.0, 1.0)),
        UiLength::Fill => Some(space),
    }
}

/// The style of `element` in the state it is in. Its own styles go over the
/// theme's, and its hover, focus and pressed styles over both. A transition may
/// still be on its way to this style.
pub fn resolve_style(element: &Element, theme: &Theme, state: &InteractionState) -> Style {
    let mut style = theme.base_style(element.kind);
    element.style.apply_to(&mut style);
    let look = element.look_in(theme);
    if let Some(look) = look {
        if element.style.transition.is_none() {
            style.transition = look.transition;
        }
        let (colors, border) = if element.disabled {
            (look.disabled, theme.borders.thin)
        } else if element.selected {
            (look.selected, theme.borders.thick)
        } else {
            (look.resting, theme.borders.thin)
        };
        put_on(&mut style, element, colors, border);
    }
    let id = element.id.as_ref().filter(|_| !element.disabled);
    if let Some(id) = id {
        // A selected element keeps its look until it is pressed.
        let state_look = look.filter(|_| !element.selected);
        let thin = theme.borders.thin;
        let is_option = element.kind == WidgetKind::Option;
        if is_option && element.selected && state.marks_option(id) {
            if let Some(look) = look {
                let colors = look.selected_and_marked(theme.colors.primary.color);
                put_on(&mut style, element, colors, thin);
            }
        }
        let hovered = if is_option {
            // The arrows mark an option too, and there is only one mark.
            state.marks_option(id)
        } else {
            state.hovered.contains(id)
        };
        // The item of an open submenu stays marked.
        if hovered || state.opened_submenu(element) {
            if let Some(look) = state_look {
                put_on(&mut style, element, look.hovered, thin);
            }
            if let Some(hover_style) = &element.hover_style {
                hover_style.apply_to(&mut style);
            }
        }
        if state.focus_visible && state.focused.as_ref() == Some(id) {
            if let Some(focus_style) = &element.focus_style {
                focus_style.apply_to(&mut style);
            } else if let Some(look) = state_look {
                put_on(&mut style, element, look.focused, thin);
            }
        }
        if state.pressed.as_ref() == Some(id) {
            if let Some(look) = look {
                put_on(&mut style, element, look.pressed, thin);
            }
            if let Some(pressed_style) = &element.pressed_style {
                pressed_style.apply_to(&mut style);
            }
        }
    }
    style.opacity = style.opacity.clamp(0.0, 1.0);
    style
}

/// Colors `style` as `colors` says, but for what `element` sets itself.
fn put_on(style: &mut Style, element: &Element, colors: StateLook, border_width: f32) {
    let own = &element.style;
    if own.background.is_none() {
        style.background = colors.background;
    }
    if own.text_color.is_none() {
        style.text_color = colors.text;
    }
    if own.border.is_none() {
        style.border = Border::solid(colors.border, border_width);
    }
}

/// Returns the deepest interactive path under `point`, a point of the view, front-most children
/// first.
pub fn hit_test_path(root: &LayoutNode, point: super::geometry::UiPoint) -> Option<Vec<ElementId>> {
    hit_test_path_clipped(root, point, None)
}

fn hit_test_path_clipped(
    root: &LayoutNode,
    point: super::geometry::UiPoint,
    clip: Option<UiRect>,
) -> Option<Vec<ElementId>> {
    let clip = clip_under(root, point, clip)?;
    let interactive = root.style.pointer_events == PointerEvents::Auto;
    let bar = root.scroll.as_ref().and_then(ScrollLayout::track);
    if interactive && bar.is_some_and(|bar| root.in_view(bar).contains(point)) {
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

/// Whether a click at the center of `node` reaches it or an element inside
/// it, so an element that is clipped away, empty or covered by another, such
/// as one under a modal dialog, does not take clicks.
pub(super) fn takes_clicks(root: &LayoutNode, node: &LayoutNode) -> bool {
    let Some(id) = &node.id else {
        return false;
    };
    let center = node.in_view(node.rect).center();
    node.could_take_clicks() && hit_test_path(root, center).is_some_and(|path| path.contains(id))
}

/// Returns every element under `point`, a point of the view, for hover styling and hover response state.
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
    let Some(clip) = clip_under(node, point, clip) else {
        return;
    };
    if let Some(id) = &node.id {
        ids.push(id.clone());
    }
    for child in &node.children {
        collect_hover_hits(child, point, clip, ids);
    }
}

/// What clips the children of `node`, which itself is clipped to `clip`. `None` when `point` is
/// outside the node or clipped away.
fn clip_under(node: &LayoutNode, point: UiPoint, clip: Option<UiRect>) -> Option<Option<UiRect>> {
    let shows = |clip: Option<UiRect>| clip.is_none_or(|clip| clip.contains(point));
    if !node.in_view(node.rect).contains(point) || !shows(clip) {
        return None;
    }
    if !node.style.clip {
        return Some(clip);
    }
    let content = node.in_view(node.content_rect);
    let clip = Some(match clip {
        Some(clip) => intersect_rects(clip, content)?,
        None => content,
    });
    shows(clip).then_some(clip)
}

pub(super) fn intersect_rects(a: UiRect, b: UiRect) -> Option<UiRect> {
    let min = UiPoint::new(a.min.x.max(b.min.x), a.min.y.max(b.min.y));
    let max = UiPoint::new(a.max.x.min(b.max.x), a.max.y.min(b.max.y));
    (min.x <= max.x && min.y <= max.y).then_some(UiRect { min, max })
}

#[cfg(test)]
mod tests;
