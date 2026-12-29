//! `.meta` files: every read and write of them, building the registry's
//! metadata from them, and keeping the registry in step with `.meta` files
//! that tools other than the editor write while it runs, such as an
//! importer, a version control checkout or a sync.
//!
//! Two rules hold together:
//!
//! - A file the watcher reports without a `.meta` waits [`CREATED_FILE_SETTLE`]
//!   for one before the registry generates its own. The file is not
//!   registered while it waits, so its generated id is never handed out
//!   before the window ends.
//! - A `.meta` on disk is the record of an asset's id. The registry never
//!   rewrites the id of one that exists, and re-reads one that changes: when
//!   it names another id, the asset is re-keyed under that id, and the id it
//!   had resolves to the new one for the rest of the session.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs::OpenOptions;
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use path_absolutize::Absolutize;
use relative_path::{PathExt, RelativePath, RelativePathBuf};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{AssetData, AssetRegistry, ChangeGuard};
use crate::assets::error::AssetError;
use crate::assets::texture::Texture;
use crate::error::BoxedError;
use crate::utils;

/// Serialized metadata for one asset entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetMeta {
    /// Stable asset UUID.
    pub id: Uuid,
    /// Canonical asset name relative to an asset root.
    pub name: String,
    /// User-facing display name.
    pub display_name: String,
    /// Asset type UUID resolved from the file extension.
    pub type_uuid: Uuid,
    /// Whether an image file's texture repeats outside the coordinates 0 to 1
    /// instead of clamping to its edges. Other assets ignore it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeat: bool,
    #[serde(skip)]
    /// Parent asset UUID when this metadata entry describes a sub-asset.
    pub parent: Option<Uuid>,
    #[serde(skip)]
    /// Child asset UUIDs when this entry owns sub-assets.
    pub children: Vec<Uuid>,
    #[serde(skip)]
    /// Absolute source path for the asset file.
    pub path: Option<PathBuf>,
}

/// On-disk metadata bundle for one asset file and its sub-assets.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetMetaData {
    /// Primary asset metadata entry.
    pub(super) main: AssetMeta,
    /// Metadata for any sub-assets stored under the main asset.
    pub(super) inner: Vec<AssetMeta>,
}

impl AssetMetaData {
    /// Names the asset `name`, its file's location under its owning root,
    /// which may differ from the stored name: an older scan may have used an
    /// outer root. Child names may carry the stored name as a legacy prefix,
    /// so it is stripped from them first.
    fn rename(&mut self, name: &RelativePath) {
        for child in self.inner.iter_mut() {
            child.name = AssetRegistry::local_sub_asset_name(&self.main.name, &child.name);
        }
        self.main.name = name.to_string();
    }
}

impl AssetRegistry {
    /// Rebuilds metadata for every asset file under every asset root.
    pub fn build_meta(&self) -> Result<(), BoxedError> {
        let mut built_count = 0usize;
        for asset_path in &self.asset_paths {
            for path in self.source.paths(asset_path)? {
                // Only a file of a registered asset type gets a `.meta`.
                if !self.is_asset_file(&path) {
                    continue;
                }
                if self.owning_asset_root(&path) != Some(asset_path.as_path()) {
                    // A deeper root owns this file; its own pass registers it.
                    continue;
                }
                let meta_path = path.with_extension("meta");
                if let Err(err) = self.build_asset_meta(asset_path, &path, &meta_path) {
                    log::warn!(
                        "Failed to build asset metadata for {}: {}",
                        path.display(),
                        err
                    );
                } else {
                    built_count += 1;
                }
            }
        }
        log::info!("Built metadata for {built_count} assets");
        Ok(())
    }

