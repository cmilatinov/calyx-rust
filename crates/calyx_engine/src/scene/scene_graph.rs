use legion::Entity;
use petgraph::prelude::{EdgeRef, StableGraph};
use petgraph::stable_graph::{DefaultIx, NodeIndex, WalkNeighbors};
use petgraph::visit::{Bfs, Walker};
use petgraph::Direction;

use super::error::SceneError;
use super::scene::Scene;
use super::GameObject;

/// Relative insertion position to use when reordering siblings under the same
/// parent.
pub enum SiblingDir {
    /// Insert or resolve the index before the sibling.
    Before,
    /// Insert or resolve the index after the sibling.
    After,
}

/// Manages the hierarchical parent-child relationships between game objects
/// using a directed graph (petgraph StableGraph).
#[derive(Default)]
pub(super) struct SceneGraph {
    arena: StableGraph<Entity, i32>,
}

/// Detached iterator state for walking a single level of children.
pub struct WalkChildren {
    walker: WalkNeighbors<DefaultIx>,
}

impl WalkChildren {
    /// Advances the walker and resolves the next child against `scene`.
    pub fn next(&mut self, scene: &Scene) -> Option<GameObject> {
        scene.graph.walk_next(&mut self.walker)
    }
}

impl SceneGraph {
    /// Inserts a node for `entity` and appends it after `parent`'s existing
    /// children. Without a parent the node is left parentless, as the scene
    /// root is.
    pub fn attach(&mut self, entity: Entity, parent: Option<GameObject>) -> GameObject {
        let node = self.arena.add_node(entity);
        let game_object = GameObject { node, entity };
        if let Some(parent) = parent {
            let index = self.next_edge_index(parent);
            self.arena.add_edge(parent.node, node, index);
        }
        game_object
    }

    /// Removes `game_object` and every descendant from the graph, closing the
    /// gap it leaves among its siblings.
    ///
    /// Returns the removed objects, descendants before their ancestors. A
    /// handle whose node is gone or now holds another entity removes nothing.
    pub fn detach_subtree(&mut self, game_object: GameObject) -> Vec<GameObject> {
        if self.game_object_from_node(game_object.node) != Some(game_object) {
            return Vec::new();
        }
        self.unlink(game_object);
        let removed: Vec<GameObject> = self.descendants(game_object).collect();
        for go in removed.iter().rev() {
            self.arena.remove_node(go.node);
        }
        removed.into_iter().rev().collect()
    }

    /// Resolves a graph node into a [`GameObject`] handle.
    pub fn game_object_from_node(&self, node: NodeIndex) -> Option<GameObject> {
        self.arena
            .node_weight(node)
            .map(|e| GameObject { node, entity: *e })
    }

    /// Advance a detached walker one step, returning the next GameObject if any.
    pub fn walk_next(&self, walker: &mut WalkNeighbors<DefaultIx>) -> Option<GameObject> {
        walker
            .next_node(&self.arena)
            .and_then(|node| self.game_object_from_node(node))
    }

    /// Returns the direct parent of `game_object`, if any.
    pub fn parent(&self, game_object: GameObject) -> Option<GameObject> {
        self.arena
            .neighbors_directed(game_object.node, Direction::Incoming)
            .next()
            .and_then(|node| self.game_object_from_node(node))
    }

