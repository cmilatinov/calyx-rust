//! UI-facing access to the thumbnail service.
//!
//! [`ThumbnailHandle`] is a cheap clone of the service's shared state. The
//! content browser, the inspector and the scene document request thumbnails
//! through it.

use super::pipeline::{ThumbnailPriority, ThumbnailStatus};
use super::service::{request_thumbnail, thumbnail_texture_id, ThumbnailShared};
use super::*;
use std::time::Duration;

/// How long a memoized [`ThumbnailRequest`] is reused at most before its
/// source version is computed again. Source edits show up after at most this
/// long.
const THUMBNAIL_REQUEST_REFRESH_INTERVAL: Duration = Duration::from_secs(1);

/// What an asset UI should draw for one asset's thumbnail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThumbnailView {
    /// The thumbnail texture is ready to draw.
    Ready(egui::TextureId),
    /// The thumbnail is queued or rendering; draw the fallback icon with a
    /// loading indicator.
    Loading,
    /// Generation failed for good; draw the fallback icon and offer the
    /// message on hover.
    Failed(String),
    /// The asset is unknown or its type has no thumbnail; draw the fallback
    /// icon only.
    Unsupported,
}

impl ThumbnailView {
    pub fn texture_id(&self) -> Option<egui::TextureId> {
        match self {
            Self::Ready(id) => Some(*id),
            _ => None,
        }
    }

    /// Hover text explaining a fallback icon, if any.
    pub fn hover_text(&self) -> Option<String> {
        match self {
            Self::Loading => Some("Generating thumbnail…".into()),
            Self::Failed(message) => Some(format!("Thumbnail failed: {message}")),
            Self::Ready(_) | Self::Unsupported => None,
        }
    }
}

/// Maps a request's pipeline status, or `None` for an asset with no
/// thumbnail, to what the UI draws.
pub(super) fn thumbnail_view(
    status: Option<ThumbnailStatus>,
    texture_id: Option<egui::TextureId>,
) -> ThumbnailView {
    match status {
        None => ThumbnailView::Unsupported,
        Some(ThumbnailStatus::Ready) => texture_id
            .map(ThumbnailView::Ready)
            .unwrap_or(ThumbnailView::Loading),
        Some(ThumbnailStatus::Failed { message }) => ThumbnailView::Failed(message),
        Some(
            ThumbnailStatus::Missing | ThumbnailStatus::Queued { .. } | ThumbnailStatus::InProgress,
        ) => ThumbnailView::Loading,
    }
}

/// Reuses each asset's [`ThumbnailRequest`] for a refresh interval, so UI code
/// that asks every frame does not reread and rehash the asset's files every
/// frame.
///
/// Each asset's request is reused for between half and all of the refresh
/// interval, a fraction fixed by its id. A folder's tiles all ask in the
/// same frame when it opens; with one interval for all, every request of the
/// folder would be computed again in one frame each interval, a frame-time
/// spike once a second, where spread out they cost a few each frame.
pub(super) struct ThumbnailRequestMemo {
    entries: HashMap<Uuid, ThumbnailRequestMemoEntry>,
    refresh_interval: Duration,
}

struct ThumbnailRequestMemoEntry {
    request: Option<ThumbnailRequest>,
    expires_at: Instant,
}

impl Default for ThumbnailRequestMemo {
    fn default() -> Self {
        Self::new(THUMBNAIL_REQUEST_REFRESH_INTERVAL)
    }
}

impl ThumbnailRequestMemo {
    /// Entry count past which inserting a new entry first drops expired ones.
    pub(super) const PRUNE_THRESHOLD: usize = 4096;

