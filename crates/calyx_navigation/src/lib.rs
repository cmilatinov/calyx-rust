//! Navigation meshes: where an agent of one size can walk among solid
//! shapes, and the paths it can take.
//!
//! [`NavMesh::generate`] makes a mesh from [`Shape`]s, and
//! [`NavMesh::find_path`] finds a [`Path`] across it. Nothing here knows of
//! scenes, colliders or assets.

mod generate;
mod ground;
mod mesh;
mod path;

#[cfg(test)]
mod test_shapes;

pub use generate::{Agent, GenerateError, Shape, WalkBox};
pub use mesh::{DecodeError, NavMesh};
pub use path::Path;
