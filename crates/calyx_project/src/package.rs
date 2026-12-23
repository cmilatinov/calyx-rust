//! The package manifest: the file that marks a folder as a packaged game and
//! records how it was packaged. The player looks for it beside its
//! executable, and a packager writes it and checks for it before it replaces
//! a folder.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// File name of the manifest at a package's root.
pub const PACKAGE_FILE_NAME: &str = "calyx-package.toml";

/// The folder of a package that holds the engine's own assets. The project's
/// assets stay in `assets`, where [`Project`](crate::Project) looks.
pub const PACKAGE_ENGINE_ASSETS: &str = "engine-assets";

/// Which kind of package a folder is. Both hold the same optimized build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BuildKind {
    /// No console, logs at `info`.
    Release,
    /// A console, logs at `debug`.
    Debug,
}

/// The contents of [`PACKAGE_FILE_NAME`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageManifest {
    pub build: BuildKind,
}

impl PackageManifest {
    /// Reads the manifest of the package at `directory`.
    pub fn load(directory: &Path) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let path = directory.join(PACKAGE_FILE_NAME);
        let text = fs::read_to_string(&path).map_err(|error| {
            format!(
                "Failed to read package manifest '{}': {error}",
                path.display()
            )
        })?;
        toml::from_str(&text).map_err(|error| {
            format!(
                "Failed to parse package manifest '{}': {error}",
                path.display()
            )
            .into()
        })
    }

    /// Writes the manifest into `directory`, which makes it a package.
    pub fn save(&self, directory: &Path) -> Result<(), Box<dyn Error + Send + Sync>> {
        let path = directory.join(PACKAGE_FILE_NAME);
        fs::write(&path, toml::to_string(self)?).map_err(|error| {
            format!(
                "Failed to write package manifest '{}': {error}",
                path.display()
            )
            .into()
        })
    }
}

/// The package this process runs from: its executable's folder, when that
/// folder has a package manifest.
pub fn running_package() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let directory = executable.parent()?;
    directory
        .join(PACKAGE_FILE_NAME)
        .is_file()
        .then(|| directory.to_path_buf())
}

#[cfg(test)]
mod tests;
