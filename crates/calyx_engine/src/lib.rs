//! Core engine runtime, asset pipeline, editor-facing reflection, and support
//! systems shared across the Calyx workspace.

#![allow(clippy::module_inception)]
// wgpu's nested handle types exceed the default trait-solver depth when
// checking Send/Sync on assets and components that hold GPU resources.
#![recursion_limit = "256"]
extern crate self as calyx_engine;

/// Remote control of a running host over localhost TCP.
pub mod remote;
/// Game runtime setup shared by the standalone player and the editor.
pub mod runtime;

// The modules below the runtime live in `calyx_scene` and `calyx_render`.
// Exporting them under their old paths is temporary; see
// docs/architecture/overview.md.
pub use calyx_engine_derive::*;
/// Navigation meshes and paths across them.
pub use calyx_navigation as navigation;
pub use calyx_render::render;
#[doc(hidden)]
pub use calyx_scene::__private;
#[cfg(any(test, feature = "test-support"))]
pub use calyx_scene::test_support;
pub use calyx_scene::{
    assets, audio, component, constants, context, core, error, ext, input, logging, math, net,
    physics, plugin, profile_function, profile_scope, profiler, reflect, registries, resource,
    scene, steam, terrain, type_uuids, ui, utils, water, ReflectRegistrationFn,
};

inventory::submit! {
    plugin::EngineBuildId(std::any::TypeId::of::<runtime::FrameCounter>())
}
