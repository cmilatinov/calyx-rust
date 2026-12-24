//! The asset registry: the [`AssetRegistry`] and its lookups of registered
//! assets by name, path and id. Its jobs live in its submodules:
//!
//! - `cache`: loading and caching, background loads, eviction, in-memory
//!   assets and hot reload.
//! - `meta`: every `.meta` read and write, and keeping the registry in step
//!   with `.meta` files other tools change.
//! - `watcher`: the file watcher and path rooting.
//! - `builtins`: the built-in textures, meshes and default scene.

use notify::RecommendedWatcher;
use relative_path::RelativePathBuf;
use std::any::TypeId;
use std::collections::{HashMap, HashSet};
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard, Weak};
use std::thread::JoinHandle;
use std::time::Instant;
use uuid::Uuid;

use crate::assets::{engine_assets_directory, AssetSource, FolderSource, ENGINE_ASSETS_ENV};
use crate::core::SwappableSnapshot;
use crate::error::BoxedError;
use crate::registries::{Registries, TypeRegistries};
use crate::render::RenderContext;

use builtins::ColorTextureCache;
use cache::{AssetCache, AssetConstructor, BackgroundLoadState, LoadPool, LoadSlots};

pub use cache::{AssetLoadRecord, AssetReloadError, BackgroundLoad};
pub use meta::{AssetMeta, AssetMetaData};

mod builtins;
mod cache;
mod meta;
mod watcher;

#[derive(Default)]
struct AssetData {
    meta: HashMap<Uuid, AssetMeta>,
    names: HashMap<RelativePathBuf, Uuid>,
    extensions: HashMap<String, (TypeId, Uuid, &'static str)>,
    dirty: HashMap<Uuid, Instant>,
    dependencies: HashMap<PathBuf, HashSet<Uuid>>,
    reload_errors: Vec<AssetReloadError>,
    /// Registration generation and source path of each on-disk asset id. A
    /// file deleted and recreated at the same path, or an id moving to
    /// another source, keeps its id but gets a new generation.
    generations: HashMap<Uuid, (u64, PathBuf)>,
    next_generation: u64,
    /// Files the watcher reported without a `.meta`, with when it last
    /// reported each; see [`meta`].
    pending: HashMap<PathBuf, Instant>,
    /// Ids assets had before their `.meta` changed on disk to name another,
    /// with the id each moved to; see [`meta`].
    aliases: HashMap<Uuid, Uuid>,
}

/// A write lock on the registry's metadata or cache that moves the
/// registry's [`AssetRegistry::change_epoch`] on when it is released after a
/// write, and its [`AssetRegistry::meta_epoch`] too when it was taken to
/// register or forget asset files. Reading through it changes nothing.
struct ChangeGuard<'a, T> {
    guard: RwLockWriteGuard<'a, T>,
    epoch: &'a AtomicU64,
    meta_epoch: Option<&'a AtomicU64>,
    changed: bool,
}

impl<T> Deref for ChangeGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T> DerefMut for ChangeGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.changed = true;
        &mut self.guard
    }
}

impl<T> Drop for ChangeGuard<'_, T> {
    fn drop(&mut self) {
        if self.changed {
            self.epoch.fetch_add(1, Ordering::AcqRel);
            if let Some(meta_epoch) = self.meta_epoch {
                meta_epoch.fetch_add(1, Ordering::AcqRel);
            }
        }
    }
}

/// Central asset registry for metadata, loading, caching, and hot reload.
pub struct AssetRegistry {
    render_context: Arc<RenderContext>,
    asset_registry: Weak<AssetRegistry>,
    types: SwappableSnapshot<TypeRegistries>,
    asset_paths: Vec<PathBuf>,
    source: Arc<dyn AssetSource>,
    asset_cache: RwLock<AssetCache>,
    color_texture_cache: RwLock<ColorTextureCache>,
    asset_data: RwLock<AssetData>,
    /// Counts the writes to the asset metadata and cache, so a caller can
    /// keep what it resolved through the registry until the next one; see
    /// [`Self::change_epoch`].
    change_epoch: AtomicU64,
    /// Counts the writes that register, forget, rename or move asset files;
    /// see [`Self::meta_epoch`].
    meta_epoch: AtomicU64,
    /// Counts the watcher's reports of files and folders created, removed
    /// or renamed under the asset roots; see [`Self::file_change_count`].
    file_changes: AtomicU64,
    /// See [`Self::source_change_count`].
    source_changes: AtomicU64,
    asset_constructors: RwLock<HashMap<Uuid, AssetConstructor>>,
    loading: LoadSlots,
    background_loads: Mutex<HashMap<Uuid, BackgroundLoadState>>,
    load_pool: LoadPool,
    watcher_thread: OnceLock<JoinHandle<()>>,
    /// Keeps the file watcher of a full registry alive; it is only held,
    /// never read. Test registries watch nothing and hold none, so they use
    /// no OS watcher (inotify instances on Linux are a small per-user pool).
    #[allow(dead_code)]
    watcher: Option<RecommendedWatcher>,
}

