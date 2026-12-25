//! Which files a game's assets are read from: [`AssetFiles`], the asset roots
//! of the project and the engine with the source that reads them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use calyx_project::package::ASSETS_FILE_NAME;
use calyx_project::Project;

use crate::assets::archive::{ArchiveRoot, ArchiveSource, ArchiveWithFolders};
use crate::assets::{AssetSource, FolderSource, ENGINE_ASSETS_ENV};
use crate::error::BoxedError;

/// Names a folder that replaces the project's part of a packaged game's
/// `.cxassets` file, so a change to an asset shows without packaging again.
/// Nothing else reads it.
pub const PROJECT_ASSETS_ENV: &str = "CALYX_ASSETS";

/// The asset roots of a project and the engine, and what reads them. An
/// [`AssetRegistry`](crate::assets::AssetRegistry) opens over one.
pub struct AssetFiles {
    /// The project's root first, then the engine's.
    pub(super) roots: Vec<PathBuf>,
    pub(super) source: Arc<dyn AssetSource>,
}

impl AssetFiles {
    /// The files in the folders `project` and `engine`.
    pub fn folders(project: &Path, engine: &Path) -> Result<Self, BoxedError> {
        let project = dunce::canonicalize(project).map_err(|error| {
            format!(
                "project assets not found at {} ({error})",
                project.display()
            )
        })?;
        let engine = dunce::canonicalize(engine).map_err(|error| {
            format!(
                "engine assets not found at {} ({error}); set {ENGINE_ASSETS_ENV} to the \
                 calyx-rust assets folder",
                engine.display()
            )
        })?;
        let mut roots = vec![project, engine];
        // One folder may hold both.
        roots.dedup();
        Ok(Self {
            roots,
            source: Arc::new(FolderSource),
        })
    }

    /// The files of the packaged game in the folder `package`: those in its
    /// `.cxassets` file, except for a part that [`PROJECT_ASSETS_ENV`] or
    /// [`ENGINE_ASSETS_ENV`] replaces with a folder.
    pub fn of_package(package: &Path) -> Result<Self, BoxedError> {
        Self::packaged(
            &package.join(ASSETS_FILE_NAME),
            folder_from_env(PROJECT_ASSETS_ENV).as_deref(),
            folder_from_env(ENGINE_ASSETS_ENV).as_deref(),
        )
    }

    /// The files in the `.cxassets` file at `archive`. The folder `project`
    /// replaces the project's part of it when given, and the folder `engine`
    /// the engine's.
    pub fn packaged(
        archive: &Path,
        project: Option<&Path>,
        engine: Option<&Path>,
    ) -> Result<Self, BoxedError> {
        let archive = ArchiveSource::open(archive)?;
        let root = |folder: Option<&Path>, variable: &str, packed: ArchiveRoot| {
            let Some(folder) = folder else {
                return Ok(archive.root(packed));
            };
            let root = dunce::canonicalize(folder).map_err(|error| {
                format!(
                    "{variable} names the folder {}, which cannot be opened: {error}",
                    folder.display()
                )
            })?;
            log::info!("{variable} is set: reading assets from {}", root.display());
            Ok::<_, BoxedError>(root)
        };
        let mut roots = vec![
            root(project, PROJECT_ASSETS_ENV, ArchiveRoot::Project)?,
            root(engine, ENGINE_ASSETS_ENV, ArchiveRoot::Engine)?,
        ];
        roots.dedup();
        Ok(Self {
            roots,
            source: Arc::new(ArchiveWithFolders(archive)),
        })
    }

    /// Where to read the file that a setting of `project` names as `path`: at
    /// its place below the project's asset root when it lies in the project's
    /// `assets` folder, which a package does not have, else on disk.
    #[doc(hidden)]
    pub fn project_file(&self, project: &Project, path: &Path) -> PathBuf {
        let path = project.resolve_path(path);
        match path.strip_prefix(project.assets_directory()) {
            Ok(name) => self.roots[0].join(name),
            Err(_) => path,
        }
    }

    #[doc(hidden)]
    pub fn source(&self) -> &dyn AssetSource {
        self.source.as_ref()
    }
}

/// The folder the environment variable `name` holds, unless it is unset or
/// empty.
pub(super) fn folder_from_env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests;
