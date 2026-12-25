//! The dock: how the editor's panels share its window.
//!
//! [`Dock`] is a tree of splits with groups of tabs at its ends, and the changes a
//! user can make to it. It knows nothing of how it is drawn. `view.rs` draws it,
//! `layouts.rs` keeps the one in use and those the user saved, and `menu.rs` is the
//! menu to pick one.

use serde::{Deserialize, Serialize};

use crate::panel::PanelId;

pub(crate) mod layouts;
pub(crate) mod menu;
pub(crate) mod view;

/// The share a panel gets of the whole dock when it is dropped at the dock's edge.
pub(crate) const WINDOW_SHARE: f32 = 0.22;
/// The share it gets of a group when it is dropped at the edge of that group.
pub(crate) const GROUP_SHARE: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Direction {
    /// Side by side.
    Row,
    /// Under each other.
    Column,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    #[cfg(test)]
    const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Top, Self::Bottom];

    fn direction(self) -> Direction {
        match self {
            Self::Left | Self::Right => Direction::Row,
            Self::Top | Self::Bottom => Direction::Column,
        }
    }

    fn is_first(self) -> bool {
        matches!(self, Self::Left | Self::Top)
    }
}

/// Where a node is in the tree: the index of a child at each split on the way down.
pub(crate) type Path = Vec<usize>;

/// Where a panel goes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Place {
    /// A tab of the group at `group`, before the one at `index`. The index counts the
    /// tabs without the panel that moves.
    Tab { group: Path, index: usize },
    /// A new group at a side of the group at `group`.
    Beside { group: Path, side: Side },
    /// A new group along a whole side of the dock.
    Edge(Side),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) enum DockNode {
    Split {
        direction: Direction,
        children: Vec<DockNode>,
        /// How much of the space each child has. They add up to 1.
        shares: Vec<f32>,
    },
    Tabs {
        panels: Vec<PanelId>,
        /// The one that shows.
        active: PanelId,
    },
}

impl DockNode {
    fn tabs(panels: &[PanelId]) -> Self {
        Self::Tabs {
            panels: panels.to_vec(),
            active: panels[0],
        }
    }

    fn split<const N: usize>(direction: Direction, parts: [(f32, DockNode); N]) -> Self {
        let (shares, children) = parts.into_iter().unzip();
        Self::Split {
            direction,
            children,
            shares,
        }
    }

    fn at(&self, path: &[usize]) -> Option<&Self> {
        let Some((first, rest)) = path.split_first() else {
            return Some(self);
        };
        match self {
            Self::Split { children, .. } => children.get(*first)?.at(rest),
            Self::Tabs { .. } => None,
        }
    }

    fn at_mut(&mut self, path: &[usize]) -> Option<&mut Self> {
        let Some((first, rest)) = path.split_first() else {
            return Some(self);
        };
        match self {
            Self::Split { children, .. } => children.get_mut(*first)?.at_mut(rest),
            Self::Tabs { .. } => None,
        }
    }

    /// The path of the group that has `panel`.
    fn find(&self, panel: PanelId) -> Option<Path> {
        match self {
            Self::Tabs { panels, .. } => panels.contains(&panel).then(Path::new),
            Self::Split { children, .. } => {
                let mut children = children.iter().enumerate();
                children.find_map(|(index, child)| {
                    let mut path = child.find(panel)?;
                    path.insert(0, index);
                    Some(path)
                })
            }
        }
    }

    fn add_panels(&self, found: &mut Vec<PanelId>) {
        match self {
            Self::Tabs { panels, .. } => found.extend(panels),
            Self::Split { children, .. } => {
                for child in children {
                    child.add_panels(found);
                }
            }
        }
    }

    /// Takes `panel` out of its group, which can leave the group empty. The tab after
    /// an active one shows next, or the one before the last.
    fn take(&mut self, panel: PanelId) {
        let path = self.find(panel);
        let group = path.and_then(|path| self.at_mut(&path));
        let Some(Self::Tabs { panels, active }) = group else {
            return;
        };
        let Some(index) = panels.iter().position(|other| *other == panel) else {
            return;
        };
        panels.remove(index);
        if *active == panel {
            let next = panels.get(index).or(panels.last());
            *active = next.copied().unwrap_or(panel);
        }
    }

    /// The node without its empty groups, with no split in a split of the same
    /// direction and none with a single child. `None` when nothing is left.
    fn tidied(self) -> Option<Self> {
        let Self::Split {
            direction,
            children,
            shares,
        } = self
        else {
            return match &self {
                Self::Tabs { panels, .. } if panels.is_empty() => None,
                _ => Some(self),
            };
        };
        let mut kept = Vec::new();
        let mut kept_shares = Vec::new();
        for (child, share) in children.into_iter().zip(shares) {
            match child.tidied() {
                None => {}
                Some(Self::Split {
                    direction: inner,
                    children,
                    shares,
                }) if inner == direction => {
                    kept.extend(children);
                    kept_shares.extend(shares.into_iter().map(|inner| inner * share));
                }
                Some(child) => {
                    kept.push(child);
                    kept_shares.push(share);
                }
            }
        }
        if kept.len() < 2 {
            return kept.pop();
        }
        let whole: f32 = kept_shares.iter().sum();
        Some(Self::Split {
            direction,
            children: kept,
            shares: kept_shares.iter().map(|share| share / whole).collect(),
        })
    }
}