impl AssetRegistry {
    /// Creates a full asset registry rooted at `root_path` and the engine's
    /// own assets, found by [`engine_assets_directory`].
    pub fn new(
        root_path: impl Into<PathBuf>,
        render_context: Arc<RenderContext>,
        types: SwappableSnapshot<TypeRegistries>,
    ) -> Result<Arc<Self>, BoxedError> {
        let asset_paths = Self::asset_roots(&root_path.into(), &engine_assets_directory())?;
        let (watcher, watcher_rx) = Self::watch_roots(&asset_paths)?;
        let registry_ref = Arc::new_cyclic(|weak| {
            let mut registry: Self = Self {
                render_context,
                asset_registry: weak.clone(),
                types,
                asset_paths,
                source: Arc::new(FolderSource),
                asset_cache: Default::default(),
                color_texture_cache: Default::default(),
                asset_data: Default::default(),
                change_epoch: Default::default(),
                meta_epoch: Default::default(),
                file_changes: Default::default(),
                source_changes: Default::default(),
                asset_constructors: Default::default(),
                loading: Default::default(),
                background_loads: Default::default(),
                load_pool: Default::default(),
                watcher_thread: OnceLock::new(),
                watcher: Some(watcher),
            };
            registry.register_default_asset_types();
            registry
                .build_meta()
                .expect("failed to build asset metadata");
            registry
        });
        let watcher_thread = Self::spawn_watcher_thread(registry_ref.clone(), watcher_rx);
        let _ = registry_ref.watcher_thread.set(watcher_thread);
        Ok(registry_ref)
    }

    /// The canonical asset roots of a project and the engine. In a package
    /// both are the same folder, which is then the only root.
    fn asset_roots(project: &Path, engine: &Path) -> Result<Vec<PathBuf>, BoxedError> {
        let project = dunce::canonicalize(project).map_err(Box::new)?;
        let engine = dunce::canonicalize(engine).map_err(|error| {
            format!(
                "engine assets not found at {} ({error}); outside a package, set {ENGINE_ASSETS_ENV} to the calyx-rust assets folder",
                engine.display()
            )
        })?;
        let mut roots = vec![project, engine];
        roots.dedup();
        Ok(roots)
    }
}

impl AssetRegistry {
    /// Creates a test registry with one asset root and no file-watcher thread.
    pub fn new_test(
        root_path: impl Into<PathBuf>,
        render_context: Arc<RenderContext>,
        types: SwappableSnapshot<TypeRegistries>,
    ) -> Arc<Self> {
        let path = root_path.into();
        Arc::new_cyclic(|weak| Self {
            render_context,
            asset_registry: weak.clone(),
            types,
            asset_paths: vec![path],
            source: Arc::new(FolderSource),
            asset_cache: Default::default(),
            color_texture_cache: Default::default(),
            asset_data: Default::default(),
            change_epoch: Default::default(),
            meta_epoch: Default::default(),
            file_changes: Default::default(),
            source_changes: Default::default(),
            asset_constructors: Default::default(),
            loading: Default::default(),
            background_loads: Default::default(),
            load_pool: Default::default(),
            watcher_thread: OnceLock::new(),
            watcher: None,
        })
    }
}

impl AssetRegistry {
    /// Creates a test registry backed by multiple asset roots.
    pub fn new_test_with_assets(
        asset_paths: Vec<PathBuf>,
        render_context: Arc<RenderContext>,
        types: SwappableSnapshot<TypeRegistries>,
    ) -> Arc<Self> {
        Self::new_test_with_source(asset_paths, Arc::new(FolderSource), render_context, types)
    }

