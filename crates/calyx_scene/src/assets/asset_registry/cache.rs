//! Loading and caching: the loaders registered per asset type, the cache of
//! loaded assets, background loads, the record of what a piece of work
//! loaded and the eviction it drives, in-memory assets, and the hot reload of
//! dirty assets with the dependencies that mark them dirty.

use serde::Serialize;
use std::any::TypeId;
use std::collections::{HashMap, HashSet};
use std::fs::OpenOptions;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, OnceLock};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use relative_path::RelativePathBuf;
use uuid::Uuid;

use super::{AssetData, AssetMeta, AssetRegistry};
use crate::assets::animation_graph::AnimationGraph;
use crate::assets::audio_clip::AudioClip;
use crate::assets::error::{AssetError, AssetErrorKind};
use crate::assets::import;
use crate::assets::material::Material;
use crate::assets::mesh::Mesh;
use crate::assets::post_process_profile::PostProcessProfile;
use crate::assets::skybox::Skybox;
use crate::assets::texture::Texture;
use crate::assets::{Asset, AssetHandle, LoadedAsset, LoadedAssetEntry};
use crate::input::ActionMap;
use crate::reflect::{AttributeValue, TypeInfo};
use crate::registries::Registries;
use crate::render::{AssetShaderLoader, Shader};
use crate::scene::{Prefab, Scene};
use crate::utils;
use crate::utils::TypeUuid;

/// Loads an asset file. Given the cached reference for the id, it writes the
/// new value into that reference; otherwise it returns a new reference.
type AssetLoader = Arc<
    dyn Fn(
            Registries,
            Uuid,
            &Path,
            Option<&AssetHandle<dyn Asset>>,
        ) -> Result<LoadedAssetEntry<dyn Asset>, AssetError>
        + Send
        + Sync,
>;
pub(super) type AssetCache = HashMap<Uuid, AssetHandle<dyn Asset>>;

pub(super) const HOT_RELOAD_DEBOUNCE: Duration = Duration::from_millis(75);

/// Loader registered for one asset type. Cloned out of the registry before it
/// runs, so no registry lock is held while it loads other assets.
#[derive(Clone)]
pub(super) struct AssetConstructor {
    load: AssetLoader,
    /// Makes the handle that the cache keeps. The registration sets it, so it
    /// is the host's code, also for an asset that a project assembly created.
    cache_handle: fn(AssetHandle<dyn Asset>) -> AssetHandle<dyn Asset>,
    extensions: &'static [&'static str],
    asset_name: &'static str,
}

/// How [`AssetRegistry::load_asset`] treats an asset that is already cached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoadMode {
    /// Return the cached reference when there is one.
    Load,
    /// Read the file again and write it into the cached reference.
    Reload,
}

/// Per-id loading slots: at most one thread loads a given asset id at a time.
#[derive(Default)]
pub(super) struct LoadSlots {
    state: Mutex<LoadSlotState>,
    released: Condvar,
}

/// Which thread loads each id, and which id each blocked thread waits for.
#[derive(Default)]
struct LoadSlotState {
    owners: HashMap<Uuid, ThreadId>,
    waiting: HashMap<ThreadId, Uuid>,
}

impl LoadSlotState {
    /// Whether `owner`, directly or through the threads it waits on, waits
    /// for `thread`; `thread` waiting on `owner` would then never wake.
    fn waits_for(&self, mut owner: ThreadId, thread: ThreadId) -> bool {
        for _ in 0..=self.owners.len() {
            if owner == thread {
                return true;
            }
            match self.waiting.get(&owner).and_then(|id| self.owners.get(id)) {
                Some(next) => owner = *next,
                None => return false,
            }
        }
        false
    }
}

impl LoadSlots {
    /// Waits until no other thread is loading `id`, then claims it. Fails
    /// instead of deadlocking when waiting would close a cycle: this thread
    /// already holds the slot, or the owner waits, through any chain of
    /// threads, on a slot this thread holds.
    fn acquire(&self, id: Uuid) -> Result<LoadSlotGuard<'_>, AssetError> {
        let current = std::thread::current().id();
        let mut state = self.state.lock().unwrap_or_else(|err| err.into_inner());
        loop {
            let Some(owner) = state.owners.get(&id).copied() else {
                state.waiting.remove(&current);
                state.owners.insert(id, current);
                return Ok(LoadSlotGuard { slots: self, id });
            };
            if state.waits_for(owner, current) {
                state.waiting.remove(&current);
                return Err(AssetError::LoadError.with_source(format!(
                    "asset {id} requested while a load it depends on is in progress"
                )));
            }
            state.waiting.insert(current, id);
            state = self
                .released
                .wait(state)
                .unwrap_or_else(|err| err.into_inner());
        }
    }

    /// Claims `id` unless a thread is loading it.
    pub(super) fn try_acquire(&self, id: Uuid) -> Option<LoadSlotGuard<'_>> {
        let mut state = self.state.lock().unwrap_or_else(|err| err.into_inner());
        if state.owners.contains_key(&id) {
            return None;
        }
        state.owners.insert(id, std::thread::current().id());
        Some(LoadSlotGuard { slots: self, id })
    }
}

pub(super) struct LoadSlotGuard<'a> {
    slots: &'a LoadSlots,
    id: Uuid,
}