/// The panels of the editor in splits and groups of tabs.
///
/// Each panel is in it at most once and at least one panel is. No group is empty, a
/// split has two children or more, and none of them splits in its direction.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(into = "DockNode", try_from = "SavedNode")]
pub(crate) struct Dock {
    root: DockNode,
}

impl From<Dock> for DockNode {
    fn from(dock: Dock) -> Self {
        dock.root
    }
}

impl Dock {
    /// The dock with `root` after it is tidied, if that has a panel. No panel is in
    /// `root` twice.
    fn new(root: DockNode) -> Option<Self> {
        root.tidied().map(|root| Self { root })
    }

    pub(crate) fn root(&self) -> &DockNode {
        &self.root
    }

    /// The open panels, from the first group to the last.
    pub(crate) fn panels(&self) -> Vec<PanelId> {
        let mut found = Vec::new();
        self.root.add_panels(&mut found);
        found
    }

    /// The panels in front in their groups.
    pub(crate) fn shown(&self) -> Vec<PanelId> {
        fn add(node: &DockNode, found: &mut Vec<PanelId>) {
            match node {
                DockNode::Tabs { active, .. } => found.push(*active),
                DockNode::Split { children, .. } => {
                    for child in children {
                        add(child, found);
                    }
                }
            }
        }
        let mut found = Vec::new();
        add(&self.root, &mut found);
        found
    }

    pub(crate) fn contains(&self, panel: PanelId) -> bool {
        self.root.find(panel).is_some()
    }

    /// The dock with `panel` at `place`, where it shows. A panel that is not open yet
    /// opens there. The dock stays the same when the panel is there already, or when the
    /// place is not in the dock.
    pub(crate) fn with_panel_at(&self, panel: PanelId, place: &Place) -> Self {
        let mut root = self.root.clone();
        let changed = match place {
            Place::Tab { group, index } => insert_tab(&mut root, panel, group, *index),
            Place::Beside { group, side } => {
                insert_group(&mut root, panel, group, *side, GROUP_SHARE)
            }
            Place::Edge(side) => insert_group(&mut root, panel, &[], *side, WINDOW_SHARE),
        };
        let moved = changed.and_then(|()| Self::new(root));
        moved.unwrap_or_else(|| self.clone())
    }

    /// Closes `panel`, unless it is the last one.
    pub(crate) fn close(&mut self, panel: PanelId) {
        let mut root = self.root.clone();
        root.take(panel);
        if let Some(closed) = Self::new(root) {
            *self = closed;
        }
    }

    /// Brings `panel` to the front of its group. One that is not open opens beside the
    /// panels it is with in the default layout, or else in the first group.
    pub(crate) fn show(&mut self, panel: PanelId) {
        if let Some(DockNode::Tabs { active, .. }) = self
            .root
            .find(panel)
            .and_then(|path| self.root.at_mut(&path))
        {
            *active = panel;
            return;
        }
        let neighbours = Self::default_neighbours(panel);
        let with_them = neighbours.iter().find_map(|other| self.root.find(*other));
        let group = with_them.unwrap_or_else(|| self.first_group());
        let index = usize::MAX;
        *self = self.with_panel_at(panel, &Place::Tab { group, index });
    }

    /// The other panels in the group of `panel` in the default layout.
    fn default_neighbours(panel: PanelId) -> Vec<PanelId> {
        let layout = Self::default_layout();
        let path = layout.root.find(panel).unwrap_or_default();
        match layout.root.at(&path) {
            Some(DockNode::Tabs { panels, .. }) => panels.clone(),
            _ => Vec::new(),
        }
    }

    fn first_group(&self) -> Path {
        let first = self.panels()[0];
        self.root.find(first).unwrap_or_default()
    }

    /// Gives the children of the split at `path` these shares.
    pub(crate) fn set_shares(&mut self, path: &[usize], new: &[f32]) {
        if let Some(DockNode::Split { shares, .. }) = self.root.at_mut(path) {
            if shares.len() == new.len() {
                shares.copy_from_slice(new);
            }
        }
    }

    /// The objects, the scene and the inspector in three columns, with the assets under
    /// the scene.
    pub(crate) fn default_layout() -> Self {
        use DockNode as Node;
        use PanelId::*;
        let middle = Node::split(
            Direction::Column,
            [
                (0.7, Node::tabs(&[Viewport, Game, Animator])),
                (0.3, Node::tabs(&[ContentBrowser, Terminal, Profiler])),
            ],
        );
        let root = Node::split(
            Direction::Row,
            [
                (0.17, Node::tabs(&[SceneHierarchy])),
                (0.62, middle),
                (0.21, Node::tabs(&[Inspector])),
            ],
        );
        Self { root }
    }

