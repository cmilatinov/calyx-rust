use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::assets::material::Material;
use crate::assets::mesh::Mesh;
use crate::assets::{AssetSource, FolderSource};
use crate::registries::Registries;
use crate::scene::Prefab;
use crate::test_support::{test_render_context, TestAssets};

const TRIANGLE: &str = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";

/// A project folder with a triangle in `models/`, a glTF whose buffer and
/// image are beside it, and files no asset uses; and the engine's assets.
struct Game {
    assets: TestAssets,
    project: PathBuf,
}

impl Game {
    fn new() -> Self {
        let assets = TestAssets::engine();
        let project = assets.engine_root().with_file_name("project");
        let game = Self { assets, project };
        game.write("models/triangle.obj", TRIANGLE);
        game.write("source.pdn", "a file no player needs");
        game.write("notes.md", "notes");
        game.write("gltf/shape.gltf", gltf("../buffers/shape.bin").to_string());
        let positions: [[f32; 3]; 3] = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
        game.write("buffers/shape.bin", bytemuck::bytes_of(&positions));
        game.write("buffers/unused.bin", "unused");
        game
    }

    fn write(&self, name: &str, content: impl AsRef<[u8]>) {
        let path = self.project.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn folders(&self) -> Arc<AssetRegistry> {
        AssetRegistry::new_test_with_assets(
            vec![self.project.clone(), self.assets.engine_root().into()],
            test_render_context(),
            Registries::host_types(),
        )
    }

    /// A registry over the archive `folders` writes, alone in its folder.
    fn pack(&self, folders: &AssetRegistry) -> Arc<AssetRegistry> {
        let path = self.package().join("game.cxassets");
        std::fs::create_dir_all(self.package()).unwrap();
        folders.write_archive(&path, None).expect("the assets pack");
        self.open(None, None)
    }

    /// A registry over the packed archive, with a folder in place of a part.
    fn open(&self, project: Option<&Path>, engine: Option<&Path>) -> Arc<AssetRegistry> {
        let path = self.package().join("game.cxassets");
        let files = AssetFiles::packaged(&path, project, engine).expect("the archive opens");
        AssetRegistry::new(files, test_render_context(), Registries::host_types())
            .expect("the assets open")
    }

    fn package(&self) -> PathBuf {
        self.assets.engine_root().with_file_name("package")
    }
}

/// A glTF with one triangle in the file `buffer`.
fn gltf(buffer: &str) -> serde_json::Value {
    json!({
        "asset": { "version": "2.0" },
        "buffers": [{ "uri": buffer, "byteLength": 36 }],
        "bufferViews": [{ "buffer": 0, "byteLength": 36 }],
        "accessors": [{
            "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
            "min": [0.0, 0.0, 0.0], "max": [1.0, 2.0, 0.0]
        }],
        "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 } }] }],
        "nodes": [{ "mesh": 0, "name": "Triangle" }],
        "scenes": [{ "nodes": [0] }]
    })
}

#[test]
fn an_archive_finds_project_and_engine_assets_by_id_and_name() {
    let game = Game::new();
    let folders = game.folders();
    // Nothing opened the model before the packing, so its `.meta` lists no
    // mesh yet.
    assert_eq!(folders.asset_id("gltf/shape/Triangle"), None);
    let archive = game.pack(&folders);

    for name in [
        "models/triangle",
        "gltf/shape",
        "gltf/shape/Triangle",
        "engine/meshes/cube",
    ] {
        let id = folders.asset_id(name).unwrap();
        assert_eq!(archive.asset_id(name), Some(id), "{name}");
        let (folder, packed) = (folders.asset_meta(name), archive.asset_meta_from_id(id));
        let (folder, packed) = (folder.unwrap(), packed.unwrap());
        assert_eq!(packed.name, folder.name);
        assert_eq!(packed.type_uuid, folder.type_uuid);
        assert_eq!(packed.parent, folder.parent);
        archive.load_dyn_by_id(id).unwrap();
        archive.load_dyn_by_id(id).unwrap();
    }
    // A sub-asset loads by its id alone, through its model.
    let shape = game.pack(&folders);
    let mesh = folders.asset_id("gltf/shape/Triangle").unwrap();
    assert_eq!(
        shape.load_by_id::<Mesh>(mesh).unwrap().read().indices.len(),
        3
    );
}

#[test]
fn an_archive_holds_the_files_assets_use_and_no_other() {
    let game = Game::new();
    let archive = game.pack(&game.folders());

    let project = archive.root_path();
    let mut files = archive.source().paths(project).unwrap();
    files.sort();
    let expected = [
        "buffers/shape.bin",
        "gltf/shape.gltf",
        "models/triangle.obj",
    ];
    assert_eq!(files, expected.map(|name| project.join(name)));
    let engine = archive.source().paths(&archive.asset_paths()[1]).unwrap();
    assert!(!engine.is_empty());
    assert!(engine.iter().all(|path| archive.is_asset_file(path)));
}

#[test]
fn an_archive_registry_writes_no_file_and_watches_none() {
    let game = Game::new();
    let archive = game.pack(&game.folders());

    archive.load::<Prefab>("gltf/shape").unwrap();
    let material = archive
        .load::<Material>("engine/materials/default")
        .unwrap();
    assert!(!archive.persist(material.id()));
    let mesh = archive.root_path().join("models/triangle.obj");
    let id = archive.asset_id("models/triangle");
    assert_eq!(archive.register_file(&mesh).ok(), id);
    let new = archive.root_path().join("models/new.obj");
    assert!(archive.register_file(&new).is_err());

    assert!(archive.watcher.is_none() && archive.watcher_thread.get().is_none());
    let files = FolderSource.paths(&game.package()).unwrap();
    assert_eq!(files, [game.package().join("game.cxassets")]);
}

#[test]
fn assets_made_at_runtime_work_beside_an_archives() {
    let game = Game::new();
    let archive = game.pack(&game.folders());

    let mesh = Mesh {
        indices: vec![0, 1, 2],
        ..Mesh::new()
    };
    let made = archive.create("runtime/mesh".into(), mesh).unwrap();
    let found = archive.load::<Mesh>("runtime/mesh").unwrap();
    assert_eq!(found.id(), made.id());
    let other = archive.create_or_update("runtime/mesh".into(), Mesh::new());
    assert!(other.unwrap().read().indices.is_empty());
    assert!(found.read().indices.is_empty());
    assert!(archive
        .create("models/triangle".into(), Mesh::new())
        .is_err());
    assert_eq!(
        archive
            .color_texture_2d([1.0; 4])
            .read()
            .descriptor
            .size
            .width,
        1
    );
}

#[test]
fn a_missing_or_outside_file_is_left_out_and_a_broken_meta_stops_the_packing() {
    let game = Game::new();
    game.write("gltf/missing.gltf", gltf("nowhere.bin").to_string());
    game.write("gltf/outside.gltf", gltf("../../outside.bin").to_string());
    let outside = game.project.with_file_name("outside.bin");
    std::fs::write(&outside, [0; 36]).unwrap();
    let folders = game.folders();
    let archive = game.pack(&folders);

    assert!(archive.load::<Prefab>("gltf/missing").is_err());
    assert!(archive.load::<Prefab>("gltf/outside").is_err());
    archive.load::<Prefab>("gltf/shape").unwrap();

    game.write("models/triangle.meta", "{");
    let error = folders.write_archive(&game.package().join("broken.cxassets"), None);
    let error = error.unwrap_err().to_string();
    assert!(error.contains("triangle.obj"), "{error}");
}

#[test]
fn threads_load_from_an_archive_at_once() {
    let game = Game::new();
    let folders = game.folders();
    let archive = game.pack(&folders);
    let mut files = archive.source().paths(&archive.asset_paths()[1]).unwrap();
    files.retain(|path| path.extension().is_some_and(|ext| ext == "wgsl"));

    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for file in &files {
                    let name = file.strip_prefix(&archive.asset_paths()[1]).unwrap();
                    let on_disk = std::fs::read(folders.asset_paths()[1].join(name)).unwrap();
                    assert!(archive.source().read(file).unwrap() == on_disk);
                }
            });
        }
    });
}