impl Drop for LoadSlotGuard<'_> {
    fn drop(&mut self) {
        self.slots
            .state
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .owners
            .remove(&self.id);
        self.slots.released.notify_all();
    }
}

/// The ids each thread put into a registry's cache since its innermost live
/// [`AssetLoadRecord`] started. A thread without a live record has no entry.
///
/// A static and not a `thread_local!`, so a project assembly's copy of this
/// code registers no destructor that runs when the thread ends.
static LOAD_RECORDS: LazyLock<Mutex<HashMap<ThreadId, Vec<Uuid>>>> =
    LazyLock::new(Default::default);

fn load_records() -> MutexGuard<'static, HashMap<ThreadId, Vec<Uuid>>> {
    LOAD_RECORDS.lock().unwrap_or_else(|err| err.into_inner())
}

/// Records which assets the current thread puts into the registry's cache
/// while it lives: each asset a load reads from its file, and each sub-asset
/// such a load creates. An asset that was already cached is not recorded, so
/// [`AssetRegistry::evict_unheld`] given what this records only drops what
/// the recorded work loaded itself.
///
/// Loads on other threads are not recorded, background loads included.
/// Records nest: an inner record's ids are also an outer record's.
#[must_use = "a record stops recording when it is dropped"]
pub struct AssetLoadRecord {
    /// What the enclosing record had recorded when this one started.
    outer: Option<Option<Vec<Uuid>>>,
}

impl AssetLoadRecord {
    /// Starts recording the current thread's cache insertions.
    pub fn start() -> Self {
        let outer = load_records().insert(std::thread::current().id(), Vec::new());
        Self { outer: Some(outer) }
    }

    /// Stops recording and returns the ids recorded, in insertion order.
    pub fn finish(mut self) -> Vec<Uuid> {
        self.stop()
    }

    fn stop(&mut self) -> Vec<Uuid> {
        let Some(outer) = self.outer.take() else {
            return Vec::new();
        };
        let thread = std::thread::current().id();
        let mut records = load_records();
        let ids = records.remove(&thread).unwrap_or_default();
        if let Some(mut outer) = outer {
            outer.extend_from_slice(&ids);
            records.insert(thread, outer);
        }
        ids
    }

    /// Records that this thread cached `id`, when a record is live.
    fn cached(id: Uuid) {
        if let Some(ids) = load_records().get_mut(&std::thread::current().id()) {
            ids.push(id);
        }
    }
}

impl Drop for AssetLoadRecord {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Result of polling [`AssetRegistry::load_by_id_in_background`].
pub enum BackgroundLoad<A: ?Sized> {
    /// The asset is loaded and cached.
    Loaded(AssetHandle<A>),
    /// A background thread is still loading the asset.
    Loading,
    /// The last background load failed. It is retried after a change to the
    /// asset's source file.
    Failed(AssetError),
}

impl<A: ?Sized> std::fmt::Debug for BackgroundLoad<A> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Loaded(asset) => f.debug_tuple("Loaded").field(&asset.id()).finish(),
            Self::Loading => f.write_str("Loading"),
            Self::Failed(err) => f.debug_tuple("Failed").field(err).finish(),
        }
    }
}

/// The worker threads that run background loads. A worker starts the first
/// time a load needs one and then stays up until the registry is dropped;
/// loads beyond the worker count queue.
pub(super) struct LoadPool(rusty_pool::ThreadPool);

impl Default for LoadPool {
    fn default() -> Self {
        let workers = std::thread::available_parallelism()
            .map_or(4, |count| count.get())
            .clamp(1, 8);
        // Every worker is a core worker, so none times out and the keep-alive
        // is unused.
        Self(rusty_pool::ThreadPool::new_named(
            String::from("asset-load"),
            workers,
            workers,
            Duration::ZERO,
        ))
    }
}

/// Background load of one asset id that has not produced a cached asset.
#[derive(Debug, Clone)]
pub(super) enum BackgroundLoadState {
    /// A background thread is loading the asset. `source_changed` records
    /// that its source changed after the load started, so a failure of the
    /// stale load is not kept and a success of it is reloaded.
    Loading { source_changed: bool },
    /// The background load failed with this error.
    Failed(AssetError),
}

/// Error captured while hot-reloading an already loaded asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetReloadError {
    /// Asset UUID that failed to reload.
    pub id: Uuid,
    /// Source path that triggered the reload failure.
    pub path: PathBuf,
    /// Underlying reload error.
    pub error: AssetError,
}

impl AssetRegistry {
    pub(super) fn register_default_asset_types(&self) {
        self.register_asset_type::<Mesh>();
        self.register_asset_type::<Shader>();
        self.register_asset_type::<Texture>();
        self.register_asset_type::<Material>();
        self.register_asset_type::<Prefab>();
        self.register_asset_type::<Scene>();
        self.register_asset_type::<Skybox>();
        self.register_asset_type::<AnimationGraph>();
        self.register_asset_type::<ActionMap>();
        self.register_asset_type::<PostProcessProfile>();
        self.register_asset_type::<AudioClip>();
    }

    /// Writes an asset value to `path` as pretty-printed JSON.
    pub fn write_to_file<A: Asset + Serialize>(
        asset: &A,
        path: &Path,
    ) -> Result<(), std::io::Error> {
        OpenOptions::new()
            .write(true)
            .truncate(true)
            .create(true)
            .open(path)
            .and_then(|file| {
                let writer = BufWriter::new(file);
                serde_json::to_writer_pretty(writer, asset).map_err(|e| e.into())
            })
    }

