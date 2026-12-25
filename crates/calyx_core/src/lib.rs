//! The base of the engine: reflection, math, shared references, resources by
//! type and the plugin handoff. It uses no other Calyx crate but the macros,
//! and `calyx_engine` exports it, which is where games import it from.

#![allow(clippy::module_inception)]
// The macros generate paths that start with `calyx_engine`.
extern crate self as calyx_engine;

/// Shared smart-pointer and time utilities, and resources by type.
pub mod core;
/// Common engine error aliases.
pub mod error;
/// Extension traits for third-party types used by the engine.
pub mod ext;
/// Transform math and other math helpers.
pub mod math;
/// The host side of loading a project assembly: its engine build and the
/// logger handoff.
pub mod plugin;
/// Runtime reflection APIs and type metadata.
pub mod reflect;
/// Miscellaneous utility traits, macros, and helper functions.
pub mod utils;

pub use reflect::type_registry::ReflectRegistrationFn;

/// What the macros expand to paths through. Not API.
#[doc(hidden)]
pub mod __private {
    pub use inventory;
}
