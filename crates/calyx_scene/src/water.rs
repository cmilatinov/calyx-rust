/// The water component and its gizmos.
pub use component::*;
/// Faceted water surfaces, meshed for their vertex waves.
pub use mesh::*;
/// Where meshes standing in water cut its surface, and the footprints foam rings.
pub use waterline::*;

mod component;
mod mesh;
mod waterline;