#[test]
fn packing_drops_a_sub_asset_the_model_no_longer_has() {
    let game = Game::new();
    game.folders().load::<Prefab>("gltf/shape").unwrap();
    let mut renamed = gltf("../buffers/shape.bin");
    renamed["nodes"][0]["name"] = "Renamed".into();
    renamed["meshes"][0]["name"] = "Renamed".into();
    game.write("gltf/shape.gltf", renamed.to_string());

    // Its `.meta` still lists the old mesh.
    let archive = game.pack(&game.folders());

    assert!(archive.asset_id("gltf/shape/Renamed").is_some());
    assert_eq!(archive.asset_id("gltf/shape/Triangle"), None);
}

#[test]
fn packing_folders_writes_what_they_hold_on_disk() {
    let game = Game::new();
    let path = game.package().join("game.cxassets");
    std::fs::create_dir_all(game.package()).unwrap();

    let engine = game.assets.engine_root();
    pack_assets(&game.project, engine, &path, None, test_render_context()).unwrap();

    let archive = game.open(None, None);
    assert!(archive.asset_id("models/triangle").is_some());
    assert!(archive.asset_id("gltf/shape/Triangle").is_some());
    assert!(archive.asset_id("engine/meshes/cube").is_some());
    let missing = game.project.join("missing");
    let error = pack_assets(&missing, engine, &path, None, test_render_context()).unwrap_err();
    assert!(error.to_string().contains("missing"), "{error}");
}

