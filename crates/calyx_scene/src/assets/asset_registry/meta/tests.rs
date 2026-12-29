use super::*;
use crate::assets::error::AssetError;
use crate::assets::{Asset, LoadedAsset};
use crate::registries::Registries;
use crate::scene::Scene;
use crate::test_support::{test_registries_with_assets, TestAssets};
use crate::utils::TypeUuid;
use notify::event::{CreateKind, DataChange, ModifyKind, RemoveKind};
use notify::{Event, EventKind};
use serde_json::json;
use std::path::PathBuf;
use uuid::Uuid;

struct MetaTestText {
    text: String,
}

impl TypeUuid for MetaTestText {
    fn type_uuid() -> Uuid {
        Uuid::from_u128(0x2f6c_93d1_0b5e_4a77_8c12_6e4d_a9f0_7b33)
    }
}

impl Asset for MetaTestText {
    fn file_extensions() -> &'static [&'static str] {
        &["cxmetatext"]
    }

    fn from_file(_assets: &Registries, path: &Path) -> Result<LoadedAsset<Self>, AssetError> {
        let text = std::fs::read_to_string(path)
            .map_err(|err| AssetError::LoadError.with_path(path).with_source(err))?;
        Ok(LoadedAsset::new(Self { text }))
    }
}

fn temp_asset_root(prefix: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("{prefix}-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&path).expect("failed to create temp asset root");
    path
}

/// Writes the `.meta` an external tool would write for `name`.
fn write_meta(path: &Path, id: Uuid, name: &str, type_uuid: Uuid) {
    std::fs::write(
        path,
        serde_json::to_vec_pretty(&json!({
            "main": {
                "id": id,
                "name": name,
                "display_name": name,
                "type_uuid": type_uuid,
            },
            "inner": []
        }))
        .expect("failed to encode test meta"),
    )
    .expect("failed to write test meta");
}

fn meta_id_on_disk(path: &Path) -> Uuid {
    let meta: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).expect("failed to read the meta"))
            .expect("failed to parse the meta");
    meta["main"]["id"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .expect("the meta has no id")
}

fn created(path: &Path) -> Event {
    Event::new(EventKind::Create(CreateKind::File)).add_path(path.to_path_buf())
}

fn removed(path: &Path) -> Event {
    Event::new(EventKind::Remove(RemoveKind::File)).add_path(path.to_path_buf())
}

fn modified(path: &Path) -> Event {
    Event::new(EventKind::Modify(ModifyKind::Data(DataChange::Content)))
        .add_path(path.to_path_buf())
}