    /// Creates a test registry over the asset roots `asset_paths` of `source`.
    pub(crate) fn new_test_with_source(
        asset_paths: Vec<PathBuf>,
        source: Arc<dyn AssetSource>,
        render_context: Arc<RenderContext>,
        types: SwappableSnapshot<TypeRegistries>,
    ) -> Arc<Self> {
        Arc::new_cyclic(|weak| {
            let mut r = Self {
                render_context,
                asset_registry: weak.clone(),
                types,
                asset_paths,
                source,
                asset_cache: Default::default(),
                color_texture_cache: Default::default(),
                asset_data: Default::default(),
                change_epoch: Default::default(),
                meta_epoch: Default::default(),
                file_changes: Default::default(),
                source_changes: Default::default(),
                asset_constructors: Default::default(),
                loading: Default::default(),
                background_loads: Default::default(),
                load_pool: Default::default(),
                watcher_thread: OnceLock::new(),
                watcher: None,
            };
            r.register_default_asset_types();
            r.build_meta().expect("failed to build asset metadata");
            r
        })
    }
}
impl AssetRegistry {
    /// Returns the primary project asset root.
    pub fn root_path(&self) -> &PathBuf {
        &self.asset_paths[0]
    }

    /// Returns all asset roots searched by the registry.
    pub fn asset_paths(&self) -> &Vec<PathBuf> {
        &self.asset_paths
    }

    /// Where the files of the asset roots are read from. Asset types read
    /// their file and the files it refers to through this.
    pub fn source(&self) -> &Arc<dyn AssetSource> {
        &self.source
    }

    /// Returns the asset UUID for `name`, if known.
    pub fn asset_id(&self, name: &str) -> Option<Uuid> {
        let path = RelativePathBuf::from(name).normalize();
        self.asset_data().names.get(&path).copied()
    }

    /// Returns the canonical asset name for `id`.
    pub fn asset_name(&self, id: Uuid) -> String {
        self.asset_meta_from_id(id)
            .map(|meta| meta.name.clone())
            .unwrap_or_default()
    }

    /// Resolves a canonical asset name from a filesystem path.
    pub fn asset_name_from_path(&self, path: &Path) -> Option<String> {
        self.asset_id_from_path(path).map(|id| self.asset_name(id))
    }

    /// Resolves an asset UUID from a filesystem path.
    pub fn asset_id_from_path(&self, path: &Path) -> Option<Uuid> {
        let root_path = self.owning_asset_root(path)?;
        let name = Self::relative_asset_path(root_path, path).ok()?;
        self.asset_data().names.get(&name).copied()
    }

    /// Returns metadata for the asset named `name`.
    pub fn asset_meta(&self, name: &str) -> Option<AssetMeta> {
        let id = self.asset_id(name)?;
        self.asset_meta_from_id(id)
    }

    /// Returns metadata for the asset at `path`.
    pub fn asset_meta_from_path(&self, path: &Path) -> Option<AssetMeta> {
        self.asset_id_from_path(path)
            .and_then(|id| self.asset_meta_from_id(id))
    }

    /// Returns metadata for the asset UUID `id`.
    pub fn asset_meta_from_id(&self, id: Uuid) -> Option<AssetMeta> {
        self.asset_data().meta.get(&id).cloned()
    }

    /// Whether `id` names an asset, by the id it has now or one it had
    /// before.
    pub(crate) fn is_registered(&self, id: Uuid) -> bool {
        let id = self.resolve_asset_id(id);
        self.asset_data().meta.contains_key(&id)
    }

    /// Returns the source path for `id` when its extension matches
    /// `extensions`.
    pub fn asset_path(&self, id: Uuid, extensions: &[&str]) -> Option<PathBuf> {
        let meta = self.asset_meta_from_id(id)?;
        let path = meta.path?;
        let ext = path
            .extension()
            .map_or("", |ext| ext.to_str().unwrap_or(""));
        if extensions.contains(&ext) {
            Some(path)
        } else {
            None
        }
    }

    /// Whether the file at `path` is an asset: its extension names a
    /// registered asset type. Only an asset file gets a `.meta`.
    fn is_asset_file(&self, path: &Path) -> bool {
        path.extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| self.asset_type_uuid_from_ext(ext).is_some())
    }

    /// Returns the registered asset type UUID for a file extension.
    pub fn asset_type_uuid_from_ext(&self, ext: &str) -> Option<Uuid> {
        self.asset_data()
            .extensions
            .get(ext)
            .map(|(_, uuid, _)| *uuid)
    }

    /// Searches metadata entries by display name and optional asset type.
    pub fn search_assets(
        &self,
        search_term: &str,
        asset_type: Option<Uuid>,
        list: &mut Vec<AssetMeta>,
    ) {
        list.clear();
        let search_term = search_term.to_lowercase();
        // TODO: Case insensitive and word by word filter
        for meta in self.asset_data().meta.values() {
            if (asset_type.is_none() || Some(meta.type_uuid) == asset_type)
                && meta
                    .display_name
                    .to_lowercase()
                    .contains(search_term.as_str())
            {
                list.push((*meta).clone());
            }
        }
    }
}

