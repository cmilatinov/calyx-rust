use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use calyx_shader::{Preprocessed, ShaderError, ShaderLoader};

use crate::assets::AssetRegistry;

/// Loads shader files for the [`calyx_shader`] preprocessor from the asset
/// registry's roots. An include names a file relative to an asset root,
/// whatever file includes it, and the first root that has it wins.
///
/// Paths are canonical, so a file has one identity however it is reached.
pub struct AssetShaderLoader<'a> {
    registry: &'a AssetRegistry,
}

impl<'a> AssetShaderLoader<'a> {
    pub fn new(registry: &'a AssetRegistry) -> Self {
        Self { registry }
    }

    /// `path` as the registry's source spells it, or `path` itself when the
    /// source has no such file.
    fn canonical(&self, path: &Path) -> PathBuf {
        self.registry
            .source()
            .resolve(path)
            .unwrap_or_else(|| path.to_path_buf())
    }

    /// Preprocesses the shader at `path`; see [`calyx_shader::preprocess`].
    pub fn preprocess(&self, path: &Path) -> Result<Preprocessed, ShaderError> {
        calyx_shader::preprocess(self, &self.canonical(path))
    }

    /// The files the shader at `path` includes, transitively, as
    /// [`std::fs::canonicalize`] gives them, which keys the registry's
    /// shader dependencies.
    pub fn dependencies(&self, path: &Path) -> Result<HashSet<PathBuf>, ShaderError> {
        Ok(calyx_shader::dependencies(self, &self.canonical(path))?
            .into_iter()
            .map(|path| std::fs::canonicalize(&path).unwrap_or(path))
            .collect())
    }
}

impl ShaderLoader for AssetShaderLoader<'_> {
    fn resolve(&self, _parent: &Path, include: &str) -> Option<PathBuf> {
        self.registry
            .asset_paths()
            .iter()
            .find_map(|asset_path| self.registry.source().resolve(&asset_path.join(include)))
    }

    fn read(&self, path: &Path) -> io::Result<String> {
        io::read_to_string(self.registry.source().open(path)?)
    }
}

#[cfg(test)]
mod tests;
