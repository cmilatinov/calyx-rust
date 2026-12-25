//! Core engine runtime, asset pipeline, editor-facing reflection, and support
//! systems shared across the Calyx workspace.

#![allow(clippy::module_inception)]
// wgpu's nested handle types exceed the default trait-solver depth when
// checking Send/Sync on assets and components that hold GPU resources.
#![recursion_limit = "256"]
extern crate self as calyx_engine;
// Linked only for the features it pins; see crates/calyx_engine_feature_pins/Cargo.toml.
use calyx_engine_feature_pins as _;

/// Asset types, asset handles, and asset registry infrastructure.
pub mod assets;
/// Playing sounds and the audio device they are heard on.
pub mod audio;
/// Component traits and built-in component types.
pub mod component;
/// Engine values that authoring tools write into asset files.
pub mod constants;
/// The game runtime context that runs a frame.
pub mod context;
/// Extension traits for third-party types used by the engine.
pub mod ext;
/// Input sampling, action maps, and binding helpers.
pub mod input;
/// Logging setup and logger implementations.
pub mod logging;
/// Multiplayer networking types and synchronization systems.
pub mod net;
/// Physics configuration, state, and debug helpers.
pub mod physics;
/// CPU and GPU frame profiling.
pub mod profiler;
/// The render context and the asset, type and component registries, as one
/// value.
pub mod registries;
/// Remote control of a running host over localhost TCP.
pub mod remote;
/// Rendering contexts, shaders, and scene rendering APIs.
pub mod render;
/// Runtime resource storage and access.
pub mod resource;
/// Game runtime setup shared by the standalone player and the editor.
pub mod runtime;
/// Scene graphs, game objects, prefabs, and scene management APIs.
pub mod scene;
/// The connection to Steam.
pub mod steam;
/// Heightmap terrain: its heightfield, component and renderer.
pub mod terrain;
/// Headless and integration-style test helpers, built for the engine's own
/// tests and, through the `test-support` feature, for other crates' tests.
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
/// Backend-neutral runtime UI and HUD composition APIs.
pub mod ui;
/// Miscellaneous utility traits, macros, and helper functions.
pub mod utils;
/// River water: its mesh, waterline, component and renderer.
pub mod water;

pub use calyx_engine_derive::*;
/// What the engine's macros expand to paths through, so a crate declaring
/// components needs no dependency of its own on these crates. Not API: game
/// code reads components through [`scene::Scene`].
#[doc(hidden)]
pub mod __private {
    pub use crate::component::storage::ComponentStorage;
    pub use inventory;
    pub use legion;
    pub use serde;
    pub use serde_json;
}
pub use reflect::type_registry::ReflectRegistrationFn;

// The base modules live in `calyx_core`. Exporting them under their old paths
// is temporary; see docs/architecture/overview.md.
pub use calyx_core::{core, error, math, plugin, reflect, type_uuids};
/// Navigation meshes and paths across them.
pub use calyx_navigation as navigation;

inventory::submit! {
    plugin::EngineBuildId(std::any::TypeId::of::<registries::Registries>())
}
