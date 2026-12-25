//! The dock on the screen: its tabs, the lines between its groups, and what the user
//! does to them. A panel of the UI library is an element of its group. The host draws
//! an egui panel over the space that [`body_rect`] gives.

use calyx_engine::ui::{
    column, container, row, DragPhase, EdgeInsets, Element, ElementId, HudDrag, Split, Theme,
    UiCursor, UiFrame, UiLength, UiPoint, UiRect, UiSize,
};

use super::layouts::Layouts;
use super::{Direction, Dock, DockNode, Path, Place, Side, GROUP_SHARE, WINDOW_SHARE};
use crate::panel::PanelId;
use crate::ui::theme::{egui_color, tab, tab_strip};
use crate::ui::{element_rect, to_egui_rect};

const DOCK: &str = "dock";
/// The kind of value a dragged tab carries, which is the name of its panel.
const PANEL: &str = "panel";
/// The thickness of the line between two groups, and of the part of it that takes the
/// pointer.
const LINE: f32 = 1.0;
const GRIP: f32 = 7.0;
/// The thickness of a line that the pointer is on.
const LIT_LINE: f32 = 3.0;
/// The outer share of a group that splits it.
const GROUP_EDGE: f32 = 0.25;
/// How near the edge of the dock a drop splits all of it.
const WINDOW_EDGE: f32 = 12.0;
/// The same at the top, where the tabs are near the edge.
const WINDOW_TOP: f32 = 6.0;
/// The mark between two tabs: its width, and how much shorter than the strip it is.
const TAB_MARK: f32 = 3.0;
const TAB_MARK_INSET: f32 = 5.0;
/// How far the mark of a new place is inside it.
const MARK_INSET: f32 = 4.0;
/// How strong the fill of the mark is, which lets the panel under it show.
const MARK_FILL: f32 = 0.25;
const MARK_SHADE: f32 = 0.5;
/// The least length of a panel in either direction.
const LEAST: f32 = 140.0;

/// What a panel of the UI library gives the dock while its tab is active.
pub(crate) struct PanelElements {
    pub content: Element,
    /// The buttons at the right end of its tab strip.
    pub tools: Vec<Element>,
}

/// What shows over the panels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mark {
    /// A line between two tabs, or between two groups.
    Line(UiRect),
    /// The space the panel gets.
    Space(UiRect),
}

