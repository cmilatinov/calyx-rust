use super::super::handle::thumbnail_view;
use super::super::pipeline::*;
use super::super::service::{run_source_checks, ThumbnailService};
use super::super::*;
use std::cell::Cell;

fn request(asset_id: u128, source_version: u64) -> ThumbnailRequest {
    ThumbnailRequest {
        asset_id: Uuid::from_u128(asset_id),
        asset_type: Texture::type_uuid(),
        source_path: Some(PathBuf::from("assets/texture.png")),
        source_version,
    }
}

fn texture_id() -> egui::TextureId {
    egui::TextureId::User(7)
}

#[test]
fn thumbnail_view_shows_texture_only_when_ready_with_a_texture() {
    assert_eq!(
        thumbnail_view(Some(ThumbnailStatus::Ready), Some(texture_id())),
        ThumbnailView::Ready(texture_id())
    );
    assert_eq!(
        thumbnail_view(Some(ThumbnailStatus::Ready), None),
        ThumbnailView::Loading
    );
}

#[test]
fn thumbnail_view_reports_loading_while_queued_or_in_progress() {
    for status in [
        ThumbnailStatus::Missing,
        ThumbnailStatus::Queued {
            priority: ThumbnailPriority::High,
        },
        ThumbnailStatus::InProgress,
    ] {
        assert_eq!(thumbnail_view(Some(status), None), ThumbnailView::Loading);
    }
}

#[test]
fn thumbnail_view_reports_failure_message_and_unsupported_assets() {
    assert_eq!(
        thumbnail_view(
            Some(ThumbnailStatus::Failed {
                message: "no mesh".into()
            }),
            Some(texture_id())
        ),
        ThumbnailView::Failed("no mesh".into())
    );
    assert_eq!(thumbnail_view(None, None), ThumbnailView::Unsupported);
}

#[test]
fn only_a_ready_thumbnail_view_has_a_texture() {
    assert_eq!(
        ThumbnailView::Ready(texture_id()).texture_id(),
        Some(texture_id())
    );
    assert_eq!(ThumbnailView::Loading.texture_id(), None);
}

#[test]
fn handle_requests_supported_assets_and_skips_unsupported_ones() {
    let root = std::env::temp_dir().join(format!("calyx-thumbnail-handle-{}", Uuid::new_v4()));
    let texture_dir = root.join("textures");
    fs::create_dir_all(&texture_dir).expect("failed to create texture dir");
    let texture_path = texture_dir.join("source.png");
    fs::write(&texture_path, b"a").expect("failed to write texture source");

    let context = calyx_engine::test_support::test_registries_with_assets(vec![root.clone()]);
    let registry = context.assets();
    let texture_id = registry
        .asset_id("textures/source")
        .expect("texture asset should be registered");

    let service = ThumbnailService::default();
    let handle = service.handle();

    assert_eq!(
        handle.view_for_asset(registry, texture_id, ThumbnailPriority::High),
        ThumbnailView::Loading
    );
    run_source_checks(&service, registry);
    let request = ThumbnailRequest::from_asset_path(registry, &texture_path).unwrap();
    assert_eq!(request.asset_id, texture_id);
    assert_eq!(
        service.status(request.key()),
        ThumbnailStatus::Queued {
            priority: ThumbnailPriority::High
        }
    );
    assert_eq!(
        handle.view_for_asset(registry, texture_id, ThumbnailPriority::Low),
        ThumbnailView::Loading
    );
    assert_eq!(
        handle.view_for_asset(registry, Uuid::new_v4(), ThumbnailPriority::High),
        ThumbnailView::Unsupported
    );
    assert_eq!(
        handle.view_for_asset(registry, Uuid::nil(), ThumbnailPriority::High),
        ThumbnailView::Unsupported
    );

    fs::remove_dir_all(root).expect("failed to remove temp asset root");
}