/// Whether a texture repeats is kept in its `.meta`, one that clamps leaves the
/// `.meta` as it was, and a change another tool makes applies to the loaded
/// texture.
#[test]
fn whether_a_texture_repeats_is_kept_in_its_meta() {
    let assets = TestAssets::engine().copied();
    let path = assets.engine_root().join("tile.png");
    image::RgbaImage::new(2, 2).save(&path).unwrap();
    let context = assets.registries();
    let registry = context.assets();
    let meta_path = path.with_extension("meta");
    let on_disk = || std::fs::read_to_string(&meta_path).unwrap();
    let id = registry.asset_id("tile").unwrap();
    let repeats = || registry.asset_meta_from_id(id).unwrap().repeat;
    let clamped = on_disk();
    assert!(!clamped.contains("repeat") && !repeats());

    registry.set_texture_repeat(id, true).unwrap();
    assert!(on_disk().contains(r#""repeat": true"#) && repeats());
    assert_eq!(meta_id_on_disk(&meta_path), id);
    let texture = registry.load::<Texture>("tile").unwrap();
    let repeated = on_disk();
    assert!(repeated.contains("repeat"), "loading it keeps the setting");
    registry.set_texture_repeat(id, false).unwrap();
    assert_eq!(on_disk(), clamped);

    let sampler = || texture.read().sampler.clone();
    for (content, expected) in [(&repeated, true), (&clamped, false)] {
        let before = sampler();
        std::fs::write(&meta_path, content).unwrap();
        registry.recv_notify_event(modified(&meta_path));
        assert_eq!(repeats(), expected);
        assert_ne!(sampler(), before, "the loaded texture takes the setting");
        let before = sampler();
        registry.recv_notify_event(modified(&meta_path));
        assert_eq!(sampler(), before);
    }
    assert!(registry.set_texture_repeat(Uuid::new_v4(), true).is_err());
}

fn settle(registry: &AssetRegistry) {
    registry.register_settled_files(Instant::now() + CREATED_FILE_SETTLE);
}

#[test]
fn a_meta_written_shortly_after_its_file_keeps_its_id() {
    let root = temp_asset_root("calyx-meta-after-file");
    let registries = test_registries_with_assets(vec![root.clone()]);
    let registry = registries.assets();
    let asset_path = root.join("level.cxscene");
    let meta_path = root.join("level.meta");
    let chosen = Uuid::new_v4();

    std::fs::write(&asset_path, b"{}").expect("failed to write the scene");
    registry.recv_notify_event(created(&asset_path));
    write_meta(&meta_path, chosen, "level", Scene::type_uuid());
    registry.recv_notify_event(created(&meta_path));
    settle(registry);

    assert_eq!(registry.asset_id_from_path(&asset_path), Some(chosen));
    assert_eq!(registry.asset_id("level"), Some(chosen));
    assert_eq!(meta_id_on_disk(&meta_path), chosen);
    std::fs::remove_dir_all(root).expect("failed to remove temp asset root");
}

#[test]
fn a_meta_written_before_its_file_keeps_its_id() {
    let root = temp_asset_root("calyx-meta-before-file");
    let registries = test_registries_with_assets(vec![root.clone()]);
    let registry = registries.assets();
    let asset_path = root.join("level.cxscene");
    let meta_path = root.join("level.meta");
    let chosen = Uuid::new_v4();

    write_meta(&meta_path, chosen, "level", Scene::type_uuid());
    registry.recv_notify_event(created(&meta_path));
    std::fs::write(&asset_path, b"{}").expect("failed to write the scene");
    registry.recv_notify_event(created(&asset_path));
    settle(registry);

    assert_eq!(registry.asset_id_from_path(&asset_path), Some(chosen));
    assert_eq!(meta_id_on_disk(&meta_path), chosen);
    std::fs::remove_dir_all(root).expect("failed to remove temp asset root");
}

#[test]
fn a_created_file_gets_a_generated_meta_only_once_the_window_passes() {
    let root = temp_asset_root("calyx-meta-settle-window");
    let registries = test_registries_with_assets(vec![root.clone()]);
    let registry = registries.assets();
    let asset_path = root.join("level.cxscene");
    let meta_path = root.join("level.meta");

    std::fs::write(&asset_path, b"{}").expect("failed to write the scene");
    registry.recv_notify_event(created(&asset_path));

    assert!(registry.is_pending_file(&asset_path));
    assert_eq!(registry.asset_id_from_path(&asset_path), None);
    assert!(
        !meta_path.exists(),
        "no .meta is generated inside the window"
    );
    registry.register_settled_files(Instant::now());
    assert_eq!(registry.asset_id_from_path(&asset_path), None);

    settle(registry);

    let id = registry
        .asset_id_from_path(&asset_path)
        .expect("the file is registered once the window passes");
    assert_eq!(meta_id_on_disk(&meta_path), id);
    assert!(!registry.is_pending_file(&asset_path));
    std::fs::remove_dir_all(root).expect("failed to remove temp asset root");
}

#[test]
fn writing_a_pending_file_again_restarts_its_window() {
    let root = temp_asset_root("calyx-meta-settle-restart");
    let registries = test_registries_with_assets(vec![root.clone()]);
    let registry = registries.assets();
    let asset_path = root.join("level.cxscene");

    std::fs::write(&asset_path, b"{}").expect("failed to write the scene");
    registry.recv_notify_event(created(&asset_path));
    let first_seen = Instant::now();
    std::thread::sleep(Duration::from_millis(50));
    registry.recv_notify_event(modified(&asset_path));

    registry.register_settled_files(first_seen + CREATED_FILE_SETTLE);

    assert!(registry.is_pending_file(&asset_path));
    assert_eq!(registry.asset_id_from_path(&asset_path), None);
    std::fs::remove_dir_all(root).expect("failed to remove temp asset root");
}

#[test]
fn a_meta_written_after_the_window_rekeys_the_asset() {
    let root = temp_asset_root("calyx-meta-rekey");
    let registries = test_registries_with_assets(vec![root.clone()]);
    let registry = registries.assets();
    registry.register_asset_type::<MetaTestText>();
    let asset_path = root.join("note.cxmetatext");
    let meta_path = root.join("note.meta");
    std::fs::write(&asset_path, "imported").expect("failed to write the asset");
    registry.recv_notify_event(created(&asset_path));
    settle(registry);
    let generated = registry
        .asset_id_from_path(&asset_path)
        .expect("the file is registered under a generated id");
    let held = registry
        .load_by_id::<MetaTestText>(generated)
        .expect("the asset loads under its generated id");

    let chosen = Uuid::new_v4();
    write_meta(&meta_path, chosen, "note", MetaTestText::type_uuid());
    registry.recv_notify_event(modified(&meta_path));

    assert_eq!(registry.asset_id_from_path(&asset_path), Some(chosen));
    assert_eq!(registry.asset_id("note"), Some(chosen));
    assert!(registry.asset_meta_from_id(generated).is_none());
    assert!(registry.loaded_by_id::<MetaTestText>(generated).is_none());
    let rekeyed = registry
        .load_by_id::<MetaTestText>(chosen)
        .expect("the asset loads under its chosen id");
    assert_eq!(rekeyed.id(), chosen);
    assert_eq!(rekeyed.read().text, "imported");
    // A reference saved with the generated id resolves to the chosen one.
    let resolved = registry
        .load_by_id::<MetaTestText>(generated)
        .expect("the generated id resolves to the chosen one");
    assert_eq!(resolved.ptr_id(), rekeyed.ptr_id());
    assert_eq!(held.read().text, "imported");
    assert_eq!(meta_id_on_disk(&meta_path), chosen);
    std::fs::remove_dir_all(root).expect("failed to remove temp asset root");
}

/// A file deleted and recreated without a `.meta` registers only once
/// its window passes, after its create event; the failed background load
/// of its id is forgotten then, so the next poll retries.
#[test]
fn a_settled_file_retries_its_failed_background_load() {
    let root = temp_asset_root("calyx-meta-settle-retry");
    let registries = test_registries_with_assets(vec![root.clone()]);
    let registry = registries.assets();
    let asset_path = root.join("level.cxscene");
    std::fs::write(&asset_path, b"{}").expect("failed to write the scene");
    registry.recv_notify_event(created(&asset_path));
    settle(registry);
    let id = registry
        .asset_id_from_path(&asset_path)
        .expect("the file is registered");
    registry.background_loads.lock().unwrap().insert(
        id,
        super::super::BackgroundLoadState::Failed(AssetError::LoadError.with_source("test")),
    );

    std::fs::remove_file(&asset_path).expect("failed to delete the scene");
    registry.recv_notify_event(
        Event::new(EventKind::Remove(notify::event::RemoveKind::File)).add_path(asset_path.clone()),
    );
    std::fs::write(&asset_path, b"{}").expect("failed to recreate the scene");
    registry.recv_notify_event(created(&asset_path));
    settle(registry);

    assert_eq!(registry.asset_id_from_path(&asset_path), Some(id));
    assert!(!registry.background_loads.lock().unwrap().contains_key(&id));
    std::fs::remove_dir_all(root).expect("failed to remove temp asset root");
}

/// A model's sub-assets are registered from its `.meta`, or when it
/// loads. A tool's `.meta` that lists none keeps the ones the model had,
/// under the new parent, so loading one by its id still finds the model.
#[test]
fn rekeying_keeps_sub_assets_the_new_meta_does_not_list() {
    let root = temp_asset_root("calyx-meta-rekey-children");
    let parent_path = root.join("parent.fbx");
    let meta_path = root.join("parent.meta");
    let (old_parent, child) = (Uuid::new_v4(), Uuid::new_v4());
    std::fs::write(&parent_path, b"").expect("failed to write the model");
    std::fs::write(
        &meta_path,
        serde_json::to_vec_pretty(&json!({
            "main": {
                "id": old_parent,
                "name": "parent",
                "display_name": "parent",
                "type_uuid": crate::scene::Prefab::type_uuid(),
            },
            "inner": [{
                "id": child,
                "name": "Body",
                "display_name": "Body",
                "type_uuid": crate::assets::mesh::Mesh::type_uuid(),
            }]
        }))
        .expect("failed to encode the meta"),
    )
    .expect("failed to write the meta");
    let registries = test_registries_with_assets(vec![root.clone()]);
    let registry = registries.assets();
    assert_eq!(registry.asset_id("parent/Body"), Some(child));

    let chosen = Uuid::new_v4();
    write_meta(
        &meta_path,
        chosen,
        "parent",
        crate::scene::Prefab::type_uuid(),
    );
    registry.recv_notify_event(modified(&meta_path));

    assert_eq!(registry.asset_id_from_path(&parent_path), Some(chosen));
    assert_eq!(registry.asset_id("parent/Body"), Some(child));
    let child_meta = registry
        .asset_meta_from_id(child)
        .expect("the sub-asset keeps its metadata");
    assert_eq!(child_meta.parent, Some(chosen));
    assert_eq!(
        registry
            .asset_meta_from_id(chosen)
            .map(|meta| meta.children),
        Some(vec![child])
    );
    std::fs::remove_dir_all(root).expect("failed to remove temp asset root");
}

/// A model whose `.meta` a tool rewrites while the registry has it.
struct ListedModel {
    root: PathBuf,
    id: Uuid,
    registries: Registries,
}

impl ListedModel {
    fn new(root: &str, sub_assets: &[(Uuid, &str)]) -> Self {
        let root = temp_asset_root(root);
        let id = Uuid::new_v4();
        std::fs::write(root.join("parent.fbx"), b"").expect("failed to write the model");
        Self::write(&root, id, sub_assets);
        Self {
            registries: test_registries_with_assets(vec![root.clone()]),
            root,
            id,
        }
    }

    fn write(root: &Path, id: Uuid, sub_assets: &[(Uuid, &str)]) {
        let entry = |id: Uuid, name: &str, type_uuid: Uuid| json!({ "id": id, "name": name, "display_name": name, "type_uuid": type_uuid });
        let mesh = crate::assets::mesh::Mesh::type_uuid();
        let inner: Vec<_> = sub_assets
            .iter()
            .map(|(id, name)| entry(*id, name, mesh))
            .collect();
        let main = entry(id, "parent", crate::scene::Prefab::type_uuid());
        let meta = serde_json::to_vec_pretty(&json!({ "main": main, "inner": inner }));
        std::fs::write(
            root.join("parent.meta"),
            meta.expect("failed to encode the meta"),
        )
        .expect("failed to write the meta");
    }

    /// Has the tool list `sub_assets`, and the registry notice.
    fn list(&self, sub_assets: &[(Uuid, &str)]) {
        Self::write(&self.root, self.id, sub_assets);
        let meta_path = self.root.join("parent.meta");
        self.registries
            .assets()
            .recv_notify_event(modified(&meta_path));
    }

    /// Has the model reload with only the sub-assets `left`.
    fn lose_all_but(&self, left: &[Uuid]) {
        let registry = self.registries.assets();
        let mut data = registry.asset_data_mut();
        registry.load_sub_asset_meta_locked(&mut data, self.id, left.to_vec());
    }

    fn children(&self) -> Vec<Uuid> {
        let meta = self.registries.assets().asset_meta_from_id(self.id);
        meta.expect("the model has metadata").children
    }
}

impl Drop for ListedModel {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A tool that adds a mesh to a model lists it in the `.meta` before it writes
/// the model. The sub-assets there were keep their ids.
#[test]
fn a_sub_asset_added_to_a_meta_is_registered_under_the_id_it_names() {
    let (body, hat, boot) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let model = ListedModel::new("calyx-meta-new-children", &[(body, "Body")]);
    let registry = model.registries.assets();

    // An older `.meta` has the name of the model in front.
    model.list(&[
        (Uuid::new_v4(), "Body"),
        (hat, "Hat"),
        (boot, "parent/Boot"),
    ]);

    assert_eq!(registry.asset_id("parent/Body"), Some(body));
    assert_eq!(registry.asset_id("parent/Hat"), Some(hat));
    assert_eq!(registry.asset_id("parent/Boot"), Some(boot));
    let meta = registry.asset_meta_from_id(hat).expect("it has metadata");
    assert_eq!(meta.parent, Some(model.id));
    assert_eq!(model.children(), [body, hat, boot]);

    // The model was never loaded, and takes them along when it goes.
    let path = model.root.join("parent.fbx");
    std::fs::remove_file(&path).expect("failed to remove the model");
    registry.recv_notify_event(removed(&path));
    assert_eq!(registry.asset_id("parent/Hat"), None);
    assert!(registry.asset_meta_from_id(hat).is_none());
}

#[test]
fn a_lost_sub_asset_that_comes_back_has_the_id_the_meta_names() {
    let (body, old_hat, hat) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let model = ListedModel::new(
        "calyx-meta-lost-children",
        &[(body, "Body"), (old_hat, "Hat")],
    );
    let registry = model.registries.assets();

    model.lose_all_but(&[body]);
    model.list(&[(body, "Body"), (hat, "Hat")]);
    assert_eq!(registry.asset_id("parent/Hat"), Some(hat));
    assert_eq!(model.children(), [body, hat]);
    // What was saved with the old id finds it.
    assert_eq!(registry.resolve_asset_id(old_hat), hat);

    model.lose_all_but(&[body]);
    model.list(&[(body, "Body"), (hat, "Hat")]);
    assert_eq!(registry.asset_id("parent/Hat"), Some(hat));
    assert_eq!(model.children(), [body, hat]);
}

#[test]
fn a_renamed_sub_asset_keeps_its_id() {
    let (body, hat, new_hat) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let model = ListedModel::new("calyx-meta-renamed", &[(body, "Body"), (hat, "Hat")]);
    let registry = model.registries.assets();

    model.list(&[(body, "Body"), (new_hat, "Hat"), (hat, "Cap")]);
    assert_eq!(registry.asset_id("parent/Cap"), Some(hat));
    assert_eq!(registry.asset_id("parent/Hat"), Some(new_hat));
    assert_eq!(model.children(), [body, hat, new_hat]);
    let meta = registry.asset_meta_from_id(hat).expect("it has metadata");
    assert_eq!(meta.name, "Cap");

    // Not one that has the name of another.
    model.list(&[(body, "Cap"), (hat, "Cap"), (new_hat, "Hat")]);
    assert_eq!(registry.asset_id("parent/Body"), Some(body));
    assert_eq!(registry.asset_id("parent/Cap"), Some(hat));
}

#[test]
fn sub_assets_that_take_each_others_names_keep_their_ids() {
    let (body, hat, boot) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let model = ListedModel::new(
        "calyx-meta-names-move",
        &[(body, "Body"), (hat, "Hat"), (boot, "Boot")],
    );
    let registry = model.registries.assets();
    let ids = || {
        ["parent/Body", "parent/Hat", "parent/Boot", "parent/Cap"]
            .map(|name| registry.asset_id(name))
    };

    // One takes the name that the next one leaves.
    model.list(&[(body, "Hat"), (hat, "Cap"), (boot, "Boot")]);
    assert_eq!(ids(), [None, Some(body), Some(boot), Some(hat)]);

    // Two swap theirs.
    model.list(&[(body, "Cap"), (hat, "Hat"), (boot, "Boot")]);
    assert_eq!(ids(), [None, Some(hat), Some(boot), Some(body)]);

    // The hat keeps its name, so the boot does too, and the body.
    model.list(&[(body, "Boot"), (boot, "Hat"), (hat, "Hat")]);
    assert_eq!(ids(), [None, Some(hat), Some(boot), Some(body)]);
    assert_eq!(model.children(), [body, hat, boot]);
}

#[test]
fn a_lost_sub_asset_that_comes_back_renamed_keeps_its_id() {
    let (body, hat, new_hat) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let model = ListedModel::new(
        "calyx-meta-lost-and-renamed",
        &[(body, "Body"), (hat, "Hat")],
    );
    let registry = model.registries.assets();

    model.lose_all_but(&[body]);
    model.list(&[(body, "Body"), (new_hat, "Hat"), (hat, "Cap")]);
    assert_eq!(registry.asset_id("parent/Cap"), Some(hat));
    assert_eq!(registry.asset_id("parent/Hat"), Some(new_hat));
    assert_eq!(registry.resolve_asset_id(hat), hat);
}

/// The import has made the hat and not told its model yet, which looks as if the
/// model had lost it.
#[test]
fn a_meta_that_changes_during_an_import_leaves_its_sub_assets_alone() {
    let (body, hat, boot) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let model = ListedModel::new("calyx-meta-during-import", &[(body, "Body")]);
    let registry = model.registries.assets();
    let import = registry.loading.try_acquire(model.id);
    assert!(import.is_some());
    let mesh = crate::assets::mesh::Mesh::default();
    let made = registry
        .create_or_update_sub_asset(model.id, "parent", "Hat", mesh)
        .expect("the import makes a hat")
        .id();

    model.list(&[(body, "Body"), (hat, "Hat"), (boot, "Boot")]);
    assert_eq!(registry.asset_id("parent/Hat"), Some(made));
    assert!(registry
        .loaded_by_id::<crate::assets::mesh::Mesh>(made)
        .is_some());
    assert_eq!(registry.asset_id("parent/Boot"), Some(boot));
}

/// A tool that gives the asset a fresh id on every import re-keys it
/// again and again; the first id still resolves to the last.
#[test]
fn an_id_from_before_many_rekeys_resolves_to_the_latest() {
    let root = temp_asset_root("calyx-meta-rekey-chain");
    let registries = test_registries_with_assets(vec![root.clone()]);
    let registry = registries.assets();
    registry.register_asset_type::<MetaTestText>();
    let asset_path = root.join("note.cxmetatext");
    let meta_path = root.join("note.meta");
    std::fs::write(&asset_path, "imported").expect("failed to write the asset");
    registry.recv_notify_event(created(&asset_path));
    settle(registry);
    let first = registry
        .asset_id_from_path(&asset_path)
        .expect("the file is registered under a generated id");

    let mut latest = first;
    for _ in 0..12 {
        latest = Uuid::new_v4();
        write_meta(&meta_path, latest, "note", MetaTestText::type_uuid());
        registry.recv_notify_event(modified(&meta_path));
    }

    assert_eq!(registry.asset_id_from_path(&asset_path), Some(latest));
    let resolved = registry
        .load_by_id::<MetaTestText>(first)
        .expect("the first id resolves to the latest");
    assert_eq!(resolved.id(), latest);
    std::fs::remove_dir_all(root).expect("failed to remove temp asset root");
}

#[test]
fn loading_an_asset_never_rewrites_the_id_of_its_meta_on_disk() {
    let root = temp_asset_root("calyx-meta-no-rewrite");
    let registries = test_registries_with_assets(vec![root.clone()]);
    let registry = registries.assets();
    registry.register_asset_type::<MetaTestText>();
    let asset_path = root.join("note.cxmetatext");
    let meta_path = root.join("note.meta");
    std::fs::write(&asset_path, "imported").expect("failed to write the asset");
    registry.recv_notify_event(created(&asset_path));
    settle(registry);
    let generated = registry
        .asset_id_from_path(&asset_path)
        .expect("the file is registered under a generated id");

    // The tool's `.meta` lands before the watcher reports it, and the
    // asset loads under the id the registry still holds.
    let chosen = Uuid::new_v4();
    write_meta(&meta_path, chosen, "note", MetaTestText::type_uuid());
    registry
        .load_by_id::<MetaTestText>(generated)
        .expect("the asset loads under its generated id");

    assert_eq!(meta_id_on_disk(&meta_path), chosen);
    registry.recv_notify_event(modified(&meta_path));
    assert_eq!(registry.asset_id_from_path(&asset_path), Some(chosen));
    std::fs::remove_dir_all(root).expect("failed to remove temp asset root");
}

#[test]
fn the_registrys_own_meta_write_leaves_the_asset_keyed_as_it_is() {
    let root = temp_asset_root("calyx-meta-own-write");
    let registries = test_registries_with_assets(vec![root.clone()]);
    let registry = registries.assets();
    let asset_path = root.join("level.cxscene");
    let meta_path = root.join("level.meta");
    std::fs::write(&asset_path, b"{}").expect("failed to write the scene");
    registry.recv_notify_event(created(&asset_path));
    settle(registry);
    let id = registry
        .asset_id_from_path(&asset_path)
        .expect("the file is registered");
    let generation = registry
        .asset_data()
        .generations
        .get(&id)
        .map(|(generation, _)| *generation);

    registry.recv_notify_event(created(&meta_path));
    registry.recv_notify_event(modified(&meta_path));

    assert_eq!(registry.asset_id_from_path(&asset_path), Some(id));
    assert_eq!(
        registry
            .asset_data()
            .generations
            .get(&id)
            .map(|(generation, _)| *generation),
        generation
    );
    std::fs::remove_dir_all(root).expect("failed to remove temp asset root");
}