    /// Persists a loaded asset back to its source file when possible.
    pub fn persist(&self, id: Uuid) -> bool {
        let Some(AssetMeta {
            path: Some(asset_path),
            ..
        }) = self.asset_meta_from_id(id)
        else {
            return false;
        };
        if self.source.is_read_only(&asset_path) {
            return false;
        }
        let asset_cache = self.asset_cache();
        let Some(asset_ref) = asset_cache.get(&id).cloned() else {
            return false;
        };
        let result = asset_ref.read().to_file(&asset_path);
        result.is_ok()
    }

    /// Loads an asset by canonical asset name.
    pub fn load<A: Asset + TypeUuid>(&self, name: &str) -> Result<AssetHandle<A>, AssetError> {
        let id = self
            .asset_id(name)
            .ok_or_else(|| AssetError::NotFound.with_source(format!("asset name `{name}`")))?;
        self.load_by_id(id)
    }

    /// Loads an asset by filesystem path.
    pub fn load_by_path<A: Asset + TypeUuid>(
        &self,
        path: &Path,
    ) -> Result<AssetHandle<A>, AssetError> {
        let id = self.asset_id_from_path(path).ok_or_else(|| {
            AssetError::NotFound
                .with_path(path)
                .with_type(A::asset_name())
        })?;
        self.load_by_id(id)
    }

    /// Returns a typed cached asset without loading it from disk.
    pub fn loaded_by_id<A: Asset + TypeUuid>(&self, id: Uuid) -> Option<AssetHandle<A>> {
        self.asset_cache()
            .get(&id)
            .and_then(|asset| asset.try_downcast::<A>())
    }

    /// How many assets the cache holds, of every type.
    pub fn loaded_count(&self) -> usize {
        self.asset_cache().len()
    }

    /// Returns every cached asset of type `A`, without loading any from disk.
    pub fn loaded_assets<A: Asset + TypeUuid>(&self) -> Vec<AssetHandle<A>> {
        self.asset_cache()
            .values()
            .filter_map(|asset| asset.try_downcast::<A>())
            .collect()
    }

    /// Reloads an asset by filesystem path, replacing the cached value.
    pub fn reload_by_path<A: Asset + TypeUuid>(
        &self,
        path: &Path,
    ) -> Result<AssetHandle<A>, AssetError> {
        let id = self.asset_id_from_path(path).ok_or_else(|| {
            AssetError::NotFound
                .with_path(path)
                .with_type(A::asset_name())
        })?;
        self.reload_by_id(id)
    }

    /// Loads an asset by filesystem path as a type-erased handle.
    pub fn load_dyn_by_path(&self, path: &Path) -> Result<AssetHandle<dyn Asset>, AssetError> {
        let id = self
            .asset_id_from_path(path)
            .ok_or_else(|| AssetError::NotFound.with_path(path))?;
        self.load_dyn_by_id(id)
    }

    /// Loads an asset by UUID as a typed handle.
    pub fn load_by_id<A: Asset + TypeUuid>(&self, id: Uuid) -> Result<AssetHandle<A>, AssetError> {
        self.load_typed(id, LoadMode::Load)
    }

    /// Reloads an asset by UUID as a typed handle. A cached asset is updated
    /// in place, so every holder of its reference sees the new value.
    pub fn reload_by_id<A: Asset + TypeUuid>(
        &self,
        id: Uuid,
    ) -> Result<AssetHandle<A>, AssetError> {
        self.load_typed(id, LoadMode::Reload)
    }

    /// Starts loading an asset by UUID on a background thread, or reports the
    /// progress of the load already started, without waiting for it. Polling
    /// again while the load runs starts no second load. A failed load is
    /// reported until the asset's source file changes, then retried.
    pub fn load_by_id_in_background<A: Asset + TypeUuid>(&self, id: Uuid) -> BackgroundLoad<A> {
        match self.load_in_background(id, Some((A::type_uuid(), A::asset_name()))) {
            BackgroundLoad::Loaded(asset) => match asset.try_downcast::<A>() {
                Some(asset) => BackgroundLoad::Loaded(asset),
                None => BackgroundLoad::Failed(
                    AssetError::TypeMismatch
                        .with_type(A::asset_name())
                        .with_source(format!("asset id {}", asset.id())),
                ),
            },
            BackgroundLoad::Loading => BackgroundLoad::Loading,
            BackgroundLoad::Failed(error) => BackgroundLoad::Failed(error),
        }
    }

    /// As [`Self::load_by_id_in_background`], for an asset of whatever type
    /// its metadata names.
    pub fn load_dyn_by_id_in_background(&self, id: Uuid) -> BackgroundLoad<dyn Asset> {
        self.load_in_background(id, None)
    }