/// Drawing a tile must not read the asset's files on the calling thread: a scene
/// file of some megabytes once froze the editor for seconds.
#[test]
fn a_view_leaves_the_source_version_to_the_worker_and_checks_it_again_after_a_change() {
    let root = std::env::temp_dir().join(format!("calyx-thumbnail-source-{}", Uuid::new_v4()));
    fs::create_dir_all(&root).expect("failed to create asset root");
    let path = root.join("source.png");
    fs::write(&path, b"a").expect("failed to write texture source");
    let context = calyx_engine::test_support::test_registries_with_assets(vec![root.clone()]);
    let registry = context.assets();
    let id = registry
        .asset_id("source")
        .expect("the texture is registered");
    let service = ThumbnailService::default();
    let handle = service.handle();
    let view = || handle.view_for_asset(registry, id, ThumbnailPriority::Normal);
    let queued = || service.shared.state.lock().unwrap().pipeline.queued_len();
    let key = || {
        ThumbnailRequest::from_asset_path(registry, &path)
            .unwrap()
            .key()
    };

    let revision = handle.revision();
    assert_eq!(view(), ThumbnailView::Loading);
    assert_eq!(view(), ThumbnailView::Loading);
    assert_eq!(queued(), 0, "the version is not known yet");
    run_source_checks(&service, registry);
    assert_eq!(queued(), 1);
    assert!(handle.revision() > revision, "the UI asks again");
    let first = key();

    // The same version found again changes nothing for the UI.
    let revision = handle.revision();
    handle.refresh_asset(id, ThumbnailPriority::Normal);
    run_source_checks(&service, registry);
    assert_eq!(handle.revision(), revision);

    // The watcher reports a write: the next view has the source checked, and
    // the new version replaces the old one.
    fs::write(&path, b"changed").expect("failed to change the texture source");
    registry.recv_notify_event(
        notify::Event::new(notify::EventKind::Modify(notify::event::ModifyKind::Any))
            .add_path(path.clone()),
    );
    assert_ne!(key(), first);
    view();
    run_source_checks(&service, registry);
    assert_eq!(service.status(first), ThumbnailStatus::Missing);
    assert!(matches!(
        service.status(key()),
        ThumbnailStatus::Queued { .. }
    ));

    fs::remove_dir_all(root).expect("failed to remove temp asset root");
}

#[test]
fn view_cache_asks_again_only_while_loading_or_after_a_change() {
    let root = std::env::temp_dir().join(format!("calyx-thumbnail-cache-{}", Uuid::new_v4()));
    fs::create_dir_all(&root).expect("failed to create asset root");
    let context = calyx_engine::test_support::test_registries_with_assets(vec![root.clone()]);
    let registry = context.assets();
    let mut service = ThumbnailService::default();
    let handle = service.handle();
    let ready = Uuid::from_u128(1);
    let hidden = Uuid::from_u128(2);
    let loading = Uuid::from_u128(3);
    let asks = Cell::new(0);
    let ask = |view: ThumbnailView| {
        asks.set(asks.get() + 1);
        view
    };
    let mut cache = ThumbnailViewCache::default();

    cache.begin_frame(registry, &handle);
    cache.view(ready, || ask(ThumbnailView::Ready(texture_id())));
    cache.view(hidden, || ask(ThumbnailView::Ready(texture_id())));
    cache.view(loading, || ask(ThumbnailView::Loading));
    assert_eq!(asks.get(), 3);

    // Nothing changed: only the loading view is asked for.
    cache.begin_frame(registry, &handle);
    assert_eq!(
        cache.view(ready, || ask(ThumbnailView::Unsupported)),
        ThumbnailView::Ready(texture_id())
    );
    cache.view(loading, || ask(ThumbnailView::Loading));
    assert_eq!(asks.get(), 4);

    // Clearing the service's textures moves its revision, so every view is
    // asked for once more, also one that is drawn again only frames later.
    service.invalidate_cache();
    cache.begin_frame(registry, &handle);
    for _ in 0..2 {
        cache.view(ready, || ask(ThumbnailView::Unsupported));
    }
    assert_eq!(asks.get(), 5);
    cache.begin_frame(registry, &handle);
    cache.view(hidden, || ask(ThumbnailView::Unsupported));
    assert_eq!(asks.get(), 6);

    fs::remove_dir_all(root).expect("failed to remove temp asset root");
}
