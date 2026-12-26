//! UI-facing access to the thumbnail service.
//!
//! [`ThumbnailHandle`] is a cheap clone of the service's shared state. The
//! content browser, the inspector and the scene document request thumbnails
//! through it.

use super::pipeline::{ThumbnailPriority, ThumbnailStatus};
use super::service::{known_thumbnail, queue_source_check, SourceStamp, ThumbnailShared};
use super::*;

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

    /// Has the worker check the asset `asset_id` for a new source at once, at
    /// `priority`, for an asset that just changed, such as a scene the editor
    /// saved. The new version replaces the queued job for any older one, so
    /// repeated changes leave one job for the newest version.
    pub fn refresh_asset(&self, asset_id: Uuid, priority: ThumbnailPriority) {
        queue_source_check(&self.shared, asset_id, priority);
    }

    /// Requests the thumbnail of the asset `asset_id` and returns what to draw.
    /// It reads no file, so it can be called every frame: the worker finds out
    /// which version of its source the asset has, the first time and whenever
    /// the asset sources changed. Until then the thumbnail of the version
    /// known before is drawn, or none.
    pub fn view_for_asset(
        &self,
        registry: &AssetRegistry,
        asset_id: Uuid,
        priority: ThumbnailPriority,
    ) -> ThumbnailView {
        if asset_id.is_nil() {
            return ThumbnailView::Unsupported;
        }
        match known_thumbnail(&self.shared, SourceStamp::of(registry), asset_id, priority) {
            Some(view) => view,
            None if ThumbnailRequest::is_supported_asset(registry, asset_id) => {
                queue_source_check(&self.shared, asset_id, priority);
                ThumbnailView::Loading
            }
            None => ThumbnailView::Unsupported,
        }
    }
}

/// The thumbnail views a panel drew, kept between frames so a panel that
/// shows many assets asks the service nothing while nothing changes.
///
/// A view is asked for again while it is loading, and once after the asset
/// sources or the service's [`ThumbnailHandle::revision`] moved. Otherwise a
/// finished view (ready, failed or unsupported) is drawn as it was.
#[derive(Default)]
pub struct ThumbnailViewCache {
    /// Each asset's view and the `changes` it was asked for at.
    views: HashMap<Uuid, (ThumbnailView, u64)>,
    /// The asset sources and the service's revision, last seen.
    stamp: Option<(SourceStamp, u64)>,
    /// How many times `stamp` moved.
    changes: u64,
}

impl ThumbnailViewCache {
    /// Starts a frame, seeing whether anything a view depends on moved since
    /// the last.
    pub fn begin_frame(&mut self, registry: &AssetRegistry, handle: &ThumbnailHandle) {
        let stamp = (SourceStamp::of(registry), handle.revision());
        if self.stamp != Some(stamp) {
            self.stamp = Some(stamp);
            self.changes += 1;
        }
    }

    /// The view of `asset_id`: the one kept when it is finished and nothing
    /// changed since it was asked for, else what `ask` returns now, which is
    /// kept.
    pub fn view(&mut self, asset_id: Uuid, ask: impl FnOnce() -> ThumbnailView) -> ThumbnailView {
        if let Some((view, asked_at)) = self.views.get(&asset_id) {
            if *asked_at == self.changes && *view != ThumbnailView::Loading {
                return view.clone();
            }
        }
        let view = ask();
        self.views.insert(asset_id, (view.clone(), self.changes));
        view
    }
}