    /// The background load behind the typed and the type-erased one.
    /// `asset_type` is the type's UUID and name; `None` uses the type in the
    /// asset's metadata.
    fn load_in_background(
        &self,
        id: Uuid,
        asset_type: Option<(Uuid, &'static str)>,
    ) -> BackgroundLoad<dyn Asset> {
        let with_type = move |error: AssetError| match asset_type {
            Some((_, name)) => error.with_type(name),
            None => error,
        };
        let id = self.resolve_asset_id(id);
        let mut loads = self
            .background_loads
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        // Checked under the lock: a finished load caches its asset before it
        // clears its entry, so the asset is cached or the entry is present.
        if let Some(asset) = self.cached_asset(id) {
            return BackgroundLoad::Loaded(asset);
        }
        if !self.asset_data().meta.contains_key(&id) {
            self.report_missing_asset(id);
            return BackgroundLoad::Failed(
                with_type(AssetError::NotFound).with_source(format!("asset id {id}")),
            );
        }
        match loads.get(&id) {
            Some(BackgroundLoadState::Loading { .. }) => return BackgroundLoad::Loading,
            Some(BackgroundLoadState::Failed(err)) => return BackgroundLoad::Failed(err.clone()),
            None => {}
        }
        let registry = self
            .asset_registry
            .upgrade()
            .expect("asset registry is always owned by its shared handle");
        loads.insert(
            id,
            BackgroundLoadState::Loading {
                source_changed: false,
            },
        );
        drop(loads);
        let queued = self.load_pool.0.try_execute(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let asset_type = asset_type.map(|(type_uuid, _)| type_uuid);
                registry
                    .load_asset(id, LoadMode::Load, asset_type)
                    .map(|_| ())
            }))
            .unwrap_or_else(|_| {
                Err(with_type(AssetError::LoadError)
                    .with_source(format!("background load of asset {id} panicked")))
            });
            registry.finish_background_load(id, result);
        });
        if queued.is_err() {
            let err = with_type(AssetError::LoadError).with_source(format!(
                "failed to queue background load of asset {id}: the load pool is shut down"
            ));
            self.finish_background_load(id, Err(err.clone()));
            return BackgroundLoad::Failed(err);
        }
        BackgroundLoad::Loading
    }

    /// Records the outcome of a background load started by
    /// [`Self::load_by_id_in_background`].
    fn finish_background_load(&self, id: Uuid, result: Result<(), AssetError>) {
        if let Err(err) = &result {
            log::warn!(
                "Background load of asset {} ({id}) failed: {err}",
                self.asset_name(id)
            );
        }
        let mut loads = self
            .background_loads
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let source_changed = matches!(
            loads.get(&id),
            Some(BackgroundLoadState::Loading {
                source_changed: true
            })
        );
        let succeeded = result.is_ok();
        match result {
            Err(err) if !source_changed => loads.insert(id, BackgroundLoadState::Failed(err)),
            _ => loads.remove(&id),
        };
        drop(loads);
        // The hot reload skipped this asset while it was uncached, so a load
        // that read the source before it changed would stay stale: mark it
        // dirty again to reload the new source.
        if succeeded && source_changed {
            self.mark_asset_dirty(id);
        }
    }

    /// Forgets the failed background load of the asset at `path`, so the next
    /// poll of it retries. A load still in flight is marked so its failure is
    /// not kept either.
    pub(super) fn clear_failed_background_load(&self, path: &Path) {
        let Some(id) = self.asset_id_from_path(path) else {
            return;
        };
        let mut loads = self
            .background_loads
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        match loads.get_mut(&id) {
            Some(BackgroundLoadState::Failed(_)) => {
                loads.remove(&id);
            }
            Some(BackgroundLoadState::Loading { source_changed }) => *source_changed = true,
            None => {}
        }
    }

    /// Loads an asset by UUID as a type-erased handle.
    pub fn load_dyn_by_id(&self, id: Uuid) -> Result<AssetHandle<dyn Asset>, AssetError> {
        self.load_asset(self.resolve_asset_id(id), LoadMode::Load, None)
    }

    fn load_typed<A: Asset + TypeUuid>(
        &self,
        id: Uuid,
        mode: LoadMode,
    ) -> Result<AssetHandle<A>, AssetError> {
        let id = self.resolve_asset_id(id);
        self.load_asset(id, mode, Some(A::type_uuid()))?
            .try_downcast::<A>()
            .ok_or_else(|| {
                AssetError::TypeMismatch
                    .with_type(A::asset_name())
                    .with_source(format!("asset id {id}"))
            })
    }

    /// The one load routine behind every load and reload. Loads the parent
    /// asset first, claims the id's loading slot so concurrent loads of one id
    /// share a single reference, and runs the type's loader with no registry
    /// lock held. `asset_type` selects the loader; `None` uses the type in the
    /// asset's metadata.
    fn load_asset(
        &self,
        id: Uuid,
        mode: LoadMode,
        asset_type: Option<Uuid>,
    ) -> Result<AssetHandle<dyn Asset>, AssetError> {
        let (meta, generation) = {
            let data = self.asset_data();
            (
                data.meta.get(&id).cloned(),
                data.generations.get(&id).map(|(generation, _)| *generation),
            )
        };
        let Some(meta) = meta else {
            self.report_missing_asset(id);
            return Err(AssetError::NotFound.with_source(format!("asset id {id}")));
        };
        if let Some(parent_id) = meta.parent {
            self.load_asset(parent_id, LoadMode::Load, None)?;
        }
        if mode == LoadMode::Load {
            if let Some(asset) = self.cached_asset(id) {
                return Ok(asset);
            }
        }

        let _slot = self.loading.acquire(id)?;
        let existing = self.cached_asset(id);
        if mode == LoadMode::Load {
            if let Some(asset) = existing {
                return Ok(asset);
            }
        }

        let type_uuid = asset_type.unwrap_or(meta.type_uuid);
        let ctor = self
            .asset_constructors()
            .get(&type_uuid)
            .cloned()
            .ok_or_else(|| {
                AssetError::NotFound.with_source(format!("constructor for type {type_uuid}"))
            })?;
        let path = meta
            .path
            .as_ref()
            .filter(|path| {
                let ext = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
                ctor.extensions.contains(&ext)
            })
            .ok_or_else(|| {
                AssetError::NotFound
                    .with_type(ctor.asset_name)
                    .with_source(format!("path for asset `{}`", meta.name))
            })?;

        log::trace!(
            "{} asset {} ({}) from {}",
            if mode == LoadMode::Load {
                "Loading"
            } else {
                "Reloading"
            },
            id,
            ctor.asset_name,
            path.display()
        );
        let LoadedAssetEntry { asset, sub_assets } =
            (ctor.load)(self.registries(), id, path, existing.as_ref())?;
        let sub_asset_count = sub_assets.len();
        {
            // Check, record sub-assets and cache under the metadata lock, so
            // a deletion that forgot this source while it loaded cannot be
            // undone here; the forgetting side drops metadata before it
            // evicts the cache. The generation catches a delete and recreate
            // at the same path.
            let mut data = self.asset_data_mut();
            let registered = data
                .meta
                .get(&id)
                .is_some_and(|current| current.path == meta.path)
                && data.generations.get(&id).map(|(generation, _)| *generation) == generation;
            let mut cache = self.asset_cache_mut();
            if !registered {
                Self::discard_stale_load_locked(&mut data, &mut cache, id, &sub_assets);
                log::info!("Discarding asset {id}: its source was removed while it loaded");
                return Err(AssetError::NotFound
                    .with_path(path)
                    .with_source(format!("asset {id} source was removed while it loaded")));
            }
            self.load_sub_asset_meta_locked(&mut data, id, sub_assets);
            if existing.is_none() {
                cache.insert(id, asset.clone());
                AssetLoadRecord::cached(id);
            }
        }
        match mode {
            LoadMode::Load => log::trace!("Loaded asset {} from {}", id, path.display()),
            LoadMode::Reload => {
                self.update_asset_dependencies(id, path);
                self.clear_reload_error(id);
                log::info!(
                    "Reloaded asset {} ({}) from {} with {} sub-assets",
                    meta.name,
                    id,
                    path.display(),
                    sub_asset_count
                );
            }
        }
        Ok(asset)
    }

    /// The type-erased handle to cache for `asset`. A handle erased here could
    /// point at the function table of the project assembly this code runs in,
    /// which a reload replaces while the asset stays cached.
    fn cache_handle<A: Asset + TypeUuid>(&self, asset: &AssetHandle<A>) -> AssetHandle<dyn Asset> {
        let handle = asset.as_asset();
        match self.asset_constructors().get(&A::type_uuid()) {
            Some(constructor) => (constructor.cache_handle)(handle),
            None => handle,
        }
    }

    /// Caches `asset`, loaded by another registry, as if this one had loaded
    /// it, so tests need not load it again.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn share_loaded<A: Asset + TypeUuid>(&self, asset: &AssetHandle<A>) {
        self.asset_cache_mut()
            .insert(asset.id(), self.cache_handle(asset));
    }

    fn cached_asset(&self, id: Uuid) -> Option<AssetHandle<dyn Asset>> {
        self.asset_cache().get(&id).cloned()
    }

    /// Drops from the cache the assets of `loaded` that nothing outside the
    /// cache holds, and returns how many it dropped. `loaded` is what an
    /// [`AssetLoadRecord`] recorded, so an asset cached before that work
    /// started is never dropped.
    ///
    /// An asset goes with its sub-assets: only a recorded asset with no
    /// parent is considered, together with its sub-assets, and a sub-asset
    /// recorded under a parent cached before is kept, since it could not be
    /// loaded again while its parent stays cached. Shaders are kept: they
    /// are shared by every material that uses them, and compiling them is
    /// the slow part of loading them.
    ///
    /// An asset that something else holds stays cached, and so does every
    /// asset it holds. The assets are taken out of the cache and their strong
    /// references dropped under the cache's lock, and those that are still
    /// alive afterwards are put back, so the check never misses a reference
    /// one evicted asset holds to another. When a parent stays alive but one
    /// of its sub-assets does not, the whole family leaves the cache, so the
    /// next load reads it again in full; its holders keep their copy.
    pub fn evict_unheld(&self, loaded: &[Uuid]) -> usize {
        let families = {
            let data = self.asset_data();
            let mut seen = HashSet::new();
            loaded
                .iter()
                .filter(|id| seen.insert(**id))
                .filter_map(|id| data.meta.get(id))
                .filter(|meta| meta.parent.is_none() && meta.type_uuid != Shader::type_uuid())
                .map(|meta| {
                    let mut members = vec![meta.id];
                    members.extend(meta.children.iter().copied());
                    (meta.id, members)
                })
                .collect::<Vec<_>>()
        };
        if families.is_empty() {
            return 0;
        }

        let mut cache = self.asset_cache_mut();
        let taken = families
            .into_iter()
            .map(|(root, members)| {
                let members = members
                    .into_iter()
                    .filter_map(|id| cache.remove(&id).map(|asset| (id, asset.downgrade())))
                    .collect::<Vec<_>>();
                (root, members)
            })
            .collect::<Vec<_>>();

        let mut evicted = 0;
        for (root, members) in taken {
            let alive = members
                .into_iter()
                .map(|(id, asset)| (id, asset.upgrade()))
                .collect::<Vec<_>>();
            let root_alive = alive
                .iter()
                .any(|(id, asset)| *id == root && asset.is_some());
            let all_alive = alive.iter().all(|(_, asset)| asset.is_some());
            if root_alive && !all_alive {
                evicted += alive.len();
                continue;
            }
            for (id, asset) in alive {
                match asset {
                    Some(asset) => {
                        cache.insert(id, asset);
                    }
                    None => evicted += 1,
                }
            }
        }
        evicted
    }

    /// Creates a new in-memory asset entry with the provided `name`.
    pub fn create<A: Asset + TypeUuid>(
        &self,
        name: String,
        value: A,
    ) -> Result<AssetHandle<A>, AssetError> {
        if self.asset_id(name.as_str()).is_some() {
            return Err(AssetError::AlreadyExists.with_source(format!("asset name `{name}`")));
        }
        let asset_name = name.clone();
        let id = utils::uuid_from_str(name.as_str());
        let asset = AssetHandle::from_id_value(id, value);
        self.upsert_in_memory_asset_meta::<A>(id, name);
        self.asset_cache_mut().insert(id, self.cache_handle(&asset));
        log::info!("Created in-memory asset {asset_name} ({id})");
        Ok(asset)
    }

    /// Creates an in-memory asset or updates an existing cached asset with the
    /// same name and type.
    pub fn create_or_update<A: Asset + TypeUuid>(
        &self,
        name: String,
        value: A,
    ) -> Result<AssetHandle<A>, AssetError> {
        let display_name = self.asset_display_name::<A>(&name);
        let path = RelativePathBuf::from(name.as_str()).normalize();
        let mut data = self.asset_data_mut();
        let id = if let Some(id) = data.names.get(&path).copied() {
            if let Some(meta) = data.meta.get(&id) {
                if meta.path.is_some() || meta.parent.is_some() {
                    return Err(
                        AssetError::AlreadyExists.with_source(format!("asset name `{name}`"))
                    );
                }
                if meta.type_uuid != A::type_uuid() {
                    return Err(AssetError::TypeMismatch
                        .with_type(A::asset_name())
                        .with_source(format!("asset name `{name}`")));
                }
            }
            id
        } else {
            utils::uuid_from_str(name.as_str())
        };

        let mut cache = self.asset_cache_mut();
        if let Some(asset_ref) = cache.get(&id).cloned() {
            let Some(asset_ref) = asset_ref.try_downcast::<A>() else {
                return Err(AssetError::TypeMismatch
                    .with_type(A::asset_name())
                    .with_source(format!("asset name `{name}`")));
            };
            {
                let mut asset = asset_ref.write();
                *asset = value;
            }
            Self::upsert_in_memory_asset_meta_locked::<A>(&mut data, id, name, display_name);
            return Ok(asset_ref);
        }

        let asset = AssetHandle::from_id_value(id, value);
        Self::upsert_in_memory_asset_meta_locked::<A>(&mut data, id, name, display_name);
        cache.insert(id, self.cache_handle(&asset));
        Ok(asset)
    }

    /// Creates or refreshes an imported sub-asset owned by `parent_id`.
    pub fn create_or_update_sub_asset<A: Asset + TypeUuid>(
        &self,
        parent_id: Uuid,
        parent_name: &str,
        local_name: &str,
        value: A,
    ) -> Result<AssetHandle<A>, AssetError> {
        let canonical_name = Self::sub_asset_name(parent_name, local_name);
        let display_name = self.asset_display_name::<A>(local_name);
        let canonical_path = RelativePathBuf::from(canonical_name.as_str()).normalize();
        let mut data = self.asset_data_mut();
        let id = if let Some(id) = data.names.get(&canonical_path).copied() {
            if let Some(meta) = data.meta.get(&id) {
                if meta.path.is_some()
                    || meta.parent.is_some_and(|existing| existing != parent_id)
                    || meta.name != local_name
                {
                    return Err(AssetError::AlreadyExists
                        .with_source(format!("asset name `{canonical_name}`")));
                }
                if meta.type_uuid != A::type_uuid() {
                    return Err(AssetError::TypeMismatch
                        .with_type(A::asset_name())
                        .with_source(format!("asset name `{canonical_name}`")));
                }
            }
            id
        } else {
            utils::uuid_from_str(canonical_name.as_str())
        };

        let mut cache = self.asset_cache_mut();
        if let Some(asset_ref) = cache.get(&id).cloned() {
            let Some(asset_ref) = asset_ref.try_downcast::<A>() else {
                return Err(AssetError::TypeMismatch
                    .with_type(A::asset_name())
                    .with_source(format!("asset name `{canonical_name}`")));
            };
            {
                let mut asset = asset_ref.write();
                *asset = value;
            }
            Self::upsert_sub_asset_meta_locked::<A>(
                &mut data,
                id,
                parent_id,
                parent_name,
                local_name,
                display_name,
            );
            return Ok(asset_ref);
        }

        let asset = AssetHandle::from_id_value(id, value);
        Self::upsert_sub_asset_meta_locked::<A>(
            &mut data,
            id,
            parent_id,
            parent_name,
            local_name,
            display_name,
        );
        cache.insert(id, self.cache_handle(&asset));
        AssetLoadRecord::cached(id);
        Ok(asset)
    }

    fn upsert_in_memory_asset_meta<A: Asset + TypeUuid>(&self, id: Uuid, name: String) {
        let display_name = self.asset_display_name::<A>(&name);
        let mut data = self.asset_data_mut();
        Self::upsert_in_memory_asset_meta_locked::<A>(&mut data, id, name, display_name);
    }

    fn upsert_in_memory_asset_meta_locked<A: Asset + TypeUuid>(
        data: &mut AssetData,
        id: Uuid,
        name: String,
        display_name: String,
    ) {
        let existing_meta = data.meta.get(&id).cloned();
        data.names
            .insert(RelativePathBuf::from(name.as_str()).normalize(), id);
        data.meta.insert(
            id,
            AssetMeta {
                id,
                type_uuid: A::type_uuid(),
                display_name,
                repeat: false,
                name,
                parent: existing_meta.as_ref().and_then(|meta| meta.parent),
                children: existing_meta
                    .as_ref()
                    .map(|meta| meta.children.clone())
                    .unwrap_or_default(),
                path: existing_meta.and_then(|meta| meta.path),
            },
        );
    }

    fn upsert_sub_asset_meta_locked<A: Asset + TypeUuid>(
        data: &mut AssetData,
        id: Uuid,
        parent_id: Uuid,
        parent_name: &str,
        local_name: &str,
        display_name: String,
    ) {
        let canonical_name = Self::sub_asset_name(parent_name, local_name);
        data.names.insert(
            RelativePathBuf::from(canonical_name.as_str()).normalize(),
            id,
        );
        data.meta.insert(
            id,
            AssetMeta {
                id,
                type_uuid: A::type_uuid(),
                display_name,
                repeat: false,
                name: local_name.to_string(),
                parent: Some(parent_id),
                children: Default::default(),
                path: None,
            },
        );
    }

    fn asset_display_name<A: TypeUuid + 'static>(&self, fallback: &str) -> String {
        let registry = self.types.load();
        let registry = registry.types();
        registry
            .type_info::<A>()
            .and_then(|info| {
                if let TypeInfo::Struct(info) = info {
                    if let Some(AttributeValue::String(str)) = info.attr("name") {
                        return Some(str.to_string());
                    }
                }
                None
            })
            .unwrap_or_else(|| fallback.to_string())
    }

    /// Loads `name` when it exists, otherwise creates it from `create_fn`.
    pub fn load_or_create<A: Asset + TypeUuid, F: FnOnce() -> A>(
        &self,
        name: &str,
        create_fn: F,
    ) -> Option<AssetHandle<A>> {
        if let Ok(asset) = self.load(name) {
            return asset.into();
        }
        let asset = create_fn();
        self.create(name.into(), asset).ok()
    }

    /// Registers a loadable asset type and its file extensions.
    pub fn register_asset_type<A: Asset + TypeUuid>(&self) {
        let type_uuid = A::type_uuid();
        let mut data = self.asset_data_mut();
        for ext in A::file_extensions() {
            data.extensions.insert(
                String::from(*ext),
                (TypeId::of::<A>(), type_uuid, A::asset_name()),
            );
        }
        self.asset_constructors_mut().insert(
            type_uuid,
            AssetConstructor {
                load: Arc::new(|assets, id, path, existing| {
                    let existing = existing
                        .map(|asset_ref| {
                            asset_ref.try_downcast::<A>().ok_or_else(|| {
                                AssetError::TypeMismatch
                                    .with_path(path)
                                    .with_type(A::asset_name())
                            })
                        })
                        .transpose()?;
                    let LoadedAsset {
                        mut asset,
                        sub_assets,
                    } = A::from_file(&assets, path)?;
                    let asset_ref = match existing {
                        Some(asset_ref) => {
                            asset.accept_reload(&asset_ref.read())?;
                            *asset_ref.write() = asset;
                            asset_ref
                        }
                        None => AssetHandle::from_id_value(id, asset),
                    };
                    Ok(LoadedAssetEntry {
                        asset: asset_ref.as_asset(),
                        sub_assets,
                    })
                }),
                cache_handle: |asset| match asset.try_downcast::<A>() {
                    Some(asset) => asset.as_asset(),
                    None => asset,
                },
                extensions: A::file_extensions(),
                asset_name: A::asset_name(),
            },
        );
    }

    /// Drops what a load whose source was forgotten while it ran left
    /// behind: the asset and its sub-assets in the cache, and the metadata
    /// and names of sub-assets the load created. Sub-assets the asset
    /// registered now under this id lists as its own are kept.
    fn discard_stale_load_locked(
        data: &mut AssetData,
        cache: &mut AssetCache,
        id: Uuid,
        sub_assets: &[Uuid],
    ) {
        cache.remove(&id);
        let kept: HashSet<Uuid> = data
            .meta
            .get(&id)
            .map(|meta| meta.children.iter().copied().collect())
            .unwrap_or_default();
        for sub_asset_id in sub_assets {
            cache.remove(sub_asset_id);
            if !kept.contains(sub_asset_id) {
                data.meta.remove(sub_asset_id);
                data.names.retain(|_, name_id| name_id != sub_asset_id);
            }
        }
    }

    pub(super) fn mark_asset_dirty(&self, id: Uuid) {
        self.asset_data_mut().dirty.insert(id, Instant::now());
    }

    pub(super) fn update_asset_dependencies(&self, id: Uuid, path: &Path) {
        if self.source.is_read_only(path) {
            return;
        }
        let mut data = self.asset_data_mut();
        for dependents in data.dependencies.values_mut() {
            dependents.remove(&id);
        }
        data.dependencies
            .retain(|_, dependents| !dependents.is_empty());
        drop(data);

        if path.extension().and_then(|ext| ext.to_str()) != Some("wgsl") {
            // A model reads files besides its own, such as a glTF's images.
            let dependencies = import::dependencies(self.source.as_ref(), path);
            let mut data = self.asset_data_mut();
            for dependency in dependencies {
                data.dependencies
                    .entry(Self::dependency_path(&dependency))
                    .or_default()
                    .insert(id);
            }
            return;
        }

        match AssetShaderLoader::new(self).dependencies(path) {
            Ok(dependencies) => {
                let mut data = self.asset_data_mut();
                for dependency in dependencies {
                    data.dependencies.entry(dependency).or_default().insert(id);
                }
            }
            Err(err) => log::warn!(
                "Failed to scan shader dependencies for {}: {}",
                path.display(),
                err
            ),
        }
    }
}

