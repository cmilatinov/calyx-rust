//! The rows of the object tree.

use std::collections::HashSet;

use calyx_engine::profile_scope;
use calyx_engine::scene::{GameObject, Scene};
use uuid::Uuid;

/// A row of the tree. What more it shows is read from the scene when it is in view.
pub(super) struct Row {
    pub object: GameObject,
    pub id: Uuid,
    pub depth: usize,
    /// Whether the rows of its children show. Without children there is none.
    pub is_open: Option<bool>,
    /// Whether its name matches the search. It is there for one inside it when not.
    pub is_match: bool,
}

/// The rows of `scene`: those in `open` ones, or with a `query` every object whose name
/// contains it, in upper or lower case, with the objects around it.
pub(super) fn collect_rows(scene: &Scene, open: &HashSet<Uuid>, query: &str) -> Vec<Row> {
    profile_scope!("Collect objects");
    let mut rows = Vec::new();
    if query.is_empty() {
        for object in scene.root_objects() {
            add_open(scene, open, object, 0, &mut rows);
        }
    } else {
        let query = query.to_lowercase();
        for object in scene.root_objects() {
            add_matches(scene, &query, object, 0, &mut rows);
        }
    }
    rows
}

fn add_open(
    scene: &Scene,
    open: &HashSet<Uuid>,
    object: GameObject,
    depth: usize,
    rows: &mut Vec<Row>,
) {
    let id = scene.uuid(object);
    let has_children = scene.children(object).next().is_some();
    let is_open = open.contains(&id);
    rows.push(Row {
        object,
        id,
        depth,
        is_open: has_children.then_some(is_open),
        is_match: true,
    });
    if has_children && is_open {
        for child in scene.children_ordered(object) {
            add_open(scene, open, child, depth + 1, rows);
        }
    }
}

fn add_matches(scene: &Scene, query: &str, object: GameObject, depth: usize, rows: &mut Vec<Row>) {
    let index = rows.len();
    let is_match = scene.name(object).to_lowercase().contains(query);
    rows.push(Row {
        object,
        id: scene.uuid(object),
        depth,
        is_open: None,
        is_match,
    });
    for child in scene.children_ordered(object) {
        add_matches(scene, query, child, depth + 1, rows);
    }
    if !is_match && rows.len() == index + 1 {
        rows.pop();
    }
}
