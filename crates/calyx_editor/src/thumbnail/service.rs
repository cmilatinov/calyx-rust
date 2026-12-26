use super::cache::ThumbnailCache;
use super::generator::ThumbnailGenerator;
use super::handle::{thumbnail_view, ThumbnailHandle};
use super::pipeline::*;
use super::*;
use std::any::Any;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::MutexGuard;

pub struct ThumbnailService {
    pub(super) shared: Arc<ThumbnailShared>,
    worker: Option<JoinHandle<()>>,
}

pub(super) struct ThumbnailShared {
    pub(super) state: Mutex<ThumbnailState>,
    wake: Condvar,
    /// Signalled when a job that builds a scene finishes, for
    /// [`ThumbnailService::pause_scene_jobs`].
    scene_job_done: Condvar,
    state_poisoned: AtomicBool,
    /// Moves on whenever a thumbnail texture is stored or dropped or a
    /// request fails, so a UI that keeps what it drew can tell when to ask
    /// again; see [`ThumbnailShared::revision`].
    revision: AtomicU64,
}

impl ThumbnailShared {
    /// A counter that moves on whenever what a finished request draws can
    /// change: a texture stored or dropped, a request failed, the cache
    /// cleared. A request still loading changes without it.
    pub(super) fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    fn bump_revision(&self) {
        self.revision.fetch_add(1, Ordering::AcqRel);
    }
}

#[derive(Default)]
pub(super) struct ThumbnailState {
    pub(super) pipeline: ThumbnailPipeline,
    /// The last request made for each asset the UI asked for.
    known: HashMap<Uuid, KnownSource>,
    /// The assets whose source version the worker has to find out.
    source_checks: Vec<(Uuid, ThumbnailPriority)>,
    textures: HashMap<ThumbnailKey, RenderTarget>,
    pub(super) render_settings: ThumbnailRenderSettings,
    pub(super) cache_epoch: u64,
    /// Whether the project assemblies are loaded. Jobs that need them, see
    /// [`ThumbnailRequest::needs_project_assemblies`], stay queued until then.
    project_assemblies_loaded: bool,
    /// Live [`SceneJobsPaused`] guards. While any is held, no job that
    /// builds a scene starts.
    scene_job_pauses: usize,
    /// Whether the worker is running a job that builds a scene. Cleared
    /// only once that scene is dropped.
    scene_job_in_progress: bool,
    invalidate_cache: bool,
    stop: bool,
}

/// What an asset's thumbnail was last made from.
struct KnownSource {
    /// The asset sources when the worker looked.
    stamp: SourceStamp,
    /// `None` for an asset without a thumbnail.
    request: Option<ThumbnailRequest>,
}

/// The state of all asset sources: the registry's source change count, file
/// change count and metadata epoch. While it holds still, no asset has a new
/// source version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SourceStamp([u64; 3]);

impl SourceStamp {
    pub(super) fn of(registry: &AssetRegistry) -> Self {
        Self([
            registry.source_change_count(),
            registry.file_change_count(),
            registry.meta_epoch(),
        ])
    }
}

enum ThumbnailWorkerCommand {
    CheckSource {
        asset_id: Uuid,
        priority: ThumbnailPriority,
    },
    Generate {
        job: ThumbnailJob,
        render_settings: ThumbnailRenderSettings,
        cache_epoch: u64,
    },
    InvalidateCache,
}

impl Default for ThumbnailService {
    fn default() -> Self {
        Self::with_render_settings(ThumbnailRenderSettings::default())
    }
}

impl ThumbnailService {
    pub fn with_render_settings(render_settings: ThumbnailRenderSettings) -> Self {
        Self {
            shared: Arc::new(ThumbnailShared {
                state: Mutex::new(ThumbnailState {
                    render_settings: render_settings.sanitized(),
                    ..Default::default()
                }),
                wake: Condvar::new(),
                scene_job_done: Condvar::new(),
                state_poisoned: AtomicBool::new(false),
                revision: AtomicU64::new(0),
            }),
            worker: None,
        }
    }

    pub fn render_settings(&self) -> ThumbnailRenderSettings {
        lock_thumbnail_state(&self.shared).render_settings
    }

    pub fn set_render_settings(&mut self, render_settings: ThumbnailRenderSettings) {
        let render_settings = render_settings.sanitized();
        let mut state = lock_thumbnail_state(&self.shared);
        if state.render_settings == render_settings {
            return;
        }

        state.render_settings = render_settings;
        state.cache_epoch = state.cache_epoch.wrapping_add(1);
        state.pipeline = ThumbnailPipeline::default();
        state.textures.clear();
        drop(state);
        self.shared.bump_revision();
        self.shared.wake.notify_one();
    }

