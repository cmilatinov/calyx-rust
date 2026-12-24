//! Packing: writing the registry's assets, and the files they use, into one
//! `.cxassets` file, which [`AssetFiles::packaged`] opens.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use indexmap::IndexMap;
use relative_path::PathExt;

use super::{AssetMetaData, AssetRegistry};
use crate::assets::archive::{ArchiveRoot, ArchiveWriter};
use crate::assets::skybox::Skybox;
use crate::assets::texture::image_reader;
use crate::assets::{import, packed_sky, Asset, AssetFiles};
use crate::error::BoxedError;
use crate::registries::Registries;
use crate::render::{AssetShaderLoader, RenderContext};

/// A file to pack, by its path in the registry's source.
struct PackedFile {
    /// Index of its root in [`AssetRegistry::asset_paths`].
    root: usize,
    /// What it registers with, or `None` for a file that is no asset itself.
    meta: Option<AssetMetaData>,
    /// The files its load reads, by their index among the packed files.
    uses: Vec<usize>,
}

/// Writes the assets in the folders `project` and `engine`, as they are on
/// disk, into one `.cxassets` file at `path`. Like opening the folders in the
/// editor, this writes the `.meta` of an asset that has none, and rewrites a
/// model's `.meta` whose sub-assets are out of date.
///
/// A sky wider than `max_sky_width` pixels is packed scaled down to that width,
/// and its file is left as it is.
///
/// It imports every model through `render_context`, to record its sub-assets.
pub fn pack_assets(
    project: &Path,
    engine: &Path,
    path: &Path,
    max_sky_width: Option<u32>,
    render_context: Arc<RenderContext>,
) -> Result<(), BoxedError> {
    let AssetFiles { roots, source } = AssetFiles::folders(project, engine)?;
    let types = Registries::host_types();
    // Its assets are freed when it drops, which a watcher thread would prevent.
    let registry = AssetRegistry::with_source(roots, source, None, render_context, types);
    registry.register_default_asset_types();
    registry.build_meta()?;
    registry.write_archive(path, max_sky_width)
}

impl AssetRegistry {
    /// Writes every asset file below the asset roots, and every other file
    /// one of them reads, such as a glTF's buffer, into one `.cxassets` file
    /// at `path`. The first root is the project's, and any other the
    /// engine's. Assets that only exist in memory are not written.
    /// [`pack_assets`] says what `max_sky_width` does.
    pub(crate) fn write_archive(
        &self,
        path: &Path,
        max_sky_width: Option<u32>,
    ) -> Result<(), BoxedError> {
        let files = self.files_to_pack()?;
        let mut writer = ArchiveWriter::new()?;
        for (file, PackedFile { root, meta, uses }) in files {
            let name = file.relative_to(&self.asset_paths[root])?;
            let bytes = self
                .source
                .read(&file)
                .map_err(|err| format!("Failed to read {}: {err}", file.display()))?;
            let root = match root {
                0 => ArchiveRoot::Project,
                _ => ArchiveRoot::Engine,
            };
            let is_sky = file
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| Skybox::file_extensions().contains(&extension));
            let forms = if is_sky {
                sky_forms(&file, bytes, max_sky_width)
            } else {
                vec![bytes]
            };
            writer.add(root, name.into_string(), meta, uses, &forms)?;
        }
        writer.finish(path)
    }

    /// The asset files in the order the registry registers them, which
    /// decides between two of one name, then the other files they read.
    fn files_to_pack(&self) -> Result<IndexMap<PathBuf, PackedFile>, BoxedError> {
        let mut files = IndexMap::new();
        for (index, root) in self.asset_paths.iter().enumerate() {
            for path in self.source.paths(root)? {
                if self.owning_asset_root(&path) != Some(root.as_path()) || path.is_dir() {
                    continue;
                }
                let mut meta = self.meta_to_pack(root, &path).map_err(|err| {
                    format!("Failed to read the .meta of {}: {err}", path.display())
                })?;
                if import::is_model(&path) && self.is_registered_at(&path) {
                    match self.imported_model_meta(&path) {
                        Ok(imported) => meta = Some(imported),
                        Err(err) => log::warn!("{} fails to import: {err}", path.display()),
                    }
                }
                if meta.is_some() {
                    let (root, uses) = (index, Vec::new());
                    files.insert(path, PackedFile { root, meta, uses });
                }
            }
        }
        let assets: Vec<PathBuf> = files.keys().cloned().collect();
        for (index, path) in assets.iter().enumerate() {
            for used in self.files_used_by(path) {
                let rooted = self
                    .source
                    .resolve(&used)
                    .and_then(|used| self.rooted_path(&used));
                let Some((root, used)) = rooted else {
                    log::warn!(
                        "Not packing {}, which {} uses: it is missing or outside the asset folders",
                        used.display(),
                        path.display()
                    );
                    continue;
                };
                let root = self.asset_paths.iter().position(|path| path == root);
                let entry = files.entry(used);
                let used_index = entry.index();
                entry.or_insert(PackedFile {
                    root: root.expect("the root is one of the registry's"),
                    meta: None,
                    uses: Vec::new(),
                });
                files[index].uses.push(used_index);
            }
        }
        Ok(files)
    }

    /// The files besides its own that loading the asset file `path` reads,
    /// each once and in a fixed order.
    fn files_used_by(&self, path: &Path) -> Vec<PathBuf> {
        let mut files = if path.extension().is_some_and(|ext| ext == "wgsl") {
            AssetShaderLoader::new(self)
                .dependencies(path)
                .inspect_err(|err| {
                    log::warn!("Failed to scan the includes of {}: {err}", path.display())
                })
                .map(|files| files.into_iter().collect())
                .unwrap_or_default()
        } else {
            import::dependencies(self.source.as_ref(), path)
        };
        files.sort();
        files.dedup();
        files
    }
}

/// The contents that can be packed for the sky file `path` with the content
/// `bytes`: its pixels, and the file itself unless they were shrunk. The file
/// can be the smaller one when its own compression is strong.
fn sky_forms(path: &Path, bytes: Vec<u8>, max_width: Option<u32>) -> Vec<Vec<u8>> {
    let mut reader = image_reader(&bytes, path);
    // The default limits refuse a sky too large to load, which a maximum width
    // can make small enough. Without one, loading its file gives an error.
    if max_width.is_some() {
        reader.no_limits();
    }
    let image = match reader.decode() {
        Ok(image) => image,
        Err(err) => {
            log::warn!("Packing {} as it is: {err}", path.display());
            return vec![bytes];
        }
    };
    match max_width.filter(|width| image.width() > *width) {
        Some(width) => {
            log::info!(
                "Shrinking {} from {} to {width} pixels wide",
                path.display(),
                image.width()
            );
            vec![packed_sky::pack(image, Some(width))]
        }
        None => vec![packed_sky::pack(image, None), bytes],
    }
}

#[cfg(test)]
mod tests;