    /// Nearly all of the window for the scene.
    pub(crate) fn large_scene() -> Self {
        use DockNode as Node;
        use PanelId::*;
        let scene = [Viewport, Game, Animator, ContentBrowser, Terminal, Profiler];
        let side = Node::split(
            Direction::Column,
            [
                (0.4, Node::tabs(&[SceneHierarchy])),
                (0.6, Node::tabs(&[Inspector])),
            ],
        );
        let root = Node::split(Direction::Row, [(0.77, Node::tabs(&scene)), (0.23, side)]);
        Self { root }
    }

    /// The scene and the game side by side, with the animator under them.
    pub(crate) fn animation() -> Self {
        use DockNode as Node;
        use PanelId::*;
        let views = Node::split(
            Direction::Row,
            [(0.5, Node::tabs(&[Viewport])), (0.5, Node::tabs(&[Game]))],
        );
        let tools = Node::split(
            Direction::Row,
            [
                (0.55, Node::tabs(&[Animator])),
                (0.45, Node::tabs(&[ContentBrowser, Terminal, Profiler])),
            ],
        );
        let root = Node::split(
            Direction::Row,
            [
                (
                    0.78,
                    Node::split(Direction::Column, [(0.5, views), (0.5, tools)]),
                ),
                (0.22, Node::tabs(&[Inspector, SceneHierarchy])),
            ],
        );
        Self { root }
    }
}

/// Moves `panel` into the group at `path`. `None` when there is no such group.
fn insert_tab(root: &mut DockNode, panel: PanelId, path: &[usize], index: usize) -> Option<()> {
    if !matches!(root.at(path)?, DockNode::Tabs { .. }) {
        return None;
    }
    // Taking the panel leaves an empty group in the tree, so the path stays right.
    root.take(panel);
    let DockNode::Tabs { panels, active } = root.at_mut(path)? else {
        return None;
    };
    panels.insert(index.min(panels.len()), panel);
    *active = panel;
    Some(())
}

/// Moves `panel` into a new group beside the node at `path`, with `share` of its space.
/// `None` when there is no such node or it has no other panel.
fn insert_group(
    root: &mut DockNode,
    panel: PanelId,
    path: &[usize],
    side: Side,
    share: f32,
) -> Option<()> {
    if matches!(root.at(path)?, DockNode::Tabs { panels, .. } if panels[..] == [panel]) {
        return None;
    }
    root.take(panel);
    let node = root.at_mut(path)?;
    let group = DockNode::tabs(&[panel]);
    let old = std::mem::replace(node, group.clone());
    let parts = if side.is_first() {
        [(share, group), (1.0 - share, old)]
    } else {
        [(1.0 - share, old), (share, group)]
    };
    *node = DockNode::split(side.direction(), parts);
    Some(())
}

/// A node as it was saved, maybe by another version of the editor.
#[derive(Deserialize)]
enum SavedNode {
    Split {
        direction: Direction,
        children: Vec<SavedNode>,
        shares: Vec<f32>,
    },
    Tabs {
        panels: Vec<String>,
        active: String,
    },
}

impl SavedNode {
    /// The node without the panels this editor does not have and those in `seen`.
    fn known(self, seen: &mut Vec<PanelId>) -> DockNode {
        match self {
            Self::Tabs { panels, active } => {
                let mut known: Vec<_> = Vec::new();
                for panel in panels.iter().filter_map(|key| PanelId::from_key(key)) {
                    if !seen.contains(&panel) {
                        seen.push(panel);
                        known.push(panel);
                    }
                }
                let active = PanelId::from_key(&active).filter(|panel| known.contains(panel));
                let first = known.first().copied().unwrap_or(PanelId::Viewport);
                DockNode::Tabs {
                    active: active.unwrap_or(first),
                    panels: known,
                }
            }
            Self::Split {
                direction,
                children,
                shares,
            } => {
                let children: Vec<_> = children.into_iter().map(|it| it.known(seen)).collect();
                let is_share = |share: &f32| share.is_finite() && *share > 0.0;
                let fits = shares.len() == children.len() && shares.iter().all(is_share);
                DockNode::Split {
                    direction,
                    shares: if fits {
                        shares
                    } else {
                        vec![1.0; children.len()]
                    },
                    children,
                }
            }
        }
    }
}

impl TryFrom<SavedNode> for Dock {
    type Error = &'static str;

    fn try_from(saved: SavedNode) -> Result<Self, Self::Error> {
        Self::new(saved.known(&mut Vec::new())).ok_or("the layout has no panel of this editor")
    }
}

#[cfg(test)]
mod tests;
