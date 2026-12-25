pub use asset::*;
pub use asset_files::{AssetFiles, PROJECT_ASSETS_ENV};
pub use asset_handle::*;
pub use asset_registry::*;
pub use asset_source::{AssetSource, FolderSource};
pub use engine_assets::{engine_assets_directory, ENGINE_ASSETS_ENV};
pub use loaded_asset::*;
#[doc(hidden)]
pub use resolved_refs::ResolvedRefs;
pub use saved_ids::saved_ids;

/// Skeletal animation clip assets.
pub mod animation;
/// Animation graph assets and blend-tree primitives.
pub mod animation_graph;
mod archive;
mod asset;
mod asset_files;
mod asset_handle;
mod asset_registry;
mod asset_source;
/// Audio clip assets.
pub mod audio_clip;
mod engine_assets;
/// Asset loading and type errors.
pub mod error;
pub(crate) mod import;
mod loaded_asset;
/// Material assets and shader variable bindings.
pub mod material;
/// Mesh assets and GPU upload helpers.
pub mod mesh;
mod packed_sky;
/// Post-processing profile assets shared between volumes.
pub mod post_process_profile;
mod resolved_refs;
mod saved_ids;
/// HDR skybox assets and environment-map generation.
pub mod skybox;
/// Texture assets and mip-generation helpers.
pub mod texture;

#[cfg(test)]
mod import_snapshots;
#[cfg(test)]
mod tests;