    pub(super) fn build_asset_meta(
        &self,
        asset_path: &Path,
        path: &Path,
        meta_path: &Path,
    ) -> Result<(), BoxedError> {
        // An asset is typed by its extension. Checked before anything is
        // written, so a file without one gets no `.meta`.
        let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
            return Err(format!("{} has no file extension to type it by", path.display()).into());
        };
        // Resolved before a new `.meta` is written, so the file records the
        // real type, and a file of no registered type gets none.
        let Some(type_uuid) = self.asset_type_uuid_from_ext(ext) else {
            return Err(format!(
                "{} has no registered asset type for its `.{ext}` extension",
                path.display()
            )
            .into());
        };
        let name_path = Self::relative_asset_path(asset_path, path)?;
        // The asset this name resolves to now, captured before the metadata
        // read below replaces it, in case this file takes over its id.
        let previous = {
            let data = self.asset_data();
            data.names
                .get(&name_path)
                .and_then(|id| data.meta.get(id))
                .filter(|meta| meta.parent.is_none())
                .cloned()
        };
        let mut meta = if let Some(meta) = self.source.meta(path)? {
            self.register_meta(asset_path, meta_path, meta)?.main
        } else {
            let meta = Self::generated_meta(asset_path, path, type_uuid)?;
            // A `.meta` another tool wrote since the check above wins.
            if self.source.is_read_only(path) || Self::write_new_meta_file(meta_path, &meta)? {
                meta.main
            } else {
                let meta = Self::read_meta_file(meta_path)?;
                self.register_meta(asset_path, meta_path, meta)?.main
            }
        };
        meta.type_uuid = type_uuid;
        meta.path = Some(match path.absolutize().map_err(Box::new)? {
            Cow::Borrowed(p) => p.to_path_buf(),
            Cow::Owned(p) => p,
        });
        let id = meta.id;
        let source = meta.path.clone().unwrap_or_default();
        let mut data = self.asset_meta_mut();
        let children = meta.children.clone();
        data.meta.insert(id, meta);
        data.names.insert(name_path.clone(), id);
        // Only a new registration gets a new generation: forgetting an asset
        // drops its generation, so a delete and recreate counts as new, and
        // so does the id moving to another source, while a create event for
        // a still-registered file must not make in-flight loads of it stale.
        let moved = data
            .generations
            .get(&id)
            .is_some_and(|(_, previous)| *previous != source);
        if moved || !data.generations.contains_key(&id) {
            data.next_generation += 1;
            let generation = data.next_generation;
            data.generations.insert(id, (generation, source));
        }
        if moved {
            // The previous source's sub-assets that this source does not
            // also define belong to a file no longer registered here.
            let stale_children: HashSet<Uuid> = previous
                .filter(|previous| previous.id == id)
                .map(|previous| {
                    previous
                        .children
                        .into_iter()
                        .filter(|child| !children.contains(child))
                        .collect()
                })
                .unwrap_or_default();
            data.meta
                .retain(|meta_id, _| !stale_children.contains(meta_id));
            // Names the previous source gave this id and its sub-assets, as
            // when the file moved along with its `.meta`, no longer apply.
            data.names.retain(|name, name_id| {
                let ours = *name_id == id || children.contains(name_id);
                !stale_children.contains(name_id)
                    && (!ours || *name == name_path || name.starts_with(&name_path))
            });
            data.dirty
                .retain(|dirty_id, _| !stale_children.contains(dirty_id));
            // A reload error described the previous source.
            data.reload_errors
                .retain(|error| error.id != id && !stale_children.contains(&error.id));
            // Cached values were read from the previous source.
            let mut cache = self.asset_cache_mut();
            cache.remove(&id);
            for child in children.iter().chain(&stale_children) {
                cache.remove(child);
            }
        }
        drop(data);
        self.update_asset_dependencies(id, path);
        log::trace!("Built asset metadata for {}", path.display());
        Ok(())
    }

    /// The metadata of the asset file `path` below `asset_path` when no
    /// `.meta` gives it any: an id made from its path, and no sub-assets.
    fn generated_meta(
        asset_path: &Path,
        path: &Path,
        type_uuid: Uuid,
    ) -> Result<AssetMetaData, BoxedError> {
        let display_name = path
            .file_stem()
            .and_then(|f| f.to_str())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let relative_path = path.relative_to(asset_path).map_err(Box::new)?;
        Ok(AssetMetaData {
            main: AssetMeta {
                id: utils::uuid_from_str(relative_path.as_str()),
                type_uuid,
                name: relative_path.with_extension("").to_string(),
                display_name,
                repeat: false,
                parent: None,
                children: Default::default(),
                path: None,
            },
            inner: Default::default(),
        })
    }

    /// The ids, names and types the asset file `path` below `asset_path`
    /// registers with, without registering it. `None` for a file of no
    /// registered asset type.
    pub(super) fn meta_to_pack(
        &self,
        asset_path: &Path,
        path: &Path,
    ) -> Result<Option<AssetMetaData>, BoxedError> {
        let ext = path.extension().and_then(|ext| ext.to_str());
        let Some(type_uuid) = ext.and_then(|ext| self.asset_type_uuid_from_ext(ext)) else {
            return Ok(None);
        };
        let Some(mut meta) = self.source.meta(path)? else {
            return Self::generated_meta(asset_path, path, type_uuid).map(Some);
        };
        meta.rename(&Self::relative_asset_path(asset_path, path)?);
        meta.main.type_uuid = type_uuid;
        Ok(Some(meta))
    }

    /// Imports the model at `path`, and returns what its `.meta` holds with
    /// every sub-asset the import made. The `.meta` on disk may list none, for
    /// a model never opened, or those of an older version of the file.
    pub(super) fn imported_model_meta(&self, path: &Path) -> Result<AssetMetaData, AssetError> {
        let id = self.load_dyn_by_path(path)?.id();
        let data = self.asset_data();
        let meta = data.meta.get(&id);
        let meta = meta.ok_or_else(|| AssetError::NotFound.with_path(path))?;
        Ok(Self::meta_with_sub_assets(&data, meta, &meta.children))
    }

    pub(super) fn sub_asset_name(parent_name: &str, local_name: &str) -> String {
        let mut path = RelativePathBuf::from(parent_name).normalize();
        path.push(local_name);
        path.normalize().to_string()
    }

    fn local_sub_asset_name(parent_name: &str, child_name: &str) -> String {
        let parent_name = RelativePathBuf::from(parent_name).normalize().to_string();
        let child_name = RelativePathBuf::from(child_name).normalize().to_string();
        child_name
            .strip_prefix(parent_name.as_str())
            .and_then(|local| local.strip_prefix('/'))
            .unwrap_or(child_name.as_str())
            .to_string()
    }

    /// Registers the ids and names `meta` gives the asset `meta_path`
    /// belongs to, under the asset root `asset_path`, and its sub-assets.
    fn register_meta(
        &self,
        asset_path: &Path,
        meta_path: &Path,
        mut meta: AssetMetaData,
    ) -> Result<AssetMetaData, BoxedError> {
        let name_path = Self::relative_asset_path(asset_path, meta_path)?;
        meta.rename(&name_path);
        let mut data = self.asset_meta_mut();
        meta.main.children = meta.inner.iter().map(|m| m.id).collect();
        data.meta.insert(meta.main.id, meta.main.clone());
        data.names.insert(name_path, meta.main.id);
        for child in meta.inner.iter_mut() {
            child.parent = Some(meta.main.id);
            let name = Self::sub_asset_name(&meta.main.name, &child.name);
            data.meta.insert(child.id, child.clone());
            data.names
                .insert(RelativePathBuf::from(name.as_str()).normalize(), child.id);
        }
        Ok(meta)
    }

    /// Writes `meta` to `meta_path`, leaving the file untouched when it
    /// already holds the same content in either line-ending style. A changed
    /// file keeps the line endings it had, so a checkout's CRLF files (git's
    /// `core.autocrlf`) stay CRLF and only the changed lines differ. It also
    /// keeps its last line end, or goes on without one.
    ///
    /// A `.meta` naming another asset id is left as it is: another tool
    /// wrote it, and the watcher re-reads it and re-keys the asset.
    fn write_meta_file(&self, meta_path: &Path, meta: &AssetMetaData) -> Result<(), BoxedError> {
        if let Some(on_disk) = Self::meta_names_another_id(meta_path, meta.main.id) {
            log::info!(
                "Keeping {}: it names asset id {}, not {}",
                meta_path.display(),
                on_disk,
                meta.main.id
            );
            return Ok(());
        }
        let mut content = serde_json::to_string_pretty(meta).map_err(Box::new)?;
        let existing = std::fs::read(meta_path).ok();
        if existing.as_deref().is_some_and(|it| it.ends_with(b"\n")) {
            content.push('\n');
        }
        let crlf = match existing.as_deref() {
            Some(existing) => {
                if Self::normalize_line_endings(existing) == content.as_bytes() {
                    return Ok(());
                }
                existing.windows(2).any(|pair| pair == b"\r\n")
            }
            None => false,
        };
        let content = if crlf {
            content.replace('\n', "\r\n")
        } else {
            content
        };
        std::fs::write(meta_path, content).map_err(Box::new)?;
        Ok(())
    }

    fn normalize_line_endings(bytes: &[u8]) -> Vec<u8> {
        let mut normalized = Vec::with_capacity(bytes.len());
        let mut iter = bytes.iter().peekable();
        while let Some(&byte) = iter.next() {
            if byte == b'\r' && iter.peek() == Some(&&b'\n') {
                continue;
            }
            normalized.push(byte);
        }
        normalized
    }

    /// Makes the texture of the image file `id` repeat or clamp outside the
    /// coordinates 0 to 1, in its `.meta` and, when it is loaded, at once.
    pub fn set_texture_repeat(&self, id: Uuid, repeat: bool) -> Result<(), BoxedError> {
        // Locked while it writes, so a load that ends now does not write the
        // old setting back.
        let mut data = self.asset_meta_mut();
        let mut meta = data.meta.get(&id).cloned().ok_or("no such asset")?;
        let path = meta.path.clone().ok_or("the asset has no file")?;
        if self.source.is_read_only(&path) {
            return Err(format!("{} is read-only", path.display()).into());
        }
        meta.repeat = repeat;
        let on_disk = Self::meta_with_sub_assets(&data, &meta, &meta.children);
        self.write_meta_file(&path.with_extension("meta"), &on_disk)?;
        data.meta.insert(id, meta);
        drop(data);
        self.apply_texture_repeat(id, &path, repeat);
        Ok(())
    }

    /// Gives the loaded texture `id` the setting its metadata has now.
    fn apply_texture_repeat(&self, id: Uuid, path: &Path, repeat: bool) {
        // A background load may have read the old setting: it loads again.
        self.clear_failed_background_load(path);
        if let Some(texture) = self.loaded_by_id::<Texture>(id) {
            texture.write().set_repeat(repeat);
        }
    }

    /// What the `.meta` of the model `main` holds when `sub_assets` are its
    /// sub-assets, registered in `data`.
    fn meta_with_sub_assets(
        data: &AssetData,
        main: &AssetMeta,
        sub_assets: &[Uuid],
    ) -> AssetMetaData {
        let inner = sub_assets
            .iter()
            .filter_map(|id| data.meta.get(id).cloned());
        AssetMetaData {
            main: main.clone(),
            inner: inner.collect(),
        }
    }

    pub(super) fn load_sub_asset_meta_locked(
        &self,
        data: &mut AssetData,
        id: Uuid,
        sub_assets: Vec<Uuid>,
    ) {
        if let Some(parent_meta) = data.meta.get(&id) {
            if let Some(path) = parent_meta
                .path
                .as_ref()
                .filter(|path| !self.source.is_read_only(path))
            {
                let meta_path = path.with_extension("meta");
                let meta = Self::meta_with_sub_assets(data, parent_meta, &sub_assets);
                if let Err(err) = self.write_meta_file(&meta_path, &meta) {
                    log::warn!(
                        "Failed to write asset metadata for {}: {}",
                        meta_path.display(),
                        err
                    );
                }
            }
        }
        for child_id in &sub_assets {
            if let Some(child_meta) = data.meta.get_mut(child_id) {
                child_meta.parent = Some(id);
            }
        }
        if let Some(parent_meta) = data.meta.get_mut(&id) {
            parent_meta.children = sub_assets;
        }
    }
}

