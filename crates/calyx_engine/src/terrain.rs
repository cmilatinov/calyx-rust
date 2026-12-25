/// The terrain component and its ground queries.
pub use component::*;
/// Height grids read from heightmap images, sampled and meshed as terrain.
pub use heightfield::*;

mod component;
mod heightfield;