impl Mark {
    /// Paints the mark, which the host does after the panels, so that it lies over them.
    pub(crate) fn paint(&self, painter: &egui::Painter, theme: &Theme) {
        let accent = theme.colors.primary.color;
        match *self {
            Self::Line(rect) => {
                painter.rect_filled(to_egui_rect(rect), 0.5 * TAB_MARK, egui_color(accent));
            }
            Self::Space(rect) => {
                // Darker than the scene, on which the accent alone hardly shows.
                let shade = egui_color(theme.colors.surface.color).gamma_multiply(MARK_SHADE);
                painter.rect_filled(to_egui_rect(rect), theme.corners.sm, shade);
                painter.rect(
                    to_egui_rect(rect),
                    theme.corners.sm,
                    egui_color(accent).gamma_multiply(MARK_FILL),
                    egui::Stroke::new(theme.borders.thick, egui_color(accent)),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
}

fn path_id(kind: &str, path: &Path) -> String {
    let steps: Vec<_> = path.iter().map(usize::to_string).collect();
    format!("{DOCK}/{kind}/{}", steps.join("."))
}

fn panel_id(kind: &str, panel: PanelId) -> String {
    format!("{DOCK}/{kind}/{panel:?}")
}

/// The dock's elements. `content` gives those of a panel, or `None` for one that egui
/// draws.
pub(crate) fn build(
    theme: &Theme,
    dock: &Dock,
    mut content: impl FnMut(PanelId) -> Option<PanelElements>,
) -> Element {
    let mut builder = Builder {
        theme,
        can_close: dock.panels().len() > 1,
        content: &mut content,
    };
    let root = builder.node(dock.root(), &mut Path::new());
    container()
        .id(DOCK)
        .tab_stop(false)
        .width(UiLength::Fill)
        .height(UiLength::Fill)
        .child(root)
}

struct Builder<'a> {
    theme: &'a Theme,
    can_close: bool,
    content: &'a mut dyn FnMut(PanelId) -> Option<PanelElements>,
}

impl Builder<'_> {
    fn node(&mut self, node: &DockNode, path: &mut Path) -> Element {
        match node {
            DockNode::Tabs { panels, active } => self.group(panels, *active, path),
            DockNode::Split {
                direction,
                children,
                shares,
            } => {
                let id = path_id("split", path);
                let mut split = match direction {
                    Direction::Row => Split::row(id),
                    Direction::Column => Split::column(id),
                };
                let last = children.len() - 1;
                for (index, (child, share)) in children.iter().zip(shares).enumerate() {
                    path.push(index);
                    let content = self.node(child, path);
                    path.pop();
                    let content = content.margin(under_grips(*direction, index > 0, index < last));
                    split = split.pane(*share, least_length(child, *direction), content);
                }
                split.build().gap(GRIP)
            }
        }
    }

    fn group(&mut self, panels: &[PanelId], active: PanelId, path: &Path) -> Element {
        let theme = self.theme;
        let tabs = panels.iter().map(|&panel| {
            let close = self.can_close.then(|| panel_id("close", panel));
            tab(theme, panel.name(), panel == active, close)
                .id(panel_id("tab", panel))
                .cursor(UiCursor::Hand)
                .draggable(PANEL, format!("{panel:?}"))
        });
        let tabs = row()
            .width(UiLength::Fill)
            .flex_basis(UiLength::Px(0.0))
            .clip(true)
            .children(tabs);
        let (content, tools) = match (self.content)(active) {
            Some(PanelElements { content, tools }) => (Some(content), tools),
            None => (None, Vec::new()),
        };
        // The tabs alone get narrower when there is too little room.
        let tools = (!tools.is_empty()).then(|| row().flex_shrink(0.0).children(tools));
        let strip = tab_strip(theme)
            .id(path_id("strip", path))
            .tab_stop(false)
            .accept_drops([PANEL])
            .clip(true)
            .child(tabs)
            .children(tools);
        // Egui paints the background of its own panels.
        let body = container()
            .id(panel_id("body", active))
            .tab_stop(false)
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .clip(true);
        let body = match content {
            Some(content) => body.background(theme.colors.surface.color).child(content),
            None => body,
        };
        column()
            .id(path_id("group", path))
            .tab_stop(false)
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .accept_drops([PANEL])
            .children([strip, body])
    }
}

/// The margins that let two panes reach under the line between them, so that only
/// [`LINE`] of it shows.
fn under_grips(direction: Direction, has_before: bool, has_after: bool) -> EdgeInsets {
    let reach = |has_line: bool| {
        if has_line {
            -0.5 * (GRIP - LINE)
        } else {
            0.0
        }
    };
    let (before, after) = (reach(has_before), reach(has_after));
    match direction {
        Direction::Row => EdgeInsets {
            left: before,
            right: after,
            ..EdgeInsets::ZERO
        },
        Direction::Column => EdgeInsets {
            top: before,
            bottom: after,
            ..EdgeInsets::ZERO
        },
    }
}

/// The least length of `node` in `direction`.
fn least_length(node: &DockNode, direction: Direction) -> f32 {
    match node {
        DockNode::Tabs { panels, .. } => {
            let least = panels.iter().map(|panel| match (panel, direction) {
                (PanelId::SceneHierarchy, Direction::Row) => 180.0,
                (PanelId::Inspector, Direction::Row) => 276.0,
                _ => LEAST,
            });
            least.fold(0.0, f32::max)
        }
        DockNode::Split {
            direction: along,
            children,
            ..
        } => {
            let children = children.iter().map(|child| least_length(child, direction));
            if *along == direction {
                let lines = (children.len() - 1) as f32;
                children.sum::<f32>() + lines * GRIP
            } else {
                children.fold(0.0, f32::max)
            }
        }
    }
}

fn rect_of(frame: &UiFrame, id: String) -> Option<UiRect> {
    // The editor's theme has one point to a unit.
    frame.layout.find(&ElementId::new(id)).map(|node| node.rect)
}

/// Where the content of `panel` is, while it shows.
pub(crate) fn body_rect(frame: &UiFrame, panel: PanelId) -> Option<egui::Rect> {
    element_rect(frame, &panel_id("body", panel))
}

/// The lines of the dock that the user can drag, which lie partly over the panels.
pub(crate) fn grips(frame: &UiFrame, dock: &Dock) -> Vec<UiRect> {
    lines(frame, dock)
        .into_iter()
        .map(|(_, rect)| rect)
        .collect()
}

/// The ids and places of the lines between the groups.
fn lines(frame: &UiFrame, dock: &Dock) -> Vec<(String, UiRect)> {
    let mut found = Vec::new();
    for_each_split(dock.root(), &mut Path::new(), &mut |path, count| {
        let split = path_id("split", path);
        let ids = (1..count).map(|line| format!("{split}-line-{}", line - 1));
        found.extend(ids.filter_map(|id| Some((id.clone(), rect_of(frame, id)?))));
    });
    found
}

/// The line that the pointer is on or drags, which egui's panels would cover otherwise.
fn lit_line(frame: &UiFrame, dock: &Dock) -> Option<Mark> {
    let mut lines = lines(frame, dock).into_iter();
    let (_, rect) = lines.find(|(id, _)| {
        let line = frame.response(id.as_str());
        line.hovered || line.pressed
    })?;
    let mut lit = rect;
    if rect.height() > rect.width() {
        lit.min.x += ((rect.width() - LIT_LINE) * 0.5).floor();
        lit.max.x = lit.min.x + LIT_LINE;
    } else {
        lit.min.y += ((rect.height() - LIT_LINE) * 0.5).floor();
        lit.max.y = lit.min.y + LIT_LINE;
    }
    Some(Mark::Line(lit))
}

fn for_each_split(node: &DockNode, path: &mut Path, act: &mut impl FnMut(&Path, usize)) {
    let DockNode::Split { children, .. } = node else {
        return;
    };
    act(path, children.len());
    for (index, child) in children.iter().enumerate() {
        path.push(index);
        for_each_split(child, path, act);
        path.pop();
    }
}

/// Carries out what the user did to the dock in `frame`. Returns what to mark over the
/// panels: where the tab they drag would go, or the line they point at.
pub(crate) fn update(frame: &UiFrame, layouts: &mut Layouts) -> Option<Mark> {
    for panel in layouts.dock().panels() {
        if frame.clicked(panel_id("close", panel)) {
            layouts.close(panel);
        } else if frame.clicked(panel_id("tab", panel)) {
            layouts.show(panel);
        }
    }
    let mut resized = Vec::new();
    for_each_split(layouts.dock().root(), &mut Path::new(), &mut |path, _| {
        if let Some(shares) = frame.split(path_id("split", path)) {
            resized.push((path.clone(), shares.to_vec()));
        }
    });
    for (path, shares) in resized {
        layouts.resize(&path, &shares);
    }

    let Some(drag) = &frame.drag else {
        return lit_line(frame, layouts.dock());
    };
    let panel = PanelId::from_key(&drag.value.value).filter(|_| drag.value.kind == PANEL)?;
    let (place, mark) = drop_place(frame, layouts.dock(), drag, panel)?;
    match drag.phase {
        DragPhase::Moving => {
            let changes = layouts.dock().with_panel_at(panel, &place) != *layouts.dock();
            changes.then_some(mark)
        }
        DragPhase::Dropped => {
            layouts.move_panel(panel, &place);
            None
        }
        DragPhase::Cancelled => None,
    }
}

/// Where the user would drop `panel`, and the mark that shows it.
fn drop_place(
    frame: &UiFrame,
    dock: &Dock,
    drag: &HudDrag,
    panel: PanelId,
) -> Option<(Place, Mark)> {
    let target = drag.target.as_ref()?;
    let rect = frame.layout.find(&target.id)?.rect;
    let pointer = UiPoint::new(
        rect.min.x + target.at.x * rect.width(),
        rect.min.y + target.at.y * rect.height(),
    );
    let whole = rect_of(frame, DOCK.to_owned())?;
    if let Some(side) = window_side(dock, whole, pointer) {
        return Some((
            Place::Edge(side),
            Mark::Space(side_part(whole, side, WINDOW_SHARE)),
        ));
    }
    let (group, panels) = groups(dock).into_iter().find(|(path, _)| {
        let id = target.id.as_str();
        id == path_id("group", path) || id == path_id("strip", path)
    })?;
    if target.id.as_str() == path_id("strip", &group) {
        let others = panels.iter().filter(|other| **other != panel);
        let tabs = others.filter_map(|other| rect_of(frame, panel_id("tab", *other)));
        let before: Vec<_> = tabs.filter(|tab| tab.center().x < pointer.x).collect();
        let left = before
            .last()
            .map_or(rect.min.x + MARK_INSET, |tab| tab.max.x);
        let mark = UiRect::from_min_size(
            UiPoint::new(left - 1.0, rect.min.y + TAB_MARK_INSET),
            UiSize::new(TAB_MARK, rect.height() - 2.0 * TAB_MARK_INSET),
        );
        let index = before.len();
        return Some((Place::Tab { group, index }, Mark::Line(mark)));
    }
    let (at, side) = nearest_side(target.at);
    if at < GROUP_EDGE {
        let mark = Mark::Space(side_part(rect, side, GROUP_SHARE));
        return Some((Place::Beside { group, side }, mark));
    }
    let index = panels.len();
    let mark = Mark::Space(rect.inset(EdgeInsets::all(MARK_INSET)));
    Some((Place::Tab { group, index }, mark))
}

fn groups(dock: &Dock) -> Vec<(Path, Vec<PanelId>)> {
    fn add(node: &DockNode, path: &mut Path, found: &mut Vec<(Path, Vec<PanelId>)>) {
        match node {
            DockNode::Tabs { panels, .. } => found.push((path.clone(), panels.clone())),
            DockNode::Split { children, .. } => {
                for (index, child) in children.iter().enumerate() {
                    path.push(index);
                    add(child, path, found);
                    path.pop();
                }
            }
        }
    }
    let mut found = Vec::new();
    add(dock.root(), &mut Path::new(), &mut found);
    found
}

/// The side of `whole` that `pointer` is at. A dock with one group has only that
/// group's edges.
fn window_side(dock: &Dock, whole: UiRect, pointer: UiPoint) -> Option<Side> {
    if matches!(dock.root(), DockNode::Tabs { .. }) {
        return None;
    }
    let sides = [
        (pointer.x - whole.min.x, WINDOW_EDGE, Side::Left),
        (whole.max.x - pointer.x, WINDOW_EDGE, Side::Right),
        (whole.max.y - pointer.y, WINDOW_EDGE, Side::Bottom),
        (pointer.y - whole.min.y, WINDOW_TOP, Side::Top),
    ];
    let mut near = sides.into_iter().filter(|(at, edge, _)| at < edge);
    near.next().map(|(_, _, side)| side)
}

/// The side of a group that `at` is nearest to, and how far it is, as shares of the
/// group.
fn nearest_side(at: UiPoint) -> (f32, Side) {
    let sides = [
        (at.x, Side::Left),
        (1.0 - at.x, Side::Right),
        (at.y, Side::Top),
        (1.0 - at.y, Side::Bottom),
    ];
    let nearest = |near: (f32, Side), side: (f32, Side)| if side.0 < near.0 { side } else { near };
    sides.into_iter().fold((f32::INFINITY, Side::Left), nearest)
}

/// The part of `rect` that a new group with `share` of it gets at `side`, and a
/// little less.
fn side_part(rect: UiRect, side: Side, share: f32) -> UiRect {
    let (width, height) = (rect.width() * share, rect.height() * share);
    let mut part = rect;
    match side {
        Side::Left => part.max.x = rect.min.x + width,
        Side::Right => part.min.x = rect.max.x - width,
        Side::Top => part.max.y = rect.min.y + height,
        Side::Bottom => part.min.y = rect.max.y - height,
    }
    part.inset(EdgeInsets::all(MARK_INSET))
}

#[cfg(test)]
mod tests;
