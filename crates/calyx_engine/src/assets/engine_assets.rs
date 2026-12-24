//! Where the engine's own assets (shaders, built-in materials, meshes and
//! textures) live, independent of the working directory.

use std::path::{Path, PathBuf};

use crate::assets::asset_files::folder_from_env;

/// Names the folder the engine's assets are read from; see
/// [`engine_assets_directory`]. In a packaged game it replaces the engine's
/// part of the `.cxassets` file.
pub const ENGINE_ASSETS_ENV: &str = "CALYX_ENGINE_ASSETS";

/// The `assets` folder at the root of the checkout `calyx_engine` was built
/// from. For a path dependency that is the calyx-rust checkout; for a git
/// dependency, Cargo's checkout of the repository.
const BUILT_ASSETS_DIRECTORY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets");

/// The asset root the engine's own assets are loaded from outside a package,
/// in its `engine` folder:
///
/// 1. [`ENGINE_ASSETS_ENV`] when set and not empty;
/// 2. otherwise the `assets` folder of the calyx-rust checkout this engine
///    was built from, when it exists;
/// 3. otherwise `assets` in the working directory, for a binary run where
///    its build checkout is gone.
pub fn engine_assets_directory() -> PathBuf {
    let working_directory = std::env::current_dir().ok();
    resolve_engine_assets_directory(
        folder_from_env(ENGINE_ASSETS_ENV),
        Path::new(BUILT_ASSETS_DIRECTORY),
        working_directory.as_deref(),
    )
}

/// [`engine_assets_directory`] from its inputs.
pub(crate) fn resolve_engine_assets_directory(
    override_directory: Option<PathBuf>,
    built_directory: &Path,
    working_directory: Option<&Path>,
) -> PathBuf {
    if let Some(directory) = override_directory {
        return directory;
    }
    if built_directory.is_dir() {
        return built_directory.to_path_buf();
    }
    working_directory
        .unwrap_or_else(|| Path::new("."))
        .join("assets")
}

#[cfg(test)]
mod tests;
