//! Post-process volumes and their resolution into per-view settings.
//!
//! A global volume applies scene-wide and the enabled one with the highest
//! priority wins; local volumes blend their effects over it by the camera's
//! position. [`PostProcessSettings::resolve_into`] gathers the effect
//! components beside the volumes each frame, and the passes in
//! `render/postprocess/` read the result. See
//! `docs/design/post-processing/architecture.md`.

pub use global::*;
pub use local::*;
pub use settings::*;

mod global;
mod local;
mod settings;

#[cfg(test)]
mod tests;