/// How long a file created without a `.meta` waits for one to appear before
/// the registry generates its own. A tool writing a file and then its `.meta`
/// does so well inside it; each write to the waiting file restarts it.
pub(crate) const CREATED_FILE_SETTLE: Duration = Duration::from_millis(500);

/// How often the watcher thread registers the files whose window passed.
pub(super) const SETTLE_POLL: Duration = Duration::from_millis(100);

impl AssetRegistry {
    /// Holds a file the watcher reported without a `.meta` until its `.meta`
    /// appears or [`CREATED_FILE_SETTLE`] passes. Reporting it again restarts
    /// its window.
    pub(super) fn defer_created_file(&self, file: &Path) {
        log::trace!("Waiting for the .meta of {}", file.display());
        self.asset_data_mut()
            .pending
            .insert(file.to_path_buf(), Instant::now());
    }

    /// Defers `file`, as [`Self::defer_created_file`] does, when it has no
    /// `.meta` and is not registered, and returns whether it did.
    pub(super) fn defer_created_file_without_meta(&self, file: &Path) -> bool {
        let meta_path = file.with_extension("meta");
        if !meta_path.exists() && !self.is_registered_at(file) {
            self.defer_created_file(file);
            return true;
        }
        false
    }

    /// Removes the `.meta` beside the deleted asset file `file`.
    pub(super) fn remove_meta_file(file: &Path) {
        let meta_path = file.with_extension("meta");
        match std::fs::remove_file(&meta_path) {
            Ok(()) => log::info!("Removed asset metadata {}", meta_path.display()),
            Err(err) => log::warn!(
                "Failed to remove asset metadata {}: {}",
                meta_path.display(),
                err
            ),
        }
    }

