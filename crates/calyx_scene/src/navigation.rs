pub use agent::*;
pub use calyx_navigation::{Agent, GenerateError, NavMesh, Path, Shape, WalkBox};
pub use surface::*;

pub(crate) use baked::{baked_path, BakedMeshes};
pub(crate) use context::{label, NavigationContext};

mod agent;
mod baked;
mod build;
mod context;
mod surface;

#[cfg(test)]
mod tests;