impl AssetRegistry {
    /// Applies any pending hot-reload operations whose debounce window has
    /// elapsed.
    pub fn reload_assets(&self) {
        let now = Instant::now();
        let reload_ids = {
            let mut data = self.asset_data_mut();
            let reload_ids = data
                .dirty
                .iter()
                .filter_map(|(id, dirty_at)| {
                    (now.duration_since(*dirty_at) >= HOT_RELOAD_DEBOUNCE).then_some(*id)
                })
                .collect::<Vec<_>>();
            for id in &reload_ids {
                data.dirty.remove(id);
            }
            reload_ids
        };

        for id in reload_ids {
            let (meta, generation) = {
                let data = self.asset_data();
                (
                    data.meta.get(&id).cloned(),
                    data.generations.get(&id).map(|(generation, _)| *generation),
                )
            };
            let Some(meta) = meta else {
                continue;
            };
            let Some(path) = meta.path else {
                continue;
            };
            if self.cached_asset(id).is_none() {
                continue;
            }
            log::trace!(
                "Hot-reloading asset {} ({}, type {}) from {}",
                meta.name,
                id,
                meta.type_uuid,
                path.display()
            );
            if let Err(error) = self.load_asset(id, LoadMode::Reload, None) {
                if error.kind == AssetErrorKind::Incomplete {
                    // The next write of the source marks it dirty again.
                    log::info!(
                        "Skipping hot reload of asset {} ({}) from {}: {}",
                        meta.name,
                        id,
                        path.display(),
                        error
                    );
                    continue;
                }
                log::error!(
                    "Failed to hot-reload asset {} ({}) from {}: {}",
                    meta.name,
                    id,
                    path.display(),
                    error
                );
                self.set_current_reload_error(generation, AssetReloadError { id, path, error });
            }
        }
    }