    /// Restarts the window of `file` when it waits for its `.meta`, as a
    /// tool still writing it reports it again.
    pub(super) fn touch_pending_file(&self, file: &Path) {
        if let Some(seen) = self.asset_data_mut().pending.get_mut(file) {
            *seen = Instant::now();
        }
    }

    /// Stops waiting for the files at or below a deleted `path`.
    pub(super) fn forget_pending_under(&self, path: &Path) {
        self.asset_data_mut()
            .pending
            .retain(|file, _| !file.starts_with(path));
    }

    /// Whether `file` was created without a `.meta` and still waits for one.
    #[cfg(test)]
    pub(crate) fn is_pending_file(&self, file: &Path) -> bool {
        self.asset_data().pending.contains_key(file)
    }

    /// Registers each file created without a `.meta` that has waited out
    /// [`CREATED_FILE_SETTLE`] by `now`, generating its `.meta` unless one
    /// appeared meanwhile.
    pub(crate) fn register_settled_files(&self, now: Instant) {
        let settled: Vec<PathBuf> = {
            let mut data = self.asset_data_mut();
            if data.pending.is_empty() {
                return;
            }
            let settled: Vec<PathBuf> = data
                .pending
                .iter()
                .filter(|(_, seen)| now.saturating_duration_since(**seen) >= CREATED_FILE_SETTLE)
                .map(|(file, _)| file.clone())
                .collect();
            for file in &settled {
                data.pending.remove(file);
            }
            settled
        };
        for file in settled {
            if !file.is_file() || self.is_registered_at(&file) {
                continue;
            }
            let Some(root) = self.owning_asset_root(&file) else {
                continue;
            };
            match self.build_asset_meta(root, &file, &file.with_extension("meta")) {
                // Its create and write events came while it had no id, so
                // they could not retry a failed load of the id it has now.
                Ok(()) => self.clear_failed_background_load(&file),
                Err(err) => log::warn!(
                    "Failed to build asset metadata for {}: {}",
                    file.display(),
                    err
                ),
            }
        }
    }

