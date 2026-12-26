//! Packing: writing the registry's assets, and the files they use, into one
//! `.cxassets` file, which [`AssetFiles::packaged`] opens.

use std::collections::HashMap;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use indexmap::IndexMap;
use relative_path::PathExt;
use serde_json::Value;
use uuid::Uuid;

use super::builtins::LOADED_BY_ENGINE;
use super::{AssetMetaData, AssetRegistry};
use crate::assets::archive::{ArchiveRoot, ArchiveWriter, LeftOutAsset};
use crate::assets::skybox::Skybox;
use crate::assets::texture::image_reader;
use crate::assets::{import, packed_sky, saved_ids, Asset, AssetFiles};
use crate::error::BoxedError;
use crate::navigation::{baked_path, label, NavigationContext};
use crate::registries::Registries;
use crate::render::{AssetShaderLoader, RenderContext};
use crate::scene::{Scene, SceneData};

/// Which assets a package holds. Those that engine code loads by name are
/// always in it, and so is every asset and file that a packed one uses.
#[derive(Debug, Default)]
pub struct AssetSelection {
    /// The assets the game starts from and those its code loads, by the names
    /// [`AssetRegistry::load`] takes. A name that ends in `/` is a folder and
    /// means every asset below it.
    pub used: Vec<String>,
    /// Leaves out the project's assets that nothing uses, as it always does the
    /// engine's.
    pub leave_out_project_assets: bool,
}

/// A file to pack.
struct PackedFile {
    /// Index of its root in [`AssetRegistry::asset_paths`].
    root: usize,
    /// What it registers with, or `None` for a file that is no asset itself.
    meta: Option<AssetMetaData>,
}

/// Every asset file below the asset roots, by its path in the registry's
/// source, in the order the registry registers them, which decides between two
/// of one name.
type AssetsOnDisk = IndexMap<PathBuf, (usize, AssetMetaData)>;

/// Writes the assets of `selection` in the folders `project` and `engine`, as
/// they are on disk, into one `.cxassets` file at `path`, and returns the names
/// of the assets it left out, sorted. A name in `selection` that no asset has
/// is an error.
///
/// A sky wider than `max_sky_width` pixels is packed scaled down to that width,
/// and its file is left as it is.
///
/// The navigation mesh of each static surface in a packed scene is generated and
/// packed with it. One that cannot be generated is an error.
///
/// Like opening the folders in the editor, this writes the `.meta` of an asset
/// that has none, and rewrites a model's `.meta` whose sub-assets are out of
/// date. It imports every model through `render_context`, to record its
/// sub-assets.
pub fn pack_assets(
    project: &Path,
    engine: &Path,
    path: &Path,
    selection: &AssetSelection,
    max_sky_width: Option<u32>,
    render_context: Arc<RenderContext>,
) -> Result<Vec<String>, BoxedError> {
    let AssetFiles { roots, source } = AssetFiles::folders(project, engine)?;
    let types = Registries::host_types();
    // Its assets are freed when it drops, which a watcher thread would prevent.
    let registry = AssetRegistry::with_source(roots, source, None, render_context, types);
    registry.register_default_asset_types();
    registry.build_meta()?;
    registry.write_archive(path, selection, max_sky_width)
}

impl AssetRegistry {
    /// Writes the asset files of `selection`, and every other file one of them
    /// reads, such as a glTF's buffer, into one `.cxassets` file at `path`, as
    /// [`pack_assets`] says. The first root is the project's, and any other the
    /// engine's. Assets that only exist in memory are not written.
    #[doc(hidden)]
    pub fn write_archive(
        &self,
        path: &Path,
        selection: &AssetSelection,
        max_sky_width: Option<u32>,
    ) -> Result<Vec<String>, BoxedError> {
        let (files, left_out) = self.files_to_pack(selection)?;
        let mut writer = ArchiveWriter::new()?;
        for (file, PackedFile { root, meta }) in files {
            let name = file.relative_to(&self.asset_paths[root])?;
            let bytes = self
                .source
                .read(&file)
                .map_err(|err| format!("Failed to read {}: {err}", file.display()))?;
            let root = match root {
                0 => ArchiveRoot::Project,
                _ => ArchiveRoot::Engine,
            };
            let name = name.into_string();
            for (surface, mesh) in self.bake_nav_meshes(&file, &bytes)? {
                let path = baked_path(Path::new(&name), surface);
                let path = path.to_string_lossy().replace('\\', "/");
                writer.add(root, path, None, &[mesh])?;
            }
            let forms = if has_extension(&file, Skybox::file_extensions()) {
                sky_forms(&file, bytes, max_sky_width)
            } else {
                vec![bytes]
            };
            writer.add(root, name, meta, &forms)?;
        }
        let mut names: Vec<_> = left_out.iter().map(|meta| meta.main.name.clone()).collect();
        names.sort();
        let left_out = left_out.iter().flat_map(ids_and_names).collect();
        writer.finish(path, left_out)?;
        Ok(names)
    }