    pub(super) fn new(refresh_interval: Duration) -> Self {
        Self {
            entries: HashMap::new(),
            refresh_interval,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    /// How long the request of `asset_id` is reused once computed: between
    /// half and all of the refresh interval.
    pub(super) fn reuse_interval(&self, asset_id: Uuid) -> Duration {
        let (high, low) = asset_id.as_u64_pair();
        let fraction = ((high ^ low) % 1024) as u32;
        self.refresh_interval / 2 + self.refresh_interval * fraction / 2048
    }

    /// Returns the memoized request for `asset_id`, calling `compute` when there
    /// is none or it is at least its [`Self::reuse_interval`] old at `now`.
    pub(super) fn get_or_compute(
        &mut self,
        asset_id: Uuid,
        now: Instant,
        compute: impl FnOnce() -> Option<ThumbnailRequest>,
    ) -> Option<ThumbnailRequest> {
        if let Some(entry) = self.entries.get(&asset_id) {
            if now < entry.expires_at {
                return entry.request.clone();
            }
        }

        self.insert(asset_id, now, compute())
    }

    /// Replaces the memoized request for `asset_id` with `request`, computed
    /// at `now`, and returns it.
    pub(super) fn insert(
        &mut self,
        asset_id: Uuid,
        now: Instant,
        request: Option<ThumbnailRequest>,
    ) -> Option<ThumbnailRequest> {
        if self.entries.len() >= Self::PRUNE_THRESHOLD && !self.entries.contains_key(&asset_id) {
            self.entries.retain(|_, entry| now < entry.expires_at);
        }
        let expires_at = now + self.reuse_interval(asset_id);
        self.entries.insert(
            asset_id,
            ThumbnailRequestMemoEntry {
                request: request.clone(),
                expires_at,
            },
        );
        request
    }
}

/// A cloneable handle to the thumbnail service, which panels and inspectors
/// draw thumbnails with.
#[derive(Clone)]
pub struct ThumbnailHandle {
    shared: Arc<ThumbnailShared>,
}

impl ThumbnailHandle {
    pub(super) fn new(shared: Arc<ThumbnailShared>) -> Self {
        Self { shared }
    }

    /// A counter that moves on whenever what a finished thumbnail draws can
    /// change: a texture stored or dropped, a request failed, the cache
    /// cleared. While it and the asset sources hold still, a view that is
    /// not [`ThumbnailView::Loading`] stays what it is, so a UI can keep it
    /// instead of asking every frame.
    pub fn revision(&self) -> u64 {
        self.shared.revision()
    }

    /// Requests the thumbnail of the asset `asset_id` again for its current
    /// source, at `priority`, for an asset that just changed, such as a scene
    /// the editor saved. The request is computed now instead of reusing the
    /// memoized one, and it replaces the queued job for any older version of
    /// the asset, so repeated changes leave one job for the newest version.
    /// Returns the request's key, or `None` when the asset is unknown or has
    /// no thumbnail.
    pub fn refresh_asset(
        &self,
        registry: &AssetRegistry,
        asset_id: Uuid,
        priority: ThumbnailPriority,
    ) -> Option<ThumbnailKey> {
        let request = self
            .shared
            .requests
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(
                asset_id,
                Instant::now(),
                ThumbnailRequest::from_asset_id(registry, asset_id),
            )?;
        let key = request.key();
        request_thumbnail(&self.shared, request, priority);
        Some(key)
    }

    /// Requests the thumbnail of the asset `asset_id` and returns what to draw.
    /// Repeated calls are cheap: the request is memoized and the pipeline
    /// deduplicates it, raising its priority when `priority` is higher.
    pub fn view_for_asset(
        &self,
        registry: &AssetRegistry,
        asset_id: Uuid,
        priority: ThumbnailPriority,
    ) -> ThumbnailView {
        if asset_id.is_nil() {
            return ThumbnailView::Unsupported;
        }
        let request = {
            let mut memo = self
                .shared
                .requests
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            memo.get_or_compute(asset_id, Instant::now(), || {
                ThumbnailRequest::from_asset_id(registry, asset_id)
            })
        };
        let Some(request) = request else {
            return ThumbnailView::Unsupported;
        };
        let key = request.key();
        let status = request_thumbnail(&self.shared, request, priority);
        thumbnail_view(Some(status), thumbnail_texture_id(&self.shared, key))
    }
}

/// The thumbnail views a panel drew, kept between frames so a panel that
/// shows many assets asks the service nothing while nothing changes.
///
/// A view is asked for again only while it is loading, and for every asset
/// for [`THUMBNAIL_REQUEST_REFRESH_INTERVAL`] after the asset sources, the
/// asset files or the service's [`ThumbnailHandle::revision`] moved: long
/// enough for the memoized requests to read the new sources. Otherwise a
/// finished view (ready, failed or unsupported) is drawn as it was.
#[derive(Default)]
pub struct ThumbnailViewCache {
    views: HashMap<Uuid, ThumbnailView>,
    /// The asset registry's source change count, file change count and
    /// metadata epoch, and the service's revision, last seen.
    stamp: Option<[u64; 4]>,
    /// Until when every view is asked for again, after a change.
    refresh_until: Option<Instant>,
    /// Whether this frame asks for every view again.
    refreshing: bool,
}

impl ThumbnailViewCache {
    /// Starts a frame at `now`, seeing whether anything a view depends on
    /// moved since the last.
    pub fn begin_frame(
        &mut self,
        registry: &AssetRegistry,
        handle: &ThumbnailHandle,
        now: Instant,
    ) {
        let stamp = [
            registry.source_change_count(),
            registry.file_change_count(),
            registry.meta_epoch(),
            handle.revision(),
        ];
        if self.stamp != Some(stamp) {
            self.stamp = Some(stamp);
            self.refresh_until = Some(now + THUMBNAIL_REQUEST_REFRESH_INTERVAL);
        }
        self.refreshing = self.refresh_until.is_some_and(|until| now < until);
        if !self.refreshing {
            self.refresh_until = None;
        }
    }

    /// The view of `asset_id`: the one kept when it is finished and nothing
    /// changed, else what `ask` returns now, which is kept.
    pub fn view(&mut self, asset_id: Uuid, ask: impl FnOnce() -> ThumbnailView) -> ThumbnailView {
        if !self.refreshing {
            if let Some(view) = self.views.get(&asset_id) {
                if *view != ThumbnailView::Loading {
                    return view.clone();
                }
            }
        }
        let view = ask();
        self.views.insert(asset_id, view.clone());
        view
    }

    /// Whether this frame asks for every view again.
    pub fn is_refreshing(&self) -> bool {
        self.refreshing
    }
}
