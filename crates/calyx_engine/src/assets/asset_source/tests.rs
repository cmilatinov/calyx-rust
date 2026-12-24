use super::*;
use std::collections::BTreeMap;
use std::sync::Arc;

use image::{DynamicImage, ImageBuffer, ImageFormat, Luma};
use serde_json::json;
use uuid::Uuid;

use crate::assets::animation::Animation;
use crate::assets::animation_graph::AnimationGraph;
use crate::assets::material::Material;
use crate::assets::mesh::Mesh;
use crate::assets::post_process_profile::PostProcessProfile;
use crate::assets::skybox::Skybox;
use crate::assets::texture::Texture;
use crate::assets::{import, Asset};
use crate::input::ActionMap;
use crate::registries::Registries;
use crate::render::{AssetShaderLoader, Shader};
use crate::scene::{Prefab, Scene};
use crate::test_support::test_render_context;

/// Files held in memory, under paths that exist nowhere on disk, so whatever
/// opens a file itself fails to find it.
#[derive(Default)]
struct MemorySource {
    files: BTreeMap<PathBuf, Vec<u8>>,
}

impl MemorySource {
    fn insert(&mut self, path: PathBuf, content: impl Into<Vec<u8>>) {
        self.files.insert(path, content.into());
    }

    /// Adds the files on disk below `folder` at the same places below `root`.
    fn insert_folder(&mut self, folder: &Path, root: &Path) {
        for path in FolderSource.paths(folder).expect("the folder lists") {
            if path.is_file() {
                let name = path.strip_prefix(folder).expect("a path below the folder");
                self.insert(root.join(name), std::fs::read(&path).unwrap());
            }
        }
    }
}

impl AssetSource for MemorySource {
    fn paths(&self, root: &Path) -> Result<Vec<PathBuf>, BoxedError> {
        Ok(self
            .files
            .keys()
            .filter(|path| path.starts_with(root))
            .cloned()
            .collect())
    }

    fn meta(&self, file: &Path) -> Result<Option<AssetMetaData>, BoxedError> {
        self.files
            .get(&file.with_extension("meta"))
            .map(|bytes| Ok(serde_json::from_slice(bytes).map_err(Box::new)?))
            .transpose()
    }

    fn resolve(&self, path: &Path) -> Option<PathBuf> {
        self.files.get_key_value(path).map(|(path, _)| path.clone())
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn Read>> {
        let bytes = self.files.get(path).cloned();
        let bytes = bytes.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        Ok(Box::new(io::Cursor::new(bytes)))
    }

    fn is_read_only(&self) -> bool {
        true
    }
}

/// A registry over the engine's assets and the files `add` puts in a project
/// root, all in memory, with the project root.
fn memory_registries(add: impl FnOnce(&mut MemorySource, &Path)) -> (Registries, PathBuf) {
    let root = std::env::temp_dir().join(format!("calyx-memory-source-{}", Uuid::new_v4()));
    let (project, engine) = (root.join("project"), root.join("engine_assets"));
    let mut source = MemorySource::default();
    let engine_assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    source.insert_folder(&dunce::canonicalize(engine_assets).unwrap(), &engine);
    add(&mut source, &project);
    let registry = AssetRegistry::new_test_with_source(
        vec![project.clone(), engine],
        Arc::new(source),
        test_render_context(),
        Registries::host_types(),
    );
    (registry.registries(), project)
}

fn load<A: Asset>(registries: &Registries, path: &Path) -> A {
    A::from_file(registries, path)
        .unwrap_or_else(|err| panic!("{} does not load: {err}", path.display()))
        .asset
}

fn fixture(name: &str) -> Vec<u8> {
    let models = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/models");
    std::fs::read(models.join(name)).expect("the model fixture is readable")
}

fn encode(image: DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut bytes = io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, format).expect("it encodes");
    bytes.into_inner()
}

#[test]
fn textures_and_heightmaps_load_from_any_source() {
    let (registries, project) = memory_registries(|source, project| {
        // Two neighbouring 16-bit levels, which the 8-bit GPU copy merges.
        let heights = ImageBuffer::<Luma<u16>, _>::from_raw(2, 2, vec![0, 1, 2, 65535]).unwrap();
        for (name, format) in [
            ("map.png", ImageFormat::Png),
            ("photo.jpg", ImageFormat::Jpeg),
        ] {
            let image = DynamicImage::ImageLuma16(heights.clone());
            let image = match format {
                ImageFormat::Jpeg => DynamicImage::ImageLuma8(image.to_luma8()),
                _ => image,
            };
            source.insert(project.join(name), encode(image, format));
        }
    });

    let texture = registries.assets().load::<Texture>("map").unwrap();
    let texture = texture.read();
    assert_eq!(texture.descriptor.size.width, 2);
    let heightfield = texture.heightfield().expect("the heightmap reads");
    assert_eq!(heightfield.height(1, 0), 1.0 / 65535.0);
    assert_eq!(heightfield.height(1, 1), 1.0);
    let photo: Texture = load(&registries, &project.join("photo.jpg"));
    assert_eq!(photo.descriptor.size.height, 2);
}

#[test]
fn engine_meshes_materials_and_skies_load_from_any_source() {
    let (registries, project) = memory_registries(|_, _| {});
    let assets = registries.assets();

    let cube = assets.load::<Mesh>("engine/meshes/cube").unwrap();
    assert_eq!(cube.read().indices.len(), 36);
    let material = assets.load::<Material>("engine/materials/default").unwrap();
    let shader = material.read().shader.get_ref(&registries);
    assert!(shader.is_some(), "the material's shader loads too");
    assets
        .load::<Skybox>("engine/skyboxes/prefab_studio")
        .unwrap();

    // The ids are the ones the `.meta` files name.
    let meta = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/engine/meshes/cube.meta");
    let meta: serde_json::Value = serde_json::from_slice(&std::fs::read(meta).unwrap()).unwrap();
    let main_id = meta["main"]["id"].as_str().unwrap();
    assert_eq!(cube.id().to_string(), main_id);
    assert!(!project.parent().unwrap().exists(), "nothing was written");
}

