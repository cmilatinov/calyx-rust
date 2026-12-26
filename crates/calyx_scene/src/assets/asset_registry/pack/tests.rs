use std::sync::Arc;

use nalgebra_glm::{vec3, Vec3};
use serde_json::json;

use super::*;
use crate::assets::material::Material;
use crate::assets::mesh::Mesh;
use crate::assets::{AssetRef, AssetSource, FolderSource};
use crate::component::{ColliderShape, ComponentCollider, ComponentID};
use crate::input::PROJECT_ACTION_MAP_NAME;
use crate::navigation::{ComponentNavMeshSurface, NavMesh};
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
        let assets = TestAssets::engine().copied();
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
        self.pack_selection(folders, &AssetSelection::default()).0
    }

    /// As [`Self::pack`] with the assets of `selection`, and the names of those
    /// left out.
    fn pack_selection(
        &self,
        folders: &AssetRegistry,
        selection: &AssetSelection,
    ) -> (Arc<AssetRegistry>, Vec<String>) {
        let path = self.package().join("game.cxassets");
        std::fs::create_dir_all(self.package()).unwrap();
        let left_out = folders.write_archive(&path, selection, None);
        (self.open(None, None), left_out.expect("the assets pack"))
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
    let error = folders.write_archive(
        &game.package().join("broken.cxassets"),
        &AssetSelection::default(),
        None,
    );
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
    let selection = AssetSelection::default();
    let context = test_render_context;
    let pack = |project: &Path| pack_assets(project, engine, &path, &selection, None, context());
    pack(&game.project).unwrap();

    let archive = game.open(None, None);
    assert!(archive.asset_id("models/triangle").is_some());
    assert!(archive.asset_id("gltf/shape/Triangle").is_some());
    assert!(archive.asset_id("engine/meshes/cube").is_some());
    let missing = game.project.join("missing");
    let error = pack(&missing).unwrap_err();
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

const TEAPOT: &str = "engine/meshes/teapot";
const BUNNY: &str = "engine/meshes/stanford-bunny";
const DRAGON: &str = "engine/meshes/xyzrgb_dragon";

fn id(registry: &AssetRegistry, name: &str) -> Uuid {
    let id = registry.asset_id(name);
    id.unwrap_or_else(|| panic!("there is no asset {name}"))
}

/// A game whose scene `main` draws the material `painted`, which has its own
/// shader and the image `paint`, on the teapot. Nothing uses the scene `other`,
/// which holds the bunny, or `spare`, an image.
fn game_with_scenes() -> Game {
    let game = Game::new();
    let pixel = image::RgbaImage::new(1, 1);
    for name in ["paint.png", "spare.png"] {
        game.write(name, "");
        pixel.save(game.project.join(name)).unwrap();
    }
    game.write("shaders/part.wgsl", "const PART = 1.0;");
    game.write("shaders/paint.wgsl", "//#include \"shaders/part.wgsl\"\n");
    let ids = game.folders();
    let painted = json!({
        "shader": id(&ids, "shaders/paint"),
        "variables": [{ "value": { "Texture2D": { "Asset": id(&ids, "paint") } } }],
    });
    game.write("painted.cxmat", painted.to_string());
    let ids = game.folders();
    let main = json!({ "components": { "a": {
        "mesh": id(&ids, TEAPOT), "material": id(&ids, "painted"),
    } } });
    game.write("main.cxscene", main.to_string());
    let other = json!([{ "mesh": id(&ids, BUNNY) }]);
    game.write("other.cxscene", other.to_string());
    game
}

fn selection(used: &[&str], leave_out_project_assets: bool) -> AssetSelection {
    AssetSelection {
        used: used.iter().map(|name| name.to_string()).collect(),
        leave_out_project_assets,
    }
}

#[test]
fn engine_assets_stay_out_unless_a_packed_asset_or_the_engine_uses_them() {
    let game = game_with_scenes();
    let folders = game.folders();

    let (archive, left_out) = game.pack_selection(&folders, &selection(&["main"], false));

    // `other` is packed as part of the project, so what it uses is too.
    for name in [TEAPOT, BUNNY, "other", "spare", "models/triangle"] {
        assert!(archive.asset_id(name).is_some(), "{name}");
    }
    assert_eq!(
        left_out,
        [
            "engine/meshes/plane",
            DRAGON,
            "engine/skyboxes/prefab_studio",
            "engine/textures/folder_dark",
            "engine/textures/red",
        ]
    );
    for name in &left_out {
        assert_eq!(archive.asset_id(name), None);
    }
    let listed = selection(&["main", DRAGON, "engine/textures/"], false);
    let (archive, left_out) = game.pack_selection(&folders, &listed);
    assert!(archive.asset_id(DRAGON).is_some());
    assert_eq!(
        left_out,
        ["engine/meshes/plane", "engine/skyboxes/prefab_studio"]
    );
}

#[test]
fn a_project_can_leave_its_own_unused_assets_out() {
    let game = game_with_scenes();
    game.write("input.cxinput", "{}");
    let folders = game.folders();

    let (archive, left_out) = game.pack_selection(&folders, &selection(&["main"], true));

    for name in ["painted", "paint", "shaders/paint", "shaders/part", TEAPOT] {
        assert!(archive.asset_id(name).is_some(), "{name}");
    }
    assert!(archive.asset_id("input").is_some(), "the engine loads it");
    let unused = ["gltf/shape", "models/triangle", "other", "spare", BUNNY];
    for name in unused {
        assert!(left_out.iter().any(|left_out| left_out == name), "{name}");
        assert_eq!(archive.asset_id(name), None, "{name}");
    }
    let buffer = archive.root_path().join("buffers/shape.bin");
    assert_eq!(archive.source().resolve(&buffer), None);

    // A folder, and a sub-asset, which comes with its model and what that reads.
    let listed = selection(&["main", "models/", "gltf/shape/Triangle"], true);
    let (archive, left_out) = game.pack_selection(&folders, &listed);
    archive.load::<Prefab>("gltf/shape").unwrap();
    assert!(archive.asset_id("models/triangle").is_some());
    assert!(!left_out.iter().any(|name| name == "gltf/shape"));
    assert!(left_out.iter().any(|name| name == "other"));
}

#[test]
fn an_image_a_packed_model_reads_stays_in() {
    let game = Game::new();
    game.write("gltf/skin.png", "");
    let skin = game.project.join("gltf/skin.png");
    image::RgbaImage::new(1, 1).save(skin).unwrap();
    let mut textured = gltf("../buffers/shape.bin");
    textured["images"] = json!([{ "uri": "skin.png" }]);
    textured["textures"] = json!([{ "source": 0 }]);
    game.write("gltf/shape.gltf", textured.to_string());

    let used = selection(&["gltf/shape"], true);
    let (archive, left_out) = game.pack_selection(&game.folders(), &used);

    assert!(archive.asset_id("gltf/skin").is_some());
    assert!(left_out.iter().any(|name| name == "models/triangle"));
}

#[test]
fn a_name_no_asset_has_stops_the_packing() {
    let game = Game::new();
    let path = game.assets.engine_root().with_file_name("game.cxassets");
    for name in ["models/square", "models", "nowhere/"] {
        let error = game
            .folders()
            .write_archive(&path, &selection(&[name], false), None);
        let error = error.unwrap_err().to_string();
        assert!(error.contains(&format!("`{name}`")), "{error}");
        assert!(!path.exists());
    }
}

#[test]
fn asking_for_an_asset_that_was_left_out_names_it() {
    let game = Game::new();
    let meshes = ["models/by_name", "models/by_id", "models/unasked"];
    for mesh in meshes {
        game.write(&format!("{mesh}.obj"), TRIANGLE);
    }
    let folders = game.folders();
    let (archive, _) = game.pack_selection(&folders, &selection(&["models/triangle"], true));

    for name in ["gltf/shape", "gltf/shape/Triangle"] {
        let id = id(&folders, name);
        let message = archive.missing_asset_message(id);
        assert!(
            message.contains(&format!("asset {name} ({id})")),
            "{message}"
        );
        assert!(message.contains("left out of the package"), "{message}");
    }
    let unknown = archive.missing_asset_message(Uuid::from_u128(0x776));
    assert!(!unknown.contains("left out"), "{unknown}");
    // An asset is reported once, so a report here means the load made none. All
    // tests share the record of reports, so these meshes have ids of their own.
    let [by_name, by_id, unasked] = meshes;
    let reported = |name| !archive.report_missing_asset(id(&folders, name));
    assert!(archive.load::<Mesh>(by_name).is_err());
    assert!(reported(by_name));
    assert!(archive.load_by_id::<Mesh>(id(&folders, by_id)).is_err());
    assert!(reported(by_id));
    assert!(!reported(unasked), "nothing asked for it");
    // With the engine's folder in place of its part, nothing of it is missing.
    let engine = game.open(None, Some(game.assets.engine_root()));
    assert!(engine.asset_id(DRAGON).is_some());
}

/// The crates whose code loads engine assets by name.
const ENGINE_CRATES: [&str; 4] = ["calyx_core", "calyx_scene", "calyx_render", "calyx_engine"];

/// Every Rust file of the engine's crates that is not only for tests.
fn engine_code() -> Vec<PathBuf> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut code = Vec::new();
    for name in ENGINE_CRATES {
        let folder = crates.join(name).join("src");
        let mut files = FolderSource.paths(&folder).unwrap();
        files.retain(|path| {
            let path = path.strip_prefix(&folder).unwrap().to_string_lossy();
            path.ends_with(".rs")
                && !path.contains("test")
                && !path.ends_with("import_snapshots.rs")
        });
        assert!(!files.is_empty(), "{name} has code");
        code.extend(files);
    }
    code
}

