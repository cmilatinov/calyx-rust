//! Where assets are read from: the [`AssetSource`] the registry and every
//! asset type read through, and [`FolderSource`], the files on disk.

use std::io::{self, Read};
use std::path::{Path, PathBuf};

use glob::glob;
use uuid::Uuid;

use crate::assets::{AssetMetaData, AssetRegistry};
use crate::error::BoxedError;

/// Holds the files assets load from. The registry reads its roots through
/// one, and an [`Asset`](crate::assets::Asset) reads its file, and every file
/// beside it that it needs, through [`AssetRegistry::source`] and never from
/// disk itself.
///
/// A path names a file as the registry does: an asset root joined with the
/// file's path below it. A path built from another file, such as a glTF's
/// image, may hold `..` components.
pub trait AssetSource: Send + Sync {
    /// Every path below the asset root `root`, in a fixed order. Paths that
    /// are not assets, folders included, may be among them.
    fn paths(&self, root: &Path) -> Result<Vec<PathBuf>, BoxedError>;

    /// The ids and names of the asset file `file` and its sub-assets, or
    /// `None` when the source holds none for it.
    fn meta(&self, file: &Path) -> Result<Option<AssetMetaData>, BoxedError>;

    /// The one spelling of `path` that every path naming the same file
    /// resolves to, or `None` when the source holds no such file.
    fn resolve(&self, path: &Path) -> Option<PathBuf>;

    /// Opens the file at `path` for reading from its start.
    fn open(&self, path: &Path) -> io::Result<Box<dyn Read>>;

    /// Whether the file or asset root at `path` never changes and may not be
    /// written. The registry then writes no `.meta` for it, does not watch it
    /// and keeps no hot-reload dependencies of it.
    fn is_read_only(&self, path: &Path) -> bool;

    /// The ids and names of the assets a package's source does not hold because
    /// the packager found no use for them, sub-assets included.
    fn left_out(&self) -> &[(Uuid, String)] {
        &[]
    }

    /// The whole content of the file at `path`.
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.open(path)?.read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}

/// Files on disk, each asset beside the `.meta` that holds its id.
pub struct FolderSource;

impl AssetSource for FolderSource {
    fn paths(&self, root: &Path) -> Result<Vec<PathBuf>, BoxedError> {
        let entries =
            glob(format!("{}/**/*", root.to_str().unwrap()).as_str()).map_err(Box::new)?;
        Ok(entries
            .filter_map(|entry| {
                entry
                    .inspect_err(|err| {
                        log::warn!("Skipping asset path while building metadata: {err}")
                    })
                    .ok()
            })
            .collect())
    }

    fn meta(&self, file: &Path) -> Result<Option<AssetMetaData>, BoxedError> {
        let meta_path = file.with_extension("meta");
        if !meta_path.exists() {
            return Ok(None);
        }
        AssetRegistry::read_meta_file(&meta_path).map(Some)
    }

    /// The canonical path without Windows' verbatim prefix, which shader
    /// errors would show.
    fn resolve(&self, path: &Path) -> Option<PathBuf> {
        path.exists()
            .then(|| dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()))
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn Read>> {
        Ok(Box::new(std::fs::File::open(path)?))
    }

    fn is_read_only(&self, _path: &Path) -> bool {
        false
    }
}

#[cfg(test)]
mod tests;