#[test]
fn models_load_with_the_files_they_refer_to_from_any_source() {
    let (registries, project) = memory_registries(|source, project| {
        for name in [
            "fbx/TwoMaterials.fbx",
            "glb/RiggedFigure.glb",
            "gltf/Materials.gltf",
            "gltf/Materials_orm.png",
            "obj/TwoObjects.obj",
        ] {
            source.insert(project.join(name), fixture(name));
        }
        let positions: [[f32; 3]; 3] = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
        source.insert(
            project.join("gltf/tri angle.bin"),
            bytemuck::bytes_of(&positions),
        );
        let gltf = json!({
            "asset": { "version": "2.0" },
            "buffers": [{ "uri": "tri%20angle.bin", "byteLength": 36 }],
            "bufferViews": [{ "buffer": 0, "byteLength": 36 }],
            "accessors": [{
                "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
                "min": [0.0, 0.0, 0.0], "max": [1.0, 2.0, 0.0]
            }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 } }] }],
            "nodes": [{ "mesh": 0, "name": "Triangle" }],
            "scenes": [{ "nodes": [0] }]
        });
        source.insert(project.join("gltf/triangle.gltf"), gltf.to_string());
    });
    let assets = registries.assets();

    let two_objects: Mesh = load(&registries, &project.join("obj/TwoObjects.obj"));
    assert!(!two_objects.vertices.is_empty());
    for model in [
        "fbx/TwoMaterials",
        "glb/RiggedFigure",
        "gltf/Materials",
        "gltf/triangle",
    ] {
        let prefab = assets.load::<Prefab>(model);
        let prefab = prefab.unwrap_or_else(|err| panic!("{model} does not load: {err}"));
        assert!(!prefab.read().data.components.is_empty());
    }
    let triangle = assets.load::<Mesh>("gltf/triangle/Triangle").unwrap();
    assert!(triangle.read().vertices.iter().any(|v| v.y == 2.0));
    let material = assets.load::<Material>("gltf/Materials/Painted").unwrap();
    assert!(material.read().shader.get_ref(&registries).is_some());
    let image = assets
        .load::<Texture>("gltf/Materials/Materials_orm")
        .unwrap();
    assert_eq!(image.read().descriptor.size.width, 2);

    let materials = project.join("gltf/Materials.gltf");
    let images = import::dependencies(assets.source().as_ref(), &materials);
    assert!(images.contains(&project.join("gltf/Materials_orm.png")));
    assert!(!project.parent().unwrap().exists(), "nothing was written");
}

#[test]
fn shaders_and_their_includes_load_from_any_source() {
    let (registries, project) = memory_registries(|source, project| {
        source.insert(
            project.join("shaders/double.wgsl"),
            "fn double(x: f32) -> f32 { return x * 2.0; }",
        );
        source.insert(
            project.join("shaders/kernel.wgsl"),
            concat!(
                "//#include \"shaders/double.wgsl\"\n",
                "//#include \"engine/shaders/common/constants.wgsl\"\n",
                "@group(0) @binding(0) var<storage, read_write> out: array<f32>;\n",
                "@compute @workgroup_size(1)\n",
                "fn main() { out[0] = double(1.0); }\n",
            ),
        );
    });
    let assets = registries.assets();

    let shader = assets.load::<Shader>("shaders/kernel").unwrap();
    assert!(shader.read().source.contains("fn double"));
    let dependencies = AssetShaderLoader::new(assets)
        .dependencies(&project.join("shaders/kernel.wgsl"))
        .unwrap();
    assert!(dependencies.contains(&project.join("shaders/double.wgsl")));
    let engine = project.with_file_name("engine_assets");
    assert!(dependencies.contains(&engine.join("engine/shaders/common/constants.wgsl")));
}

#[test]
fn json_assets_load_from_any_source() {
    let object = Uuid::new_v4();
    let (registries, project) = memory_registries(|source, project| {
        let scene = crate::test_support::test_scene();
        let mut insert = |name: &str, content: serde_json::Value| {
            source.insert(project.join(name), content.to_string());
        };
        let scene = serde_json::to_value(&scene).unwrap();
        insert("level.cxprefab", json!({ "data": scene, "root": object }));
        insert("level.cxscene", scene);
        insert(
            "graph.cxanim",
            serde_json::to_value(AnimationGraph::default()).unwrap(),
        );
        insert(
            "input.cxinput",
            serde_json::to_value(ActionMap::default()).unwrap(),
        );
        insert("look.cxpostfx", json!({ "entries": [] }));
        insert(
            "clip.cxanimclip",
            json!({ "node_keyframes": {}, "duration": 2.0, "ticks_per_second": 24.0 }),
        );
    });

    load::<Scene>(&registries, &project.join("level.cxscene"));
    let prefab: Prefab = load(&registries, &project.join("level.cxprefab"));
    assert_eq!(prefab.root, object);
    load::<AnimationGraph>(&registries, &project.join("graph.cxanim"));
    load::<ActionMap>(&registries, &project.join("input.cxinput"));
    load::<PostProcessProfile>(&registries, &project.join("look.cxpostfx"));
    let clip: Animation = load(&registries, &project.join("clip.cxanimclip"));
    assert_eq!(clip.duration, 2.0);
}