    pub fn invalidate_cache(&mut self) {
        let mut state = lock_thumbnail_state(&self.shared);
        state.cache_epoch = state.cache_epoch.wrapping_add(1);
        state.invalidate_cache = true;
        state.pipeline = ThumbnailPipeline::default();
        state.textures.clear();
        drop(state);
        self.shared.bump_revision();
        self.shared.wake.notify_one();
    }

    /// Returns a cloneable handle UI code uses to request thumbnails.
    pub fn handle(&self) -> ThumbnailHandle {
        ThumbnailHandle::new(self.shared.clone())
    }

    pub fn request(
        &mut self,
        request: ThumbnailRequest,
        priority: ThumbnailPriority,
    ) -> ThumbnailStatus {
        request_thumbnail(&self.shared, request, priority)
    }

    pub fn status(&self, key: ThumbnailKey) -> ThumbnailStatus {
        lock_thumbnail_state(&self.shared).pipeline.status(key)
    }

    pub fn texture_id(&self, key: ThumbnailKey) -> Option<egui::TextureId> {
        thumbnail_texture_id(&self.shared, key)
    }

    pub fn process(&mut self, context: &Registries, _render_state: &RenderState) {
        self.ensure_worker(context.clone());
    }

    /// Tells the service whether the project assemblies are loaded. Scene
    /// thumbnails wait in the queue until they are, then render.
    pub fn set_project_assemblies_loaded(&mut self, loaded: bool) {
        let mut state = lock_thumbnail_state(&self.shared);
        if state.project_assemblies_loaded == loaded {
            return;
        }
        state.project_assemblies_loaded = loaded;
        drop(state);
        if loaded {
            self.shared.wake.notify_one();
        }
    }

    /// Holds back every job that builds a scene, and waits for the one in
    /// progress, if any, to drop its scene. A worker's scene holds component
    /// storages whose code is in the project assembly, and the scene manager
    /// cannot suspend it, so the assembly is replaced only while the returned
    /// guard is held. Dropping the guard lets those jobs start again.
    pub fn pause_scene_jobs(&self) -> SceneJobsPaused {
        pause_scene_jobs(&self.shared)
    }

    fn ensure_worker(&mut self, context: Registries) {
        if self
            .worker
            .as_ref()
            .is_some_and(|worker| !worker.is_finished())
        {
            return;
        }
        if let Some(worker) = self.worker.take() {
            if worker.join().is_err() {
                log::warn!("Thumbnail generation worker exited with a panic");
            }
        }

        let shared = self.shared.clone();
        let render_settings = self.render_settings();
        self.worker = Some(
            thread::Builder::new()
                .name("thumbnail-generator".into())
                .spawn(move || thumbnail_worker_loop(shared, context, render_settings))
                .expect("failed to spawn thumbnail generation worker"),
        );
        self.shared.wake.notify_one();
    }
}

impl Drop for ThumbnailService {
    fn drop(&mut self) {
        {
            let mut state = lock_thumbnail_state(&self.shared);
            state.stop = true;
        }
        self.shared.wake.notify_one();
        if let Some(worker) = self.worker.take() {
            if worker.join().is_err() {
                log::warn!("Thumbnail generation worker exited with a panic");
            }
        }
    }
}

/// Holds back thumbnail jobs that build a scene while it lives; see
/// [`ThumbnailService::pause_scene_jobs`].
#[must_use = "scene jobs resume as soon as the guard is dropped"]
pub struct SceneJobsPaused {
    shared: Arc<ThumbnailShared>,
}

impl Drop for SceneJobsPaused {
    fn drop(&mut self) {
        let mut state = lock_thumbnail_state(&self.shared);
        state.scene_job_pauses = state.scene_job_pauses.saturating_sub(1);
        drop(state);
        self.shared.wake.notify_one();
    }
}

pub(super) fn pause_scene_jobs(shared: &Arc<ThumbnailShared>) -> SceneJobsPaused {
    let mut state = lock_thumbnail_state(shared);
    state.scene_job_pauses += 1;
    while state.scene_job_in_progress {
        state = match shared.scene_job_done.wait(state) {
            Ok(state) => state,
            Err(poisoned) => {
                log_thumbnail_state_poison(shared);
                poisoned.into_inner()
            }
        };
    }
    SceneJobsPaused {
        shared: shared.clone(),
    }
}