    /// The meshes of the static surfaces in the file `path` with the content
    /// `bytes`, when it is a scene, with the ids of the surfaces' objects.
    fn bake_nav_meshes(
        &self,
        path: &Path,
        bytes: &[u8],
    ) -> Result<Vec<(Uuid, Vec<u8>)>, BoxedError> {
        if !has_extension(path, Scene::file_extensions()) {
            return Ok(Vec::new());
        }
        let data: SceneData = match serde_json::from_slice(bytes) {
            Ok(data) => data,
            Err(err) => {
                log::warn!("Packing {} as it is: {err}", path.display());
                return Ok(Vec::new());
            }
        };
        // The game's own components are not registered here, and no mesh
        // depends on them.
        let (mut scene, _) = Scene::load(&self.registries(), data);
        let meshes: Vec<_> = NavigationContext::bake(&mut scene).collect();
        let mut baked = Vec::with_capacity(meshes.len());
        for (object, mesh) in meshes {
            let surface = label(&scene, object);
            let mesh = mesh.map_err(|err| {
                format!(
                    "Failed to generate the navigation mesh of {surface} in {}: {err}",
                    path.display()
                )
            })?;
            if mesh.is_empty() {
                log::warn!(
                    "The navigation mesh of {surface} in {} has no ground to walk on",
                    path.display()
                );
            }
            baked.push((scene.uuid(object), mesh.to_bytes()));
        }
        Ok(baked)
    }

    /// The files of `selection`: its assets in the order of
    /// [`Self::assets_on_disk`], then the other files they read. With them, the
    /// assets that stay out.
    fn files_to_pack(
        &self,
        selection: &AssetSelection,
    ) -> Result<(IndexMap<PathBuf, PackedFile>, Vec<AssetMetaData>), BoxedError> {
        let assets = self.assets_on_disk()?;
        let mut by_id: HashMap<Uuid, Vec<usize>> = HashMap::new();
        for (index, (_, meta)) in assets.values().enumerate() {
            for (id, _) in ids_and_names(meta) {
                by_id.entry(id).or_default().push(index);
            }
        }

        let mut packed = vec![false; assets.len()];
        let mut to_follow = first_used(&assets, selection)?;
        let mut other_files = IndexMap::new();
        while let Some(index) = to_follow.pop() {
            if std::mem::replace(&mut packed[index], true) {
                continue;
            }
            let (path, _) = assets.get_index(index).expect("the index is an asset's");
            for id in self.ids_in(path) {
                to_follow.extend(by_id.get(&id).into_iter().flatten());
            }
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
                if let Some(asset) = assets.get_index_of(&used) {
                    to_follow.push(asset);
                    continue;
                }
                let root = self.asset_paths.iter().position(|path| path == root);
                let root = root.expect("the root is one of the registry's");
                other_files.insert(used, PackedFile { root, meta: None });
            }
        }

        let mut files = IndexMap::new();
        let mut left_out = Vec::new();
        for ((path, (root, meta)), packed) in assets.into_iter().zip(packed) {
            if packed {
                let meta = Some(meta);
                files.insert(path, PackedFile { root, meta });
            } else {
                left_out.push(meta);
            }
        }
        files.extend(other_files);
        Ok((files, left_out))
    }

    fn assets_on_disk(&self) -> Result<AssetsOnDisk, BoxedError> {
        let mut assets = IndexMap::new();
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
                if let Some(meta) = meta {
                    assets.insert(path, (index, meta));
                }
            }
        }
        Ok(assets)
    }

    /// Every id the asset file at `path` holds when it is JSON, as scenes,
    /// prefabs, materials and every other asset type of the engine's own is. No
    /// list of those types is needed: the first bytes of any other file do not
    /// parse.
    fn ids_in(&self, path: &Path) -> Vec<Uuid> {
        let file = self.source.open(path).map(BufReader::new);
        file.ok()
            .and_then(|file| serde_json::from_reader::<_, Value>(file).ok())
            .map(|saved| saved_ids(&saved))
            .unwrap_or_default()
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

/// The places in `assets` of those in use whatever else is packed: what engine
/// code loads, what `selection` names, and by default the whole project.
fn first_used(assets: &AssetsOnDisk, selection: &AssetSelection) -> Result<Vec<usize>, BoxedError> {
    let mut used = Vec::new();
    if !selection.leave_out_project_assets {
        let files = assets.values().enumerate();
        used.extend(files.filter(|(_, (root, _))| *root == 0).map(|(i, _)| i));
    }
    for name in LOADED_BY_ENGINE {
        used.extend(named(assets, name));
    }
    for name in &selection.used {
        let before = used.len();
        used.extend(named(assets, name));
        if used.len() == before {
            return Err(format!(
                "The project uses the asset `{name}`, and no asset has that name. An asset's \
                 name is its path in the asset folder without the extension, and a folder's \
                 ends in `/`."
            )
            .into());
        }
    }
    Ok(used)
}

/// The places in `assets` of the files `name` means: those with an asset or
/// sub-asset of that name, or those below it when it ends in `/`.
fn named<'a>(assets: &'a AssetsOnDisk, name: &'a str) -> impl Iterator<Item = usize> + 'a {
    let files = assets.values().enumerate();
    let matches = move |meta: &AssetMetaData| match name.ends_with('/') {
        true => meta.main.name.starts_with(name),
        false => ids_and_names(meta).iter().any(|(_, other)| other == name),
    };
    files
        .filter(move |(_, (_, meta))| matches(meta))
        .map(|(index, _)| index)
}

/// The ids of an asset and its sub-assets, with the names they load by.
fn ids_and_names(meta: &AssetMetaData) -> Vec<LeftOutAsset> {
    let main = &meta.main;
    let inner = meta.inner.iter().map(|inner| {
        let name = AssetRegistry::sub_asset_name(&main.name, &inner.name);
        (inner.id, name)
    });
    std::iter::once((main.id, main.name.clone()))
        .chain(inner)
        .collect()
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extensions.contains(&extension))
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