/// The engine asset names in the strings of `code`, comments aside.
fn engine_asset_names(code: &str) -> Vec<&str> {
    let lines = code.lines().map(str::trim_start);
    lines
        .filter(|line| !line.starts_with("//"))
        .flat_map(|line| line.split('"').skip(1).step_by(2))
        .filter(|text| text.starts_with("engine/"))
        .collect()
}

/// Fails when engine code loads an engine asset by a name that packages do not
/// hold: add the name to `LOADED_BY_ENGINE`.
#[test]
fn a_package_holds_every_asset_that_engine_code_names() {
    let game = Game::new();
    let folders = game.folders();
    let (archive, _) = game.pack_selection(&folders, &selection(&[], true));
    let mut found = 0;
    for path in engine_code() {
        let code = std::fs::read_to_string(&path).unwrap();
        for name in engine_asset_names(&code) {
            // Some code names a file, with its extension.
            let name = name.split('.').next().unwrap();
            let packed = LOADED_BY_ENGINE.contains(&name) || archive.asset_id(name).is_some();
            assert!(packed, "{} names {name}", path.display());
            found += 1;
        }
    }
    assert!(found > 40, "only {found} names were found");
    let assets = folders.assets_on_disk().unwrap();
    for name in LOADED_BY_ENGINE {
        let optional = *name == PROJECT_ACTION_MAP_NAME;
        let exists = named(&assets, name).next().is_some();
        assert!(exists || optional, "{name} is gone");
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
            &AssetSelection::default(),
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

const SURFACE: Uuid = Uuid::from_u128(0x5f);

/// Writes the scene `name`: ground, a wall that is a triangle mesh from a glTF,
/// a component no build knows, and `surface`.
fn write_level(game: &Game, folders: &AssetRegistry, name: &str, surface: ComponentNavMeshSurface) {
    let mut scene = folders.registries().scene();
    let mut spawn = |position, collider: ComponentCollider| {
        let object = scene.create(None, None);
        scene.set_transform(object, &nalgebra_glm::translation(&position));
        scene.add_component(object, collider);
        object
    };
    let half_extents = vec3(8.0, 0.5, 8.0);
    let ground = ColliderShape::Cuboid { half_extents };
    spawn(vec3(0.0, -0.5, 0.0), collider(ground));
    let mesh = AssetRef::from_id(folders.asset_id("gltf/shape/Triangle").unwrap());
    let wall = spawn(
        Vec3::zeros(),
        collider(ColliderShape::TriangleMesh { mesh }),
    );
    let id = ComponentID {
        id: SURFACE,
        name: "Level Surface".into(),
        visible: true,
    };
    let object = scene.spawn(id, None);
    scene.add_component(object, surface);

    let wall = scene.uuid(wall);
    let mut data = SceneData::from(&scene);
    let of_the_game = (Uuid::new_v4(), json!({ "speed": 3.0 }));
    data.components
        .get_mut(&wall)
        .unwrap()
        .extend([of_the_game]);
    game.write(name, serde_json::to_vec(&data).unwrap());
}

fn collider(shape: ColliderShape) -> ComponentCollider {
    ComponentCollider {
        shape,
        ..Default::default()
    }
}

/// The scene asset `name` as a game starts it.
fn started(registry: &AssetRegistry, name: &str) -> Scene {
    let mut scene = registry.load::<Scene>(name).unwrap().read().clone();
    scene.start();
    scene
}

fn surface_mesh(scene: &Scene) -> Arc<NavMesh> {
    scene.nav_mesh(scene.find(SURFACE).unwrap()).unwrap()
}

fn baked(registry: &AssetRegistry, scene: &str) -> Option<Vec<u8>> {
    let scene = registry.root_path().join(scene);
    registry.source().read(&baked_path(&scene, SURFACE)).ok()
}

#[test]
fn a_packed_scene_uses_the_baked_meshes_of_its_static_surfaces() {
    let game = Game::new();
    // Importing the model gives its mesh the id that the scene names.
    game.pack(&game.folders());
    let folders = game.folders();
    let fixed = ComponentNavMeshSurface::default();
    write_level(&game, &folders, "levels/fixed.cxscene", fixed.clone());
    let changing = ComponentNavMeshSurface {
        dynamic: true,
        ..fixed
    };
    write_level(&game, &folders, "levels/changing.cxscene", changing);
    let files = || {
        let mut files = FolderSource.paths(&game.project).unwrap();
        files.sort();
        files
    };
    // Opening the folder again writes the scenes' `.meta` files.
    let folders = game.folders();
    let before = files();
    let archive = game.pack(&folders);
    assert_eq!(files(), before);

    let mesh = surface_mesh(&started(&folders, "levels/fixed"));
    assert!(!mesh.is_empty());
    let bytes = baked(&archive, "levels/fixed.cxscene").expect("the mesh is baked");
    assert_eq!(NavMesh::from_bytes(&bytes).unwrap(), *mesh);
    assert_eq!(baked(&archive, "levels/changing.cxscene"), None);

    // Both scenes have their mesh. The baked one is shared, not made again.
    let changing = started(&archive, "levels/changing");
    assert_eq!(surface_mesh(&changing), mesh);
    let packed = [(); 2].map(|()| surface_mesh(&started(&archive, "levels/fixed")));
    assert_eq!(packed[0], mesh);
    assert!(Arc::ptr_eq(&packed[0], &packed[1]));

    // One that is added again in play holds the colliders of that moment.
    let mut scene = started(&archive, "levels/fixed");
    let object = scene.find(SURFACE).unwrap();
    scene.remove_component::<ComponentNavMeshSurface>(object);
    scene.prepare();
    let smaller = ComponentNavMeshSurface {
        size: vec3(4.0, 4.0, 4.0),
        ..Default::default()
    };
    scene.add_component(object, smaller);
    scene.prepare();
    let added = surface_mesh(&scene);
    assert!(!added.is_empty() && added != mesh);

    // A folder in place of the project's part has none, so they are generated.
    let replaced = game.open(Some(&game.project), None);
    let generated = [(); 2].map(|()| surface_mesh(&started(&replaced, "levels/fixed")));
    assert_eq!(generated[0], mesh);
    assert!(!Arc::ptr_eq(&generated[0], &generated[1]));
}

#[test]
fn a_static_surface_from_a_prefab_gets_a_mesh_in_a_package() {
    let game = Game::new();
    let archive = game.pack(&game.folders());
    let mut scene = archive.registries().scene();
    scene.start();
    let object = scene.create(None, None);
    scene.add_component(object, ComponentNavMeshSurface::default());
    scene.prepare();
    assert!(scene.nav_mesh(object).is_some());
}

#[test]
fn a_surface_without_ground_packs_and_one_that_fails_stops_the_packing() {
    let game = Game::new();
    game.pack(&game.folders());
    let folders = game.folders();
    let above_the_ground = ComponentNavMeshSurface {
        center: vec3(0.0, 50.0, 0.0),
        ..Default::default()
    };
    write_level(&game, &folders, "levels/empty.cxscene", above_the_ground);
    let archive = game.pack(&game.folders());
    assert!(surface_mesh(&started(&archive, "levels/empty")).is_empty());

    let broken = ComponentNavMeshSurface {
        agent_radius: 0.0,
        ..Default::default()
    };
    write_level(&game, &folders, "levels/broken.cxscene", broken);
    let path = game.package().join("game.cxassets");
    let error = game
        .folders()
        .write_archive(&path, &AssetSelection::default(), None)
        .unwrap_err()
        .to_string();
    assert!(error.contains("broken.cxscene"), "{error}");
    assert!(error.contains("Level Surface"), "{error}");
}