    /// Brings the registry in line with the `.meta` at `meta_path`, which
    /// was just written or changed: registers its waiting asset file under
    /// the id it names, or re-keys the registered asset when the id differs.
    /// A `.meta` naming the id the asset has changes only whether a texture
    /// repeats and which ids its sub-assets get, and one the registry wrote
    /// changes nothing.
    pub(super) fn sync_meta_file(&self, meta_path: &Path) {
        let Some(root) = self.owning_asset_root(meta_path) else {
            return;
        };
        let extensions: Vec<String> = self.asset_data().extensions.keys().cloned().collect();
        for ext in extensions {
            let file = meta_path.with_extension(ext);
            if file.is_file() {
                self.sync_asset_with_meta(root, &file, meta_path);
            }
        }
    }

    fn sync_asset_with_meta(&self, root: &Path, file: &Path, meta_path: &Path) {
        let registered = self
            .asset_meta_from_path(file)
            .filter(|meta| meta.path.as_deref() == Some(file));
        let Some(registered) = registered else {
            // Waiting for this `.meta`, or registering failed on an earlier,
            // partly written one.
            match self.build_asset_meta(root, file, meta_path) {
                Ok(()) => {
                    self.asset_data_mut().pending.remove(file);
                    self.clear_failed_background_load(file);
                    log::debug!(
                        "Registered {} from its .meta {}",
                        file.display(),
                        meta_path.display()
                    );
                }
                // A `.meta` still being written; its next write retries.
                Err(err) => log::debug!("Cannot read {} yet: {}", meta_path.display(), err),
            }
            return;
        };
        let mut on_disk = match Self::read_meta_file(meta_path) {
            Ok(meta) => meta,
            Err(err) => {
                log::debug!("Cannot read {} yet: {}", meta_path.display(), err);
                return;
            }
        };
        if on_disk.main.id != registered.id {
            self.rekey_asset(root, file, meta_path, registered);
            return;
        }
        on_disk.rename(RelativePath::new(&registered.name));
        self.take_listed_ids(&registered, on_disk.inner);
        if on_disk.main.repeat != registered.repeat {
            let repeat = on_disk.main.repeat;
            if let Some(meta) = self.asset_meta_mut().meta.get_mut(&registered.id) {
                meta.repeat = repeat;
            }
            self.apply_texture_repeat(registered.id, file, repeat);
        }
    }

