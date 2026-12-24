//! The post-processing chain: full-screen passes from the resolved linear HDR
//! scene color to the presented, display-linear scene texture.
//!
//! See `docs/design/post-processing/architecture.md`.

use crate::component::PostProcessSettings;

pub use blend::*;
pub use bloom::*;
pub use chain::*;
pub use color_grading::*;
pub use depth::*;
pub use dof::*;
pub use fog::*;
pub use fog_of_war::*;
pub use fxaa::*;
pub use ink_outline::*;
pub use pass::*;
pub use pool::*;
pub use taa::*;
pub use tonemap::*;

mod blend;
mod bloom;
mod chain;
mod color_grading;
mod depth;
mod dof;
mod fog;
mod fog_of_war;
mod fxaa;
mod ink_outline;
mod pass;
mod pool;
mod taa;
mod tonemap;

#[cfg(test)]
mod tests;