/// A quad in place of [`TRIANGLE`].
const QUAD: &str = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3\nf 1 3 4\n";

fn index_count(registry: &AssetRegistry, name: &str) -> usize {
    registry.load::<Mesh>(name).unwrap().read().indices.len()
}

#[test]
fn a_folder_replaces_only_its_part_of_an_archive() {
    let game = Game::new();
    game.pack(&game.folders());
    game.write("models/triangle.obj", QUAD);
    game.write("models/new.obj", TRIANGLE);

    // The project from its folder, the engine from the archive.
    let project = game.open(Some(&game.project), None);
    assert_eq!(index_count(&project, "models/triangle"), 6);
    assert_eq!(index_count(&project, "models/new"), 3);
    let material = project
        .load::<Material>("engine/materials/default")
        .unwrap();
    assert!(!project.persist(material.id()));
    let folder = dunce::canonicalize(&game.project).unwrap();
    assert_eq!(project.root_path(), &folder);
    let archived = |root: &Path| project.source().is_read_only(root);
    assert!(!archived(&folder));
    assert!(archived(&project.asset_paths()[1]));
    // The folder is kept up to date as outside a package.
    assert!(project.watcher.is_some());
    assert!(game.project.join("models/new.meta").is_file());

    // The engine from its folder, the project from the archive.
    let engine = game.open(None, Some(game.assets.engine_root()));
    assert_eq!(index_count(&engine, "models/triangle"), 3);
    assert_eq!(engine.asset_id("models/new"), None);
    let cube = engine.asset_meta("engine/meshes/cube").unwrap();
    assert!(!engine.source().is_read_only(&cube.path.unwrap()));

    let files = FolderSource.paths(&game.package()).unwrap();
    assert_eq!(files, [game.package().join("game.cxassets")]);
}

#[test]
fn a_change_in_the_folder_reloads_beside_an_archive() {
    let game = Game::new();
    game.pack(&game.folders());
    let registry = game.open(Some(&game.project), None);
    let mesh = registry.load::<Mesh>("models/triangle").unwrap();
    assert_eq!(mesh.read().indices.len(), 3);

    game.write("models/triangle.obj", QUAD);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while mesh.read().indices.len() != 6 {
        assert!(std::time::Instant::now() < deadline, "the mesh reloads");
        std::thread::sleep(std::time::Duration::from_millis(20));
        registry.reload_assets();
    }
}

/// The image file `name` in `game`'s project, of 64 x 32 pixels no two of
/// which are the same.
fn write_sky(game: &Game, name: &str) -> Vec<u8> {
    let sky = image::Rgb32FImage::from_fn(64, 32, |x, y| {
        image::Rgb([x as f32 / 8.0, y as f32 / 4.0, 1.0])
    });
    game.write(name, "");
    sky.save(game.project.join(name)).unwrap();
    std::fs::read(game.project.join(name)).unwrap()
}

fn sky_size(registry: &AssetRegistry, name: &str) -> (u32, u32) {
    let sky = registry.load::<Skybox>(name).unwrap();
    let size = sky.read().texture.descriptor.size;
    (size.width, size.height)
}

#[test]
fn a_maximum_width_shrinks_only_wider_skies_and_no_source_file() {
    let game = Game::new();
    let files = ["sky/room.hdr", "sky/field.exr"].map(|name| (name, write_sky(&game, name)));
    let path = game.package().join("game.cxassets");
    std::fs::create_dir_all(game.package()).unwrap();
    let engine = game.assets.engine_root();

    for (max_width, expected) in [
        (None, (64, 32)),
        (Some(16), (16, 8)),
        (Some(63), (63, 32)),
        (Some(64), (64, 32)),
        (Some(4096), (64, 32)),
    ] {
        pack_assets(
            &game.project,
            engine,
            &path,
            max_width,
            test_render_context(),
        )
        .unwrap();
        let archive = game.open(None, None);
        for (name, content) in &files {
            let asset = name.split('.').next().unwrap();
            assert_eq!(sky_size(&archive, asset), expected, "{name} {max_width:?}");
            assert!(std::fs::read(game.project.join(name)).unwrap() == *content);
        }
    }
    assert_eq!(sky_size(&game.folders(), "sky/room"), (64, 32));
}

#[test]
fn a_sky_is_packed_rearranged_and_a_broken_one_as_it_is() {
    let game = Game::new();
    let sky = write_sky(&game, "sky/room.hdr");
    game.write("sky/broken.hdr", "not a sky");
    let archive = game.pack(&game.folders());

    let read = |name: &str| archive.source().read(&archive.root_path().join(name));
    assert!(read("sky/room.hdr").unwrap() != sky);
    assert_eq!(read("sky/broken.hdr").unwrap(), b"not a sky");
    assert!(archive.load::<Skybox>("sky/broken").is_err());
}
