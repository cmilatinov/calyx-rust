//! Everything of the engine that the renderer draws from: assets, components,
//! scenes, physics, networking, audio, input and the GPU types they share with
//! it. It uses no renderer, and `calyx_engine` exports it, which is where games
//! import it from.

#![allow(clippy::module_inception)]
// wgpu's nested handle types exceed the default trait-solver depth when
// checking Send/Sync on assets and components that hold GPU resources.
#![recursion_limit = "256"]
// The macros generate paths that start with `calyx_engine`.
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
/// Input sampling, action maps, and binding helpers.
pub mod input;
/// Logging setup and logger implementations.
pub mod logging;
/// Navigation surfaces: components that generate a mesh of the walkable ground
/// from a scene's colliders.
pub mod navigation;
/// Multiplayer networking types and synchronization systems.
pub mod net;
/// Physics configuration, state, and debug helpers.
pub mod physics;
/// CPU and GPU frame profiling.
pub mod profiler;
/// The render context and the asset, type and component registries, as one
/// value.
pub mod registries;
/// The render context, shaders, cameras, gizmos and the particle simulation.
/// The scene renderer that draws with them is in `calyx_render`.
pub mod render;
/// Runtime resource storage and access.
pub mod resource;
/// Scene graphs, game objects, prefabs, and scene management APIs.
pub mod scene;
/// The connection to Steam.
pub mod steam;
/// Heightmap terrain: its heightfield and component.
pub mod terrain;
/// Headless and integration-style test helpers, built for this crate's own
/// tests and, through the `test-support` feature, for other crates' tests.
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
/// Backend-neutral runtime UI and HUD composition APIs.
pub mod ui;
/// Miscellaneous utility traits, macros, and helper functions.
pub mod utils;
/// River water: its mesh, waterline and component.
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

// The base modules live in `calyx_core`.
pub use calyx_core::{core, error, ext, math, plugin, reflect, type_uuids};
