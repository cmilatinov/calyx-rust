//! The file watcher and path rooting: watching the asset roots, turning the
//! watcher's events into registrations, dirty marks and forgotten assets, and
//! resolving which root holds a path and the name a file has under it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

use notify::event::ModifyKind;
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use path_absolutize::Absolutize;
use relative_path::RelativePathBuf;
use uuid::Uuid;

use super::{meta, AssetRegistry};
use crate::assets::error::AssetError;
use crate::error::BoxedError;

/// The events the watcher of the asset roots reports.
type WatcherEvents = Receiver<notify::Result<Event>>;

impl AssetRegistry {
    /// Starts watching each of `asset_paths` recursively. The watcher reports
    /// to the receiver it returns until it is dropped.
    pub(super) fn watch_roots(
        asset_paths: &[PathBuf],
    ) -> Result<(RecommendedWatcher, WatcherEvents), BoxedError> {
        let (tx, watcher_rx) = std::sync::mpsc::channel();
        let mut watcher = RecommendedWatcher::new(tx, Config::default()).map_err(Box::new)?;
        for path in asset_paths.iter() {
            log::info!("Watching asset root {}", path.display());
            watcher
                .watch(path, RecursiveMode::Recursive)
                .map_err(Box::new)?;
        }
        Ok((watcher, watcher_rx))
    }