/// Starts the next job the worker may run now: a job that needs the project
/// assemblies waits until they are loaded, and a job that builds a scene
/// waits while scene jobs are paused. A job that builds a scene is marked in
/// progress until [`finish_worker_job`].
pub(super) fn start_worker_job(state: &mut ThumbnailState) -> Option<ThumbnailJob> {
    let assemblies_loaded = state.project_assemblies_loaded;
    let scene_jobs_paused = state.scene_job_pauses > 0;
    let job = state.pipeline.start_next_where(|job| {
        (assemblies_loaded || !job.request.needs_project_assemblies())
            && !(scene_jobs_paused && job.request.builds_scene())
    })?;
    state.scene_job_in_progress = job.request.builds_scene();
    Some(job)
}

/// Marks the worker's job finished, its scene, if it built one, dropped,
/// and wakes a [`pause_scene_jobs`] waiting on it.
pub(super) fn finish_worker_job(shared: &ThumbnailShared) {
    let mut state = lock_thumbnail_state(shared);
    if std::mem::take(&mut state.scene_job_in_progress) {
        drop(state);
        shared.scene_job_done.notify_all();
    }
}

/// Queues `request` (or raises its priority), dropping other versions of the
/// same asset, and returns its status.
pub(super) fn request_thumbnail(
    shared: &ThumbnailShared,
    request: ThumbnailRequest,
    priority: ThumbnailPriority,
) -> ThumbnailStatus {
    let mut state = lock_thumbnail_state(shared);
    let (status, dropped) = state.request(request, priority);
    drop(state);
    if dropped {
        shared.bump_revision();
    }
    shared.wake.notify_one();
    status
}

impl ThumbnailState {
    /// Queues `request` and drops other versions of the same asset. Returns
    /// its status and whether a texture was dropped.
    fn request(
        &mut self,
        request: ThumbnailRequest,
        priority: ThumbnailPriority,
    ) -> (ThumbnailStatus, bool) {
        self.pipeline
            .clear_asset_versions_except(request.asset_id, request.source_version);
        let textures = self.textures.len();
        self.textures.retain(|key, _| {
            key.asset_id != request.asset_id || key.source_version == request.source_version
        });
        let dropped = self.textures.len() != textures;
        (self.pipeline.request(request, priority), dropped)
    }

    fn queue_source_check(&mut self, asset_id: Uuid, priority: ThumbnailPriority) {
        match self
            .source_checks
            .iter_mut()
            .find(|(queued, _)| *queued == asset_id)
        {
            Some((_, queued)) => *queued = priority.max(*queued),
            None => self.source_checks.push((asset_id, priority)),
        }
    }

    /// Takes the queued source check of the highest priority, the oldest first.
    fn next_source_check(&mut self) -> Option<(Uuid, ThumbnailPriority)> {
        let index = (0..self.source_checks.len())
            .max_by_key(|index| (self.source_checks[*index].1, std::cmp::Reverse(*index)))?;
        Some(self.source_checks.remove(index))
    }
}

/// Queues a check of the source version of `asset_id` for the worker.
pub(super) fn queue_source_check(
    shared: &ThumbnailShared,
    asset_id: Uuid,
    priority: ThumbnailPriority,
) {
    lock_thumbnail_state(shared).queue_source_check(asset_id, priority);
    shared.wake.notify_one();
}

/// What to draw for `asset_id` by the source version last found, or `None`
/// when the worker has not looked at the asset yet. Queues a check when the
/// asset sources moved to `stamp` since.
pub(super) fn known_thumbnail(
    shared: &ThumbnailShared,
    stamp: SourceStamp,
    asset_id: Uuid,
    priority: ThumbnailPriority,
) -> Option<ThumbnailView> {
    let mut state = lock_thumbnail_state(shared);
    let known = state.known.get(&asset_id)?;
    let request = known.request.clone();
    if known.stamp != stamp {
        state.queue_source_check(asset_id, priority);
    }
    let Some(request) = request else {
        drop(state);
        shared.wake.notify_one();
        return Some(ThumbnailView::Unsupported);
    };
    let key = request.key();
    let (status, dropped) = state.request(request, priority);
    let texture = state
        .textures
        .get(&key)
        .and_then(|texture| texture.ui_texture_id);
    drop(state);
    if dropped {
        shared.bump_revision();
    }
    shared.wake.notify_one();
    Some(thumbnail_view(Some(status), texture))
}