impl AssetRegistry {
    fn asset_data(&self) -> RwLockReadGuard<'_, AssetData> {
        self.asset_data.read().unwrap()
    }

    /// A write lock on the metadata for bookkeeping that leaves the asset
    /// files' registrations alone: dirty marks, reload errors, dependencies,
    /// waiting files, and the sub-assets and in-memory assets a load
    /// records. It moves only [`Self::change_epoch`].
    fn asset_data_mut(&self) -> ChangeGuard<'_, AssetData> {
        ChangeGuard {
            guard: self.asset_data.write().unwrap(),
            epoch: &self.change_epoch,
            meta_epoch: None,
            changed: false,
        }
    }

    /// A write lock on the metadata to register, forget, rename or move
    /// asset files. It moves [`Self::meta_epoch`] as well as
    /// [`Self::change_epoch`].
    fn asset_meta_mut(&self) -> ChangeGuard<'_, AssetData> {
        ChangeGuard {
            guard: self.asset_data.write().unwrap(),
            epoch: &self.change_epoch,
            meta_epoch: Some(&self.meta_epoch),
            changed: false,
        }
    }

    fn asset_cache(&self) -> RwLockReadGuard<'_, AssetCache> {
        self.asset_cache.read().unwrap()
    }

    fn asset_cache_mut(&self) -> ChangeGuard<'_, AssetCache> {
        ChangeGuard {
            guard: self.asset_cache.write().unwrap(),
            epoch: &self.change_epoch,
            meta_epoch: None,
            changed: false,
        }
    }

    /// A counter that moves on whenever an asset is registered, forgotten,
    /// loaded, reloaded, renamed or evicted: any write to the metadata or the
    /// cache. While it holds still, resolving an asset id gives the same
    /// reference, or the same failure, as last time, so callers that resolve
    /// many references every frame can keep their results until it moves.
    pub fn change_epoch(&self) -> u64 {
        self.change_epoch.load(Ordering::Acquire)
    }

    /// A counter that moves on whenever an asset file is registered,
    /// forgotten, renamed or moved, or its `.meta` gives it another id: a
    /// write to which files are assets and which ids they have. Loading,
    /// reloading or evicting an asset leaves it alone, and so do the
    /// sub-assets a load records, so a listing of the asset folders that
    /// resolves each file to its asset stays current while it and
    /// [`Self::file_change_count`] hold still.
    pub fn meta_epoch(&self) -> u64 {
        self.meta_epoch.load(Ordering::Acquire)
    }

    /// A counter that moves on whenever the watcher reports a file or folder
    /// created, removed or renamed under the asset roots, whether or not it
    /// is an asset. While it holds still, a listing of the asset folders is
    /// current.
    pub fn file_change_count(&self) -> u64 {
        self.file_changes.load(Ordering::Acquire)
    }

    /// A counter that moves on whenever the watcher reports a file or folder
    /// created, written, removed or renamed under the asset roots, whether
    /// or not the asset is loaded. While it holds still, no asset's source
    /// changed on disk, so what was read from the sources, such as a
    /// thumbnail's source version, is current.
    pub fn source_change_count(&self) -> u64 {
        self.source_changes.load(Ordering::Acquire)
    }

    fn asset_constructors(&self) -> RwLockReadGuard<'_, HashMap<Uuid, AssetConstructor>> {
        self.asset_constructors.read().unwrap()
    }

    fn asset_constructors_mut(&self) -> RwLockWriteGuard<'_, HashMap<Uuid, AssetConstructor>> {
        self.asset_constructors.write().unwrap()
    }

    /// The registries this asset registry belongs to, which asset
    /// constructors take, for code that builds GPU assets at run time, such
    /// as a texture gameplay draws into.
    pub fn registries(&self) -> Registries {
        Registries::from_parts(
            self.render_context.clone(),
            self.asset_registry
                .upgrade()
                .expect("asset registry is always owned by its shared handle"),
            self.types.clone(),
        )
    }
}

#[cfg(test)]
mod tests;