    /// Iterates direct children without preserving authored sibling order.
    pub fn children(&self, game_object: GameObject) -> impl Iterator<Item = GameObject> + '_ {
        self.arena
            .neighbors(game_object.node)
            .filter_map(|node| self.game_object_from_node(node))
    }

    /// Returns a detached walker for incrementally traversing direct children.
    pub fn children_walker(&self, game_object: GameObject) -> WalkChildren {
        WalkChildren {
            walker: self.arena.neighbors(game_object.node).detach(),
        }
    }

    /// Iterates direct children in their stored sibling order.
    pub fn children_ordered(
        &self,
        game_object: GameObject,
    ) -> impl Iterator<Item = GameObject> + '_ {
        let mut children = self
            .arena
            .edges_directed(game_object.node, Direction::Outgoing)
            .filter_map(|edge| {
                self.game_object_from_node(edge.target())
                    .map(|go| (edge.weight(), go))
            })
            .collect::<Vec<_>>();
        children.sort_by_key(|c| c.0);
        children.into_iter().map(|c| c.1)
    }

    /// Returns the child stored at `index` under `game_object`.
    pub fn child_at(&self, game_object: GameObject, index: i32) -> Option<GameObject> {
        self.arena
            .edges_directed(game_object.node, Direction::Outgoing)
            .find(|edge| *edge.weight() == index)
            .and_then(|edge| self.game_object_from_node(edge.target()))
    }

    /// Iterates `game_object` and every reachable descendant in breadth-first
    /// order.
    pub fn descendants(&self, game_object: GameObject) -> impl Iterator<Item = GameObject> + '_ {
        Bfs::new(&self.arena, game_object.node)
            .iter(&self.arena)
            .filter_map(|node| self.game_object_from_node(node))
    }

    /// Iterates `game_object` and every descendant depth-first, each object
    /// before its children and siblings in their stored order.
    pub fn descendants_ordered(
        &self,
        game_object: GameObject,
    ) -> impl Iterator<Item = GameObject> + '_ {
        let mut stack = vec![game_object];
        std::iter::from_fn(move || {
            let game_object = stack.pop()?;
            let children = self.children_ordered(game_object).collect::<Vec<_>>();
            stack.extend(children.into_iter().rev());
            Some(game_object)
        })
    }

    /// Iterates graph nodes for `node` and its descendants.
    pub fn descendant_nodes(&self, node: NodeIndex) -> impl Iterator<Item = NodeIndex> + '_ {
        Bfs::new(&self.arena, node).iter(&self.arena)
    }

    /// Returns `true` when `game_object` is reachable from `parent`.
    pub fn is_descendant(&self, parent: GameObject, game_object: GameObject) -> bool {
        std::iter::once(parent)
            .chain(self.descendants(parent))
            .any(|go| go == game_object)
    }

    /// Iterates ancestors from the direct parent upward.
    pub fn ancestors(&self, game_object: GameObject) -> impl Iterator<Item = GameObject> + '_ {
        std::iter::successors(self.parent(game_object), |go| self.parent(*go))
    }

    /// Iterates every object under `root`, excluding `root` itself.
    pub fn objects(&self, root: GameObject) -> impl Iterator<Item = GameObject> + '_ {
        Bfs::new(&self.arena, root.node)
            .iter(&self.arena)
            .skip(1)
            .filter_map(|n| self.game_object_from_node(n))
    }

    /// Returns the append position for a new child under `parent`.
    fn next_edge_index(&self, parent: GameObject) -> i32 {
        self.children(parent).count() as i32
    }

    /// Removes the edge from `game_object`'s parent and shifts the later
    /// siblings down so the parent's indices stay contiguous.
    fn unlink(&mut self, game_object: GameObject) {
        if let Some((old_parent, edge)) = self.parent(game_object).and_then(|old_parent| {
            self.arena
                .find_edge(old_parent.node, game_object.node)
                .map(|edge| (old_parent, edge))
        }) {
            let index = self.arena[edge];
            self.arena.remove_edge(edge);
            self.shift_edge_weights(old_parent, index, -1);
        }
    }

    /// Returns the insertion index relative to `sibling` inside `parent`.
    pub fn index_in_parent(
        &self,
        parent: GameObject,
        sibling: GameObject,
        dir: SiblingDir,
    ) -> Option<i32> {
        let edge = self
            .arena
            .edges_directed(parent.node, Direction::Outgoing)
            .find(|edge| {
                self.game_object_from_node(edge.target())
                    .map(|go| go == sibling)
                    .unwrap_or(false)
            });
        edge.map(|edge| match dir {
            SiblingDir::Before => *edge.weight(),
            SiblingDir::After => *edge.weight() + 1,
        })
    }

    /// Shifts sibling indices at or after `start` by `offset`.
    fn shift_edge_weights(&mut self, parent: GameObject, start: i32, offset: i32) {
        let mut walker = self.arena.neighbors(parent.node).detach();
        while let Some((edge, _)) = walker.next(&self.arena) {
            if let Some(edge_weight) = self.arena.edge_weight_mut(edge) {
                if *edge_weight >= start {
                    *edge_weight += offset;
                }
            }
        }
    }

    /// Reparents `game_object`, optionally inserting it relative to a sibling.
    ///
    /// Returns [`SceneError::HierarchyCycle`] without modifying the graph when
    /// `parent` is `game_object` or one of its descendants. The object is
    /// removed from its current slot before the target slot is resolved, so
    /// moves under the same parent shift siblings instead of swapping them.
    /// Without a resolvable sibling the object is appended.
    pub fn set_parent(
        &mut self,
        game_object: GameObject,
        parent: GameObject,
        sibling: Option<(GameObject, SiblingDir)>,
    ) -> Result<(), SceneError> {
        if self.is_descendant(game_object, parent) {
            return Err(SceneError::HierarchyCycle);
        }
        // Dropping an object next to itself is a no-op under its own parent and
        // an unresolvable sibling (append) under any other parent.
        let sibling = match sibling {
            Some((sibling, _)) if sibling == game_object => {
                if self.parent(game_object) == Some(parent) {
                    return Ok(());
                }
                None
            }
            sibling => sibling,
        };

        self.unlink(game_object);

        let insert_index =
            match sibling.and_then(|(sibling, dir)| self.index_in_parent(parent, sibling, dir)) {
                Some(index) => {
                    self.shift_edge_weights(parent, index, 1);
                    index
                }
                None => self.next_edge_index(parent),
            };
        self.arena
            .add_edge(parent.node, game_object.node, insert_index);
        Ok(())
    }
}