/// Finds the source version of `asset_id` and requests its thumbnail. The
/// revision moves when it is another version than the last, so the UI asks
/// again.
fn check_source(
    shared: &ThumbnailShared,
    registry: &AssetRegistry,
    asset_id: Uuid,
    priority: ThumbnailPriority,
) {
    // Taken first, so a source that changes meanwhile is looked at again.
    let stamp = SourceStamp::of(registry);
    let request = ThumbnailRequest::from_asset_id(registry, asset_id);
    let mut state = lock_thumbnail_state(shared);
    let known = KnownSource {
        stamp,
        request: request.clone(),
    };
    let changed = state
        .known
        .insert(asset_id, known)
        .is_none_or(|last| last.request != request);
    if let Some(request) = request {
        state.request(request, priority);
    }
    drop(state);
    if changed {
        shared.bump_revision();
    }
}

/// Does every queued source check, as the worker does before its next job.
#[cfg(test)]
pub(crate) fn run_source_checks(service: &ThumbnailService, registry: &AssetRegistry) {
    loop {
        let check = lock_thumbnail_state(&service.shared).next_source_check();
        let Some((asset_id, priority)) = check else {
            return;
        };
        check_source(&service.shared, registry, asset_id, priority);
    }
}

pub(super) fn thumbnail_texture_id(
    shared: &ThumbnailShared,
    key: ThumbnailKey,
) -> Option<egui::TextureId> {
    lock_thumbnail_state(shared)
        .textures
        .get(&key)
        .and_then(|texture| texture.ui_texture_id)
}

fn lock_thumbnail_state(shared: &ThumbnailShared) -> MutexGuard<'_, ThumbnailState> {
    match shared.state.lock() {
        Ok(state) => state,
        Err(poisoned) => {
            log_thumbnail_state_poison(shared);
            poisoned.into_inner()
        }
    }
}

fn wait_thumbnail_state<'a>(
    shared: &ThumbnailShared,
    state: MutexGuard<'a, ThumbnailState>,
) -> MutexGuard<'a, ThumbnailState> {
    match shared.wake.wait(state) {
        Ok(state) => state,
        Err(poisoned) => {
            log_thumbnail_state_poison(shared);
            poisoned.into_inner()
        }
    }
}

fn log_thumbnail_state_poison(shared: &ThumbnailShared) {
    if !shared.state_poisoned.swap(true, Ordering::Relaxed) {
        log::warn!("Thumbnail service state mutex was poisoned; recovering state");
    }
}

fn thumbnail_worker_loop(
    shared: Arc<ThumbnailShared>,
    context: Registries,
    render_settings: ThumbnailRenderSettings,
) {
    let mut generator = ThumbnailGenerator::with_render_settings(render_settings);
    loop {
        let command = {
            let mut state = lock_thumbnail_state(&shared);
            loop {
                if state.stop {
                    return;
                }
                if state.invalidate_cache {
                    state.invalidate_cache = false;
                    break ThumbnailWorkerCommand::InvalidateCache;
                }
                if let Some((asset_id, priority)) = state.next_source_check() {
                    break ThumbnailWorkerCommand::CheckSource { asset_id, priority };
                }
                if let Some(job) = start_worker_job(&mut state) {
                    break ThumbnailWorkerCommand::Generate {
                        job,
                        render_settings: state.render_settings,
                        cache_epoch: state.cache_epoch,
                    };
                }
                state = wait_thumbnail_state(&shared, state);
            }
        };

        let (job, render_settings, cache_epoch) = match command {
            ThumbnailWorkerCommand::Generate {
                job,
                render_settings,
                cache_epoch,
            } => (job, render_settings, cache_epoch),
            ThumbnailWorkerCommand::CheckSource { asset_id, priority } => {
                check_source(&shared, context.assets(), asset_id, priority);
                continue;
            }
            ThumbnailWorkerCommand::InvalidateCache => {
                match ThumbnailCache::invalidate_project(&context) {
                    Ok(()) => log::info!("Invalidated thumbnail cache"),
                    Err(err) => log::warn!("{err}"),
                }
                continue;
            }
        };

        let key = job.key();
        let request = job.request.clone();
        let started_at = Instant::now();
        let result = panic::catch_unwind(AssertUnwindSafe(|| {
            process_thumbnail_job(
                &shared,
                &context,
                &mut generator,
                render_settings,
                cache_epoch,
                job,
                started_at,
            );
        }));
        // The job's scene, if any, is dropped by now, unwound or not.
        finish_worker_job(&shared);
        if let Err(payload) = result {
            let message = format!(
                "thumbnail generation panicked: {}",
                panic_payload_message(payload.as_ref())
            );
            generator = ThumbnailGenerator::with_render_settings(render_settings);
            fail_thumbnail_job(&shared, cache_epoch, key, &request, started_at, message);
        }
    }
}