    /// Takes the ids that a tool `listed` in the `.meta` for sub-assets of the
    /// model `parent`. The tool writes them before the model, so the model's
    /// reload finds them instead of making up others.
    ///
    /// - A new sub-asset gets the id it is listed under.
    /// - One that the model lost before, and that is back under another id, gets
    ///   that one, and its old id resolves to it.
    /// - One that is listed under a new name keeps its id, unless another
    ///   sub-asset has that name and does not leave it.
    ///
    /// Every other sub-asset keeps the id it has. While a thread imports the
    /// model it is making sub-assets, so only new names get an id then.
    fn take_listed_ids(&self, parent: &AssetMeta, listed: Vec<AssetMeta>) {
        let name_of = |local: &str| {
            RelativePathBuf::from(Self::sub_asset_name(&parent.name, local)).normalize()
        };
        let is_known = |data: &AssetData, id: &Uuid| {
            let meta = data.meta.get(id);
            meta.is_some_and(|meta| meta.parent == Some(parent.id))
        };
        let slot = self.loading.try_acquire(parent.id);
        // The ids that lost sub-assets left under listed names, and the listed ones.
        let mut lost = Vec::new();
        if slot.is_some() {
            let data = self.asset_data();
            let children = data.meta.get(&parent.id).map(|parent| &parent.children);
            for child in &listed {
                let Some(old) = data.names.get(&name_of(&child.name)) else {
                    continue;
                };
                let is_lost = is_known(&data, old) && children.is_some_and(|it| !it.contains(old));
                let is_free = is_known(&data, &child.id) || !data.meta.contains_key(&child.id);
                if *old != child.id && is_lost && is_free {
                    lost.push((*old, child.id));
                }
            }
        }
        if !lost.is_empty() {
            self.drop_asset_ids(&lost.iter().map(|(old, _)| *old).collect());
        }

        let mut data = self.asset_meta_mut();
        let (mut known, new): (Vec<_>, Vec<_>) = listed
            .into_iter()
            .partition(|child| data.meta.contains_key(&child.id));
        // The renamed ones first, since a new one may have the name they leave.
        if slot.is_some() {
            known.retain(|child| is_known(&data, &child.id));
            for child in &known {
                Self::add_child_locked(&mut data, parent.id, child.id);
            }
            Self::rename_children_locked(&mut data, known, name_of);
        }
        for mut child in new {
            let name = name_of(&child.name);
            if data.names.contains_key(&name) {
                continue;
            }
            child.parent = Some(parent.id);
            Self::add_child_locked(&mut data, parent.id, child.id);
            data.names.insert(name, child.id);
            data.meta.insert(child.id, child);
        }
        for (old, new) in lost {
            Self::add_alias_locked(&mut data.aliases, old, new);
        }
    }

