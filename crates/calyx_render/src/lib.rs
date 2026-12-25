//! The scene renderer: the draw collection, the G-buffer, lighting, shadow and
//! post-processing passes, and the editor's overlays. It draws the scenes and
//! assets of `calyx_scene`, and `calyx_engine` exports it, which is where
//! games import it from.

#![allow(clippy::module_inception)]
// wgpu's nested handle types exceed the default trait-solver depth when
// checking Send/Sync on assets and components that hold GPU resources.
#![recursion_limit = "256"]
// The macros generate paths that start with `calyx_engine`.
extern crate self as calyx_engine;

/// Rendering contexts, shaders, and scene rendering APIs.
pub mod render;

pub(crate) use calyx_scene::*;