pub(super) fn process_thumbnail_job(
    shared: &ThumbnailShared,
    context: &Registries,
    generator: &mut ThumbnailGenerator,
    render_settings: ThumbnailRenderSettings,
    cache_epoch: u64,
    job: ThumbnailJob,
    started_at: Instant,
) {
    generator.render_settings = render_settings;
    let cache = ThumbnailCache::new(context, render_settings);
    let key = job.key();
    let gpu = context.render_context().as_ref();
    if let Ok(Some(texture)) = cache.load(context, &job.request) {
        let mut state = lock_thumbnail_state(shared);
        let status_updated = state.cache_epoch == cache_epoch && state.pipeline.complete(key);
        if status_updated {
            state.textures.insert(key, texture);
            drop(state);
            shared.bump_revision();
        }
        return;
    }

    // Generating loads the source asset and whatever it pulls in through the
    // shared registry. Once the thumbnail is made, whatever of that the job
    // loaded itself and nothing else holds leaves the cache again, so a
    // folder of thumbnails does not stay loaded.
    let record = AssetLoadRecord::start();
    let generated = generator.generate(context, gpu, &job.request);
    let loaded = record.finish();
    store_generated_thumbnail(shared, gpu, &cache, cache_epoch, job, started_at, generated);
    let evicted = context.assets().evict_unheld(&loaded);
    log::debug!(
        "Thumbnail job asset={} loaded={} evicted={}",
        key.asset_id,
        loaded.len(),
        evicted
    );
}

fn store_generated_thumbnail(
    shared: &ThumbnailShared,
    gpu: &RenderContext,
    cache: &ThumbnailCache,
    cache_epoch: u64,
    job: ThumbnailJob,
    started_at: Instant,
    generated: Result<RenderTarget, String>,
) {
    let key = job.key();
    match generated {
        Ok(texture) => {
            let should_store = {
                let state = lock_thumbnail_state(shared);
                state.cache_epoch == cache_epoch
                    && matches!(state.pipeline.status(key), ThumbnailStatus::InProgress)
            };
            if should_store {
                if let Err(err) = cache.store(gpu, &job.request, &texture) {
                    log::warn!(
                            "Failed to store thumbnail cache asset={} type={} version={} path={} error={}",
                            job.request.asset_id,
                            thumbnail_asset_type_name(job.request.asset_type),
                            job.request.source_version,
                            thumbnail_source_label(&job.request),
                            err
                        );
                }
            }
            let mut state = lock_thumbnail_state(shared);
            let status_updated = state.cache_epoch == cache_epoch && state.pipeline.complete(key);
            if status_updated {
                // Scene thumbnails are the expensive ones, so their time is
                // worth seeing at debug level.
                let level = if job.request.asset_type == Scene::type_uuid() {
                    log::Level::Debug
                } else {
                    log::Level::Trace
                };
                log::log!(
                    level,
                    "Generated thumbnail asset={} type={} version={} path={} texture_size={}x{} format={:?} elapsed_ms={}",
                    job.request.asset_id,
                    thumbnail_asset_type_name(job.request.asset_type),
                    job.request.source_version,
                    thumbnail_source_label(&job.request),
                    texture.descriptor.size.width,
                    texture.descriptor.size.height,
                    texture.descriptor.format,
                    started_at.elapsed().as_millis()
                );
                state.textures.insert(key, texture);
                drop(state);
                shared.bump_revision();
            }
        }
        Err(message) => {
            fail_thumbnail_job(shared, cache_epoch, key, &job.request, started_at, message);
        }
    }
}

fn fail_thumbnail_job(
    shared: &ThumbnailShared,
    cache_epoch: u64,
    key: ThumbnailKey,
    request: &ThumbnailRequest,
    started_at: Instant,
    message: impl Into<String>,
) {
    let message = message.into();
    let mut state = lock_thumbnail_state(shared);
    if state.cache_epoch != cache_epoch {
        return;
    }
    let status_updated = state.pipeline.fail(key, message.as_str());
    if status_updated {
        shared.bump_revision();
    }
    let failure_count = state.pipeline.failure_count(key);
    if status_updated && failure_count <= THUMBNAIL_MAX_FAILURES {
        log::warn!(
            "Thumbnail request failed asset={} type={} version={} attempt={}/{} path={} elapsed_ms={} error={}",
            request.asset_id,
            thumbnail_asset_type_name(request.asset_type),
            request.source_version,
            failure_count,
            THUMBNAIL_MAX_FAILURES,
            thumbnail_source_label(request),
            started_at.elapsed().as_millis(),
            message
        );
    }
}

fn panic_payload_message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic payload".into()
    }
}
