//! Scene authoring and runtime APIs.
//!
//! The scene module exposes the high-level handles and managers that editor and
//! game code use to build, traverse, serialize, and simulate hierarchies of
//! game objects.

#[doc(hidden)]
pub use self::change_set::ChangeJournal;
pub use self::dropped_components::{dropped_components_report, DropReason, DroppedComponent};
pub use self::error::*;
pub use self::game_object_ref::*;
pub use self::hierarchy_visibility::HierarchyVisibility;
pub use self::lifecycle::SceneHud;
pub use self::prefab::*;
pub use self::query::SceneQuery;
pub use self::scene::*;
pub use self::scene_graph::{SiblingDir, WalkChildren};
pub use self::scene_manager::*;
pub use self::scene_view::SceneView;

mod change_set;
mod disabled_components;
mod dropped_components;
mod error;
mod game_object_ref;
mod game_object_store;
mod hierarchy_visibility;
mod hook_targets;
mod lifecycle;
mod prefab;
mod query;
mod scene;
mod scene_graph;
mod scene_manager;
mod scene_view;
mod transform_cache;
mod visual_bounds;

#[cfg(test)]
mod tests;