    /// Spawns the thread that hands each of the watcher's events to
    /// `registry`, and registers the created files whose `.meta` wait has
    /// passed, until the watcher is dropped.
    pub(super) fn spawn_watcher_thread(
        registry: Arc<Self>,
        watcher_rx: WatcherEvents,
    ) -> JoinHandle<()> {
        std::thread::spawn(move || loop {
            match watcher_rx.recv_timeout(meta::SETTLE_POLL) {
                Ok(Ok(event)) => registry.recv_notify_event(event),
                Ok(Err(_)) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            registry.register_settled_files(Instant::now());
        })
    }
}

impl AssetRegistry {
    #[doc(hidden)]
    pub fn recv_notify_event(&self, event: Event) {
        log::trace!("Received asset notification: {:?}", event.kind);
        let paths_iter = Self::notify_event_paths(&event);
        if matches!(
            event.kind,
            EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
        ) {
            self.source_changes.fetch_add(1, Ordering::AcqRel);
        }
        if matches!(
            event.kind,
            EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))
        ) {
            self.file_changes.fetch_add(1, Ordering::AcqRel);
        }
        match event.kind {
            EventKind::Create(_) => {
                for file in paths_iter {
                    self.register_created_file(file);
                }
            }
            // A file written to a temporary file and renamed onto its path,
            // as scenes and prefabs are saved, arrives as a rename. Onto a
            // path no asset holds yet, it is a new file.
            EventKind::Modify(ModifyKind::Name(_)) => {
                for file in paths_iter {
                    if self.asset_id_from_path(file).is_some() {
                        self.mark_path_dirty(file);
                    } else {
                        self.register_created_file(file);
                    }
                }
            }
            EventKind::Modify(_) => {
                for file in paths_iter {
                    self.touch_pending_file(file);
                    self.mark_path_dirty(file);
                }
            }
            EventKind::Remove(_) => {
                // A deleted folder arrives as one extensionless path that
                // `notify_event_paths` drops, so forget by path prefix here.
                for removed in event.paths.iter().filter(|path| !path.exists()) {
                    self.forget_pending_under(removed);
                    self.forget_assets_under(removed);
                    self.mark_dependents_dirty(removed);
                }
                for file in paths_iter {
                    if file.is_file() {
                        log::trace!(
                            "Treating removal notification for existing path as replacement: {}",
                            file.display()
                        );
                        self.mark_path_dirty(file);
                        continue;
                    }
                    // Only an asset file has a `.meta`. One beside a deleted
                    // file of another type belongs to a same-stem asset.
                    if !self.is_asset_file(file) {
                        continue;
                    }
                    Self::remove_meta_file(file);
                }
            }
            _ => {}
        }
        // A `.meta` written or changed by another tool names the asset's id.
        if matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_)) {
            for meta_path in event
                .paths
                .iter()
                .filter(|path| path.extension().is_some_and(|ext| ext == "meta") && path.is_file())
            {
                self.sync_meta_file(meta_path);
            }
        }
        // Only events that can change the source retry a failed load; an
        // access event, such as the loader opening its own source, cannot.
        if matches!(
            event.kind,
            EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
        ) {
            for file in Self::notify_event_paths(&event) {
                self.clear_failed_background_load(file);
            }
        }
    }

    /// Registers the file the watcher reported as new, warning when it lies
    /// outside every asset root or its metadata cannot be built.
    fn register_created_file(&self, file: &Path) {
        // A file an asset already read, but found missing, is new to it too.
        self.mark_dependents_dirty(file);
        let Some(asset_path) = self.owning_asset_root(file) else {
            log::warn!(
                "Ignoring created file outside every asset root: {}",
                file.display()
            );
            return;
        };
        if !self.is_asset_file(file) {
            log::trace!("Ignoring created file of no asset type: {}", file.display());
            return;
        }
        // A tool writing a file and its `.meta` may write the `.meta` second;
        // wait for it rather than hand out a generated id.
        if self.defer_created_file_without_meta(file) {
            return;
        }
        if let Err(err) = self.build_asset_meta(asset_path, file, &file.with_extension("meta")) {
            log::warn!(
                "Failed to build asset metadata for {}: {}",
                file.display(),
                err
            );
        }
    }

    /// Whether `path` lies inside an asset root, so the registry can hold the
    /// file at it. `path` need not exist; a relative path is taken from the
    /// working directory.
    pub fn is_in_asset_root(&self, path: &Path) -> bool {
        self.rooted_path(path).is_some()
    }

    /// Registers the asset file at `path` right away, without waiting for the
    /// watcher to report it, and returns its id. A registered file keeps its
    /// id. A writer that opens the file it just wrote registers it here
    /// first, since the watcher reports a file on its own thread, later.
    pub fn register_file(&self, path: &Path) -> Result<Uuid, AssetError> {
        let not_found = || AssetError::NotFound.with_path(path);
        let (root, path) = self
            .rooted_path(path)
            .ok_or_else(|| not_found().with_source("the file is outside every asset root"))?;
        if let Some(id) = self.asset_id_from_path(&path) {
            return Ok(id);
        }
        if self.source.is_read_only(&path) {
            return Err(not_found().with_source("the asset root is read-only"));
        }
        self.build_asset_meta(root, &path, &path.with_extension("meta"))
            .map_err(|err| AssetError::LoadError.with_path(&path).with_source(err))?;
        // The writer registered it, so it no longer waits for a `.meta`.
        self.asset_data_mut().pending.remove(&path);
        self.asset_id_from_path(&path).ok_or_else(not_found)
    }

    /// The deepest asset root holding `path`, and `path` spelled from that
    /// root as the registry stores it. Both sides are compared in normalized
    /// form, so a root or file named through an 8.3 short name, a symlink or
    /// another letter case still matches. `None` when no root holds `path`.
    pub(super) fn rooted_path(&self, path: &Path) -> Option<(&Path, PathBuf)> {
        let path = Self::normalized_path(path)?;
        self.asset_paths
            .iter()
            .filter_map(|root| {
                let normalized_root = Self::normalized_path(root)?;
                let rest = path.strip_prefix(&normalized_root).ok()?;
                Some((normalized_root.components().count(), root, root.join(rest)))
            })
            .max_by_key(|(depth, ..)| *depth)
            .map(|(_, root, path)| (root.as_path(), path))
    }

    /// `path` canonical when it exists, else made absolute against the working
    /// directory below its canonical nearest existing ancestor.
    fn normalized_path(path: &Path) -> Option<PathBuf> {
        Self::canonical_through_ancestor(path, |path| dunce::canonicalize(path))
    }

    /// `path` passed through `canonicalize` when it exists. Otherwise its
    /// nearest existing ancestor is, and the missing rest is appended to it,
    /// so the path matches the canonical path it gets once created.
    fn canonical_through_ancestor(
        path: &Path,
        canonicalize: impl Fn(&Path) -> std::io::Result<PathBuf>,
    ) -> Option<PathBuf> {
        if let Ok(path) = canonicalize(path) {
            return Some(path);
        }
        let absolute = path.absolutize().ok()?.into_owned();
        let mut existing = absolute.as_path();
        let mut rest = Vec::new();
        while !existing.exists() {
            rest.push(existing.file_name()?.to_os_string());
            existing = existing.parent()?;
        }
        let mut normalized = canonicalize(existing).ok()?;
        normalized.extend(rest.iter().rev());
        Some(normalized)
    }

    fn notify_event_paths(event: &Event) -> impl Iterator<Item = &PathBuf> {
        event
            .paths
            .iter()
            .filter(|f| {
                if let EventKind::Remove(_) = event.kind {
                    true
                } else {
                    f.is_file()
                }
            })
            .filter_map(|f| {
                f.extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| (ext, f))
            })
            .filter_map(|(ext, f)| {
                if matches!(ext, "meta" | "tmp") {
                    None
                } else {
                    Some(f)
                }
            })
    }

    /// Returns the asset root that contains `path`, preferring the deepest
    /// root when roots nest.
    pub(super) fn owning_asset_root(&self, path: &Path) -> Option<&Path> {
        self.asset_paths
            .iter()
            .filter(|root| path.starts_with(root))
            .max_by_key(|root| root.components().count())
            .map(PathBuf::as_path)
    }

    /// Drops the in-memory metadata, names, dirty marks, reload errors and
    /// dependency entries of every asset whose source file is `path` or lies below it,
    /// and of their sub-assets. Assets are matched by their stored source
    /// path, not by name, so a same-name asset in another root survives and
    /// is registered again under any name the forgotten asset held.
    fn forget_assets_under(&self, path: &Path) {
        let mut ids: HashSet<Uuid> = HashSet::new();
        for meta in self.asset_data().meta.values() {
            if meta.path.as_deref().is_some_and(|p| p.starts_with(path)) {
                ids.insert(meta.id);
                ids.extend(meta.children.iter().copied());
            }
        }
        if ids.is_empty() {
            return;
        }
        let freed = self.drop_asset_ids(&ids);
        self.register_sources_named(&freed);
        log::info!("Forgot deleted assets under {}", path.display());
    }

    /// Drops the in-memory metadata, names, dirty marks, reload errors,
    /// generations, dependency entries and cached values of `ids`, and
    /// returns the names they held. Holders keep their own refs.
    pub(super) fn drop_asset_ids(&self, ids: &HashSet<Uuid>) -> HashSet<RelativePathBuf> {
        let mut data = self.asset_meta_mut();
        let freed: HashSet<RelativePathBuf> = data
            .names
            .iter()
            .filter(|(_, id)| ids.contains(id))
            .map(|(name, _)| name.clone())
            .collect();
        data.meta.retain(|id, _| !ids.contains(id));
        data.names.retain(|_, id| !ids.contains(id));
        data.dirty.retain(|id, _| !ids.contains(id));
        data.reload_errors.retain(|error| !ids.contains(&error.id));
        data.generations.retain(|id, _| !ids.contains(id));
        for dependents in data.dependencies.values_mut() {
            dependents.retain(|dependent| !ids.contains(dependent));
        }
        data.dependencies
            .retain(|_, dependents| !dependents.is_empty());

        drop(data);
        // Evict cached values too: a recreated file often gets the same
        // path-derived id and must load fresh. Holders keep their own refs.
        self.asset_cache_mut().retain(|id, _| !ids.contains(id));
        freed
    }

    /// Registers again, from disk, every asset file in any root whose name
    /// is in `names`. A same-name file in another root can be hidden by the
    /// forgotten asset, sometimes under the same generated id, so only a
    /// rescan of the roots finds it.
    fn register_sources_named(&self, names: &HashSet<RelativePathBuf>) {
        for name in names {
            for root in &self.asset_paths {
                let Some(dir) = name.to_path(root).parent().map(Path::to_path_buf) else {
                    continue;
                };
                let Ok(entries) = std::fs::read_dir(&dir) else {
                    continue;
                };
                for candidate in entries.filter_map(|entry| entry.ok().map(|e| e.path())) {
                    // The same files `build_meta` registers at startup.
                    if !self.is_asset_file(&candidate) || !candidate.is_file() {
                        continue;
                    }
                    if self.owning_asset_root(&candidate) != Some(root.as_path())
                        || Self::relative_asset_path(root, &candidate).ok().as_ref() != Some(name)
                    {
                        continue;
                    }
                    if let Err(err) =
                        self.build_asset_meta(root, &candidate, &candidate.with_extension("meta"))
                    {
                        log::warn!(
                            "Failed to build asset metadata for {}: {}",
                            candidate.display(),
                            err
                        );
                    }
                }
            }
        }
    }

    fn mark_path_dirty(&self, path: &Path) {
        if let Some(id) = self.asset_id_from_path(path) {
            log::trace!(
                "Marking asset {} dirty after change to {}",
                id,
                path.display()
            );
            self.mark_asset_dirty(id);
        }
        self.mark_dependents_dirty(path);
    }

    /// Marks dirty every asset whose load reads the file at `path`, or a
    /// file beneath it when it is a folder, such as a shader including it or
    /// a model reading it as an image. A deleted folder arrives as one event
    /// for the folder alone.
    fn mark_dependents_dirty(&self, path: &Path) {
        let dependency_path = Self::dependency_path(path);
        let dependent_ids: HashSet<Uuid> = self
            .asset_data()
            .dependencies
            .iter()
            .filter(|(dependency, _)| dependency.starts_with(&dependency_path))
            .flat_map(|(_, dependents)| dependents.iter().copied())
            .collect();
        for id in dependent_ids {
            log::trace!(
                "Marking dependent asset {} dirty after change to {}",
                id,
                path.display()
            );
            self.mark_asset_dirty(id);
        }
    }

    /// The key `path` has in the dependencies: its canonical path, in the
    /// [`std::fs::canonicalize`] form that shader includes are keyed by. A
    /// file that does not exist yet goes through its nearest existing
    /// ancestor, so it keys the same once it and its folders are created.
    pub(super) fn dependency_path(path: &Path) -> PathBuf {
        Self::canonical_through_ancestor(path, |path| std::fs::canonicalize(path))
            .unwrap_or_else(|| path.to_path_buf())
    }

    /// Returns `path` relative to `asset_path` without its extension, or an
    /// error when `path` is not inside `asset_path`.
    pub(super) fn relative_asset_path(
        asset_path: &Path,
        path: &Path,
    ) -> Result<RelativePathBuf, BoxedError> {
        let relative = path.strip_prefix(asset_path).map_err(|_| {
            format!(
                "{} is not inside asset root {}",
                path.display(),
                asset_path.display()
            )
        })?;
        Ok(RelativePathBuf::from_path(relative)
            .map_err(Box::new)?
            .normalize()
            .with_extension(""))
    }
}

#[cfg(test)]
mod tests;