    /// Records a reload error only while the source it was read from is
    /// still registered under the same generation, so a failure of a file
    /// deleted, or deleted and recreated, during the reload is dropped.
    pub(super) fn set_current_reload_error(
        &self,
        generation: Option<u64>,
        reload_error: AssetReloadError,
    ) {
        let mut data = self.asset_data_mut();
        let id = reload_error.id;
        let current = data
            .meta
            .get(&id)
            .is_some_and(|meta| meta.path.as_ref() == Some(&reload_error.path))
            && data.generations.get(&id).map(|(generation, _)| *generation) == generation;
        if !current {
            log::info!("Dropping reload error for asset {id}: its source was removed");
            return;
        }
        data.reload_errors.retain(|error| error.id != id);
        data.reload_errors.push(reload_error);
    }

    /// Logs an error the first time something asks for an asset id no asset
    /// root registers, such as a scene's mesh whose file is missing or was left
    /// out of the package, and returns whether it did. Components resolve their
    /// asset references every frame, so each id is reported once. The nil id
    /// is an unset reference, not a missing asset.
    pub(crate) fn report_missing_asset(&self, id: Uuid) -> bool {
        static REPORTED: OnceLock<Mutex<HashSet<Uuid>>> = OnceLock::new();
        if id.is_nil() {
            return false;
        }
        let first = REPORTED
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .insert(id);
        if first {
            log::error!("{}", self.missing_asset_message(id));
        }
        first
    }

    pub(super) fn missing_asset_message(&self, id: Uuid) -> String {
        let mut left_out = self.source.left_out().iter();
        match left_out.find(|(left_out, _)| *left_out == id) {
            Some((_, name)) => format!(
                "The asset {name} ({id}) was left out of the package, because the packager found \
                 no use for it. Add it to the extra assets in the editor's settings and \
                 package the game again."
            ),
            None => format!(
                "No asset with id {id} is registered: something refers to an asset whose file is \
                 missing, so it is skipped"
            ),
        }
    }

    /// Returns the current list of asset hot-reload failures.
    pub fn reload_errors(&self) -> Vec<AssetReloadError> {
        self.asset_data().reload_errors.clone()
    }

    fn clear_reload_error(&self, id: Uuid) {
        self.asset_data_mut()
            .reload_errors
            .retain(|error| error.id != id);
    }
}

#[cfg(test)]
mod tests;
