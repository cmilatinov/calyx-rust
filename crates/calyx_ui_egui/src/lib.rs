//! The egui backend of [`calyx_ui`]. It holds everything of the runtime UI that
//! uses egui or wgpu: painting, the bundled fonts, measuring text, reading the
//! keyboard and the pointer, and registering textures with egui's wgpu renderer.
//!
//! [`UiHost`] runs one UI on an egui painter with all of these.

// Whether the wgpu renderer is `Send` takes more steps to prove than the default allows.
#![recursion_limit = "256"]

mod backend;
mod context;
mod host;
mod textures;

pub use backend::*;
pub use context::*;
pub use host::*;
pub use textures::*;