    /// Gives the sub-assets `listed` the names they are listed under, which
    /// `name_of` spells in full. They move together, so one can take the name
    /// that another leaves, and two can swap theirs. One whose new name stays
    /// taken keeps the name it has.
    fn rename_children_locked(
        data: &mut ChangeGuard<AssetData>,
        listed: Vec<AssetMeta>,
        name_of: impl Fn(&str) -> RelativePathBuf,
    ) {
        let mut renames: Vec<(RelativePathBuf, RelativePathBuf, AssetMeta)> = Vec::new();
        for child in listed {
            let Some(meta) = data.meta.get(&child.id) else {
                continue;
            };
            let (old, new) = (name_of(&meta.name), name_of(&child.name));
            let mut others = renames.iter();
            if old != new && others.all(|(_, name, other)| *name != new && other.id != child.id) {
                renames.push((old, new, child));
            }
        }
        // One that stays keeps its name taken, so another may have to stay too.
        loop {
            let count = renames.len();
            let leaving: HashSet<_> = renames.iter().map(|(.., child)| child.id).collect();
            renames.retain(|(_, new, _)| {
                let owner = data.names.get(new);
                owner.is_none_or(|owner| leaving.contains(owner))
            });
            if renames.len() == count {
                break;
            }
        }
        for (old, _, child) in &renames {
            if data.names.get(old) == Some(&child.id) {
                data.names.remove(old);
            }
        }
        for (_, new, child) in renames {
            data.names.insert(new, child.id);
            if let Some(meta) = data.meta.get_mut(&child.id) {
                meta.name = child.name;
                meta.display_name = child.display_name;
            }
        }
    }

    /// Lists `child` under `parent`, unless it is there.
    fn add_child_locked(data: &mut ChangeGuard<AssetData>, parent: Uuid, child: Uuid) {
        let meta = data.meta.get(&parent);
        if meta.is_some_and(|parent| !parent.children.contains(&child)) {
            if let Some(parent) = data.meta.get_mut(&parent) {
                parent.children.push(child);
            }
        }
    }

