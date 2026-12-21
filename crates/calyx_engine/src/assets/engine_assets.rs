//! Where the engine's own assets (shaders, built-in materials, meshes and
//! textures) live, independent of the working directory.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Overrides the engine asset directory; see [`engine_assets_directory`].
pub const ENGINE_ASSETS_ENV: &str = "CALYX_ENGINE_ASSETS";

/// The `assets` folder at the root of the checkout `calyx_engine` was built
/// from. For a path dependency that is the calyx-rust checkout; for a git
/// dependency, Cargo's checkout of the repository.
const BUILT_ASSETS_DIRECTORY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets");

/// The directory the engine's own assets are loaded from:
///
/// 1. [`ENGINE_ASSETS_ENV`] when set and not empty;
/// 2. otherwise the `assets` folder of the calyx-rust checkout this engine
///    was built from, when it exists;
/// 3. otherwise `assets` in the working directory, for a binary run where
///    its build checkout is gone.
pub fn engine_assets_directory() -> PathBuf {
    let working_directory = std::env::current_dir().ok();
    resolve_engine_assets_directory(
        std::env::var_os(ENGINE_ASSETS_ENV).as_deref(),
        Path::new(BUILT_ASSETS_DIRECTORY),
        working_directory.as_deref(),
    )
}

/// [`engine_assets_directory`] from its inputs.
pub(crate) fn resolve_engine_assets_directory(
    override_directory: Option<&OsStr>,
    built_directory: &Path,
    working_directory: Option<&Path>,
) -> PathBuf {
    if let Some(directory) = override_directory.filter(|directory| !directory.is_empty()) {
        return PathBuf::from(directory);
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