    /// Moves the asset at `file` from the id it is registered under to the
    /// one its `.meta` names. Its cached value, read under the old id, is
    /// evicted, so the next load reads it under the new one; a holder of the
    /// old reference keeps its value. The old id, and each sub-asset's the
    /// new `.meta` lists under another id, resolve to the new ones, so a
    /// reference saved with them still loads; a sub-asset it does not list
    /// keeps its id under the new parent.
    fn rekey_asset(&self, root: &Path, file: &Path, meta_path: &Path, old: AssetMeta) {
        let old_children: Vec<AssetMeta> = {
            let data = self.asset_data();
            old.children
                .iter()
                .filter_map(|child| data.meta.get(child).cloned())
                .collect()
        };
        let mut ids: HashSet<Uuid> = old.children.iter().copied().collect();
        ids.insert(old.id);
        self.drop_asset_ids(&ids);
        if let Err(err) = self.build_asset_meta(root, file, meta_path) {
            log::warn!(
                "Failed to re-read asset metadata {}: {}",
                meta_path.display(),
                err
            );
            // Register it once its `.meta` reads again, or generate one.
            self.defer_created_file(file);
            return;
        }
        let Some(new) = self.asset_meta_from_path(file) else {
            return;
        };
        let mut moves = vec![(old.id, new.id)];
        let mut data = self.asset_meta_mut();
        for mut old_child in old_children {
            let new_child = new.children.iter().copied().find(|child| {
                data.meta
                    .get(child)
                    .is_some_and(|meta| meta.name == old_child.name)
            });
            match new_child {
                Some(new_child) if new_child != old_child.id => {
                    moves.push((old_child.id, new_child));
                }
                Some(_) => {}
                // The new `.meta` does not list it, as a tool's that leaves
                // sub-assets to the import: keep it under the new parent, so
                // loading it by id still loads the model that recreates it.
                None => {
                    let name = Self::sub_asset_name(&new.name, &old_child.name);
                    old_child.parent = Some(new.id);
                    data.names.insert(
                        RelativePathBuf::from(name.as_str()).normalize(),
                        old_child.id,
                    );
                    if let Some(parent) = data.meta.get_mut(&new.id) {
                        parent.children.push(old_child.id);
                    }
                    data.meta.insert(old_child.id, old_child);
                }
            }
        }
        for (from, to) in moves {
            Self::add_alias_locked(&mut data.aliases, from, to);
        }
        drop(data);
        log::info!(
            "Re-keyed asset {} from {} to {}: its .meta {} names another id",
            new.name,
            old.id,
            new.id,
            meta_path.display()
        );
    }

    /// Points `from` at `to`, and every id that pointed at `from` at `to`
    /// too, so each alias names the id an asset has now, however many times
    /// it was re-keyed.
    fn add_alias_locked(aliases: &mut HashMap<Uuid, Uuid>, from: Uuid, to: Uuid) {
        for target in aliases.values_mut() {
            if *target == from {
                *target = to;
            }
        }
        aliases.insert(from, to);
        // `to` is registered again, as when a `.meta` changes back.
        aliases.remove(&to);
    }

    /// The id an asset re-keyed from `id` has now, or `id` itself. A
    /// registered id is never redirected.
    pub(super) fn resolve_asset_id(&self, id: Uuid) -> Uuid {
        let data = self.asset_data();
        if data.meta.contains_key(&id) {
            return id;
        }
        data.aliases.get(&id).copied().unwrap_or(id)
    }

    /// Whether the registry holds an asset whose source is `file` itself,
    /// not a same-name file in another root.
    pub(super) fn is_registered_at(&self, file: &Path) -> bool {
        self.asset_meta_from_path(file)
            .is_some_and(|meta| meta.path.as_deref() == Some(file))
    }

    /// Parses the `.meta` at `meta_path` without registering anything.
    pub(in crate::assets) fn read_meta_file(meta_path: &Path) -> Result<AssetMetaData, BoxedError> {
        let file = std::fs::File::open(meta_path).map_err(Box::new)?;
        Ok(serde_json::from_reader(BufReader::new(file)).map_err(Box::new)?)
    }

    /// Writes a generated `.meta` only where none exists, so one another tool
    /// wrote since the registry looked is never replaced. `false` when one
    /// exists.
    pub(super) fn write_new_meta_file(
        meta_path: &Path,
        meta: &AssetMetaData,
    ) -> Result<bool, BoxedError> {
        let content = serde_json::to_string_pretty(meta).map_err(Box::new)?;
        let mut file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(meta_path)
        {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
            Err(err) => return Err(Box::new(err)),
        };
        file.write_all(content.as_bytes()).map_err(Box::new)?;
        Ok(true)
    }

    /// The id the `.meta` at `meta_path` names when it is not `id`, so
    /// writing `id` over it would replace another tool's id.
    pub(super) fn meta_names_another_id(meta_path: &Path, id: Uuid) -> Option<Uuid> {
        Self::read_meta_file(meta_path)
            .ok()
            .map(|meta| meta.main.id)
            .filter(|on_disk| *on_disk != id)
    }
}

#[cfg(test)]
mod tests;
