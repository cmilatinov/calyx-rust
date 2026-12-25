use super::*;
use std::collections::{BTreeMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use eframe::wgpu;
use image::{DynamicImage, ImageBuffer, ImageFormat, Luma, Rgb, Rgba};
use serde_json::json;
use uuid::Uuid;

use crate::assets::animation::Animation;
use crate::assets::animation_graph::AnimationGraph;
use crate::assets::material::Material;
use crate::assets::mesh::Mesh;
use crate::assets::post_process_profile::PostProcessProfile;
use crate::assets::skybox::Skybox;
use crate::assets::texture::Texture;
use crate::assets::{import, Asset, AssetFiles, AssetHandle, AssetSelection};
use crate::input::ActionMap;
use crate::registries::Registries;
use crate::render::{AssetShaderLoader, Shader};
use crate::scene::{Prefab, Scene};
use crate::test_support::{test_render_context, TestAssets};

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

    fn is_read_only(&self, _path: &Path) -> bool {
        true
    }
}

/// Runs `check` with registries over the engine's assets and the files `add`
/// puts in a project root, and that root: once with every file in memory, and
/// once with them all in a `.cxassets` file. Neither may write a file.
fn check_each_source(add: fn(&mut MemorySource, &Path), check: impl Fn(&Registries, &Path)) {
    let root = std::env::temp_dir().join(format!("calyx-memory-source-{}", Uuid::new_v4()));
    let (project, engine) = (root.join("project"), root.join("engine_assets"));
    let mut source = MemorySource::default();
    let engine_assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    source.insert_folder(&dunce::canonicalize(engine_assets).unwrap(), &engine);
    add(&mut source, &project);
    let memory = AssetRegistry::new_test_with_source(
        vec![project.clone(), engine],
        Arc::new(source),
        test_render_context(),
        Registries::host_types(),
    );
    // Clips have no registered type of their own, so none would be packed.
    memory.register_asset_type::<Animation>();
    check(&memory.registries(), &project);
    assert!(!root.exists(), "nothing was written");

    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("game.cxassets");
    memory
        .write_archive(&path, &every_asset(), None)
        .expect("the assets pack");
    let archive = AssetFiles::packaged(&path, None, None)
        .and_then(|files| {
            AssetRegistry::new(files, test_render_context(), Registries::host_types())
        })
        .expect("the archive opens");
    check(&archive.registries(), archive.root_path());
    assert_eq!(
        FolderSource.paths(&root).unwrap(),
        [path],
        "nothing was written"
    );
    std::fs::remove_dir_all(root).unwrap();
}

/// The project's assets and every one of the engine's.
fn every_asset() -> AssetSelection {
    AssetSelection {
        used: vec!["engine/".into()],
        ..Default::default()
    }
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

fn add_textures(source: &mut MemorySource, project: &Path) {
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
}

#[test]
fn textures_and_heightmaps_load_from_any_source() {
    check_each_source(add_textures, |registries, project| {
        let texture = registries.assets().load::<Texture>("map").unwrap();
        let texture = texture.read();
        assert_eq!(texture.descriptor.size.width, 2);
        let heightfield = texture.heightfield().expect("the heightmap reads");
        assert_eq!(heightfield.height(1, 0), 1.0 / 65535.0);
        assert_eq!(heightfield.height(1, 1), 1.0);
        let photo: Texture = load(registries, &project.join("photo.jpg"));
        assert_eq!(photo.descriptor.size.height, 2);
    });
}

#[test]
fn engine_meshes_materials_and_skies_load_from_any_source() {
    check_each_source(
        |_, _| {},
        |registries, _| {
            let assets = registries.assets();

            let cube = assets.load::<Mesh>("engine/meshes/cube").unwrap();
            assert_eq!(cube.read().indices.len(), 36);
            let material = assets.load::<Material>("engine/materials/default").unwrap();
            let shader = material.read().shader.get_ref(registries);
            assert!(shader.is_some(), "the material's shader loads too");
            assets
                .load::<Skybox>("engine/skyboxes/prefab_studio")
                .unwrap();

            // The ids are the ones the `.meta` files name.
            let meta =
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/engine/meshes/cube.meta");
            let meta: serde_json::Value =
                serde_json::from_slice(&std::fs::read(meta).unwrap()).unwrap();
            let main_id = meta["main"]["id"].as_str().unwrap();
            assert_eq!(cube.id().to_string(), main_id);
        },
    );
}

fn add_models(source: &mut MemorySource, project: &Path) {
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
}

#[test]
fn models_load_with_the_files_they_refer_to_from_any_source() {
    check_each_source(add_models, |registries, project| {
        let assets = registries.assets();

        let two_objects: Mesh = load(registries, &project.join("obj/TwoObjects.obj"));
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
        assert!(material.read().shader.get_ref(registries).is_some());
        let image = assets
            .load::<Texture>("gltf/Materials/Materials_orm")
            .unwrap();
        assert_eq!(image.read().descriptor.size.width, 2);

        let materials = project.join("gltf/Materials.gltf");
        let images = import::dependencies(assets.source().as_ref(), &materials);
        assert!(images.contains(&project.join("gltf/Materials_orm.png")));
    });
}

fn add_shaders(source: &mut MemorySource, project: &Path) {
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
}

#[test]
fn shaders_and_their_includes_load_from_any_source() {
    check_each_source(add_shaders, |registries, project| {
        let assets = registries.assets();

        let shader = assets.load::<Shader>("shaders/kernel").unwrap();
        assert!(shader.read().source.contains("fn double"));
        let dependencies = AssetShaderLoader::new(assets)
            .dependencies(&project.join("shaders/kernel.wgsl"))
            .unwrap();
        assert!(dependencies.contains(&project.join("shaders/double.wgsl")));
        let engine = &assets.asset_paths()[1];
        assert!(dependencies.contains(&engine.join("engine/shaders/common/constants.wgsl")));
    });
}

/// The root object of the prefab [`add_json_assets`] adds.
const JSON_PREFAB_ROOT: Uuid = Uuid::from_u128(767);

fn add_json_assets(source: &mut MemorySource, project: &Path) {
    let object = JSON_PREFAB_ROOT;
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
}

#[test]
fn json_assets_load_from_any_source() {
    check_each_source(add_json_assets, |registries, project| {
        load::<Scene>(registries, &project.join("level.cxscene"));
        let prefab: Prefab = load(registries, &project.join("level.cxprefab"));
        assert_eq!(prefab.root, JSON_PREFAB_ROOT);
        load::<AnimationGraph>(registries, &project.join("graph.cxanim"));
        load::<ActionMap>(registries, &project.join("input.cxinput"));
        load::<PostProcessProfile>(registries, &project.join("look.cxpostfx"));
        let clip: Animation = load(registries, &project.join("clip.cxanimclip"));
        assert_eq!(clip.duration, 2.0);
    });
}

/// Everything a loaded asset holds that its file decides, to compare it with
/// the same asset loaded from elsewhere.
fn contents(asset: &AssetHandle<dyn Asset>) -> serde_json::Value {
    fn json<A: Asset + serde::Serialize>(asset: &AssetHandle<A>) -> serde_json::Value {
        serde_json::to_value(&*asset.read()).unwrap()
    }
    /// What the type's own file holds.
    fn saved<A: Asset>(asset: &AssetHandle<A>) -> serde_json::Value {
        let path = std::env::temp_dir().join(format!("calyx-contents-{}", Uuid::new_v4()));
        asset.read().to_file(&path).unwrap();
        let saved = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        serde_json::from_slice(&saved).unwrap()
    }
    if let Some(mesh) = asset.try_downcast::<Mesh>() {
        let mesh = mesh.read();
        let bones: BTreeMap<_, _> = mesh
            .bones
            .iter()
            .map(|(name, bone)| (name, format!("{bone:?}")))
            .collect();
        json!([
            mesh.indices,
            mesh.vertices,
            mesh.normals,
            mesh.tangents,
            mesh.uvs,
            mesh.bone_indices,
            mesh.bone_weights,
            bones
        ])
    } else if let Some(texture) = asset.try_downcast::<Texture>() {
        json!(texels(&texture.read()))
    } else if let Some(sky) = asset.try_downcast::<Skybox>() {
        json!(texels(&sky.read().texture))
    } else if let Some(shader) = asset.try_downcast::<Shader>() {
        json!(shader.read().source)
    } else if let Some(material) = asset.try_downcast::<Material>() {
        json(&material)
    } else if let Some(prefab) = asset.try_downcast::<Prefab>() {
        json(&prefab)
    } else if let Some(scene) = asset.try_downcast::<Scene>() {
        json(&scene)
    } else if let Some(graph) = asset.try_downcast::<AnimationGraph>() {
        json(&graph)
    } else if let Some(map) = asset.try_downcast::<ActionMap>() {
        json(&map)
    } else if let Some(profile) = asset.try_downcast::<PostProcessProfile>() {
        saved(&profile)
    } else if let Some(animation) = asset.try_downcast::<Animation>() {
        saved(&animation)
    } else {
        panic!("a test for this asset type is missing")
    }
}

/// Skies with colors at the ends of what each format holds.
fn add_skies(source: &mut MemorySource, project: &Path) {
    let mut add = |name: &str, image: DynamicImage, format| {
        let mut file = io::Cursor::new(Vec::new());
        image.write_to(&mut file, format).unwrap();
        source.insert(project.join(name), file.into_inner());
    };
    let ramp = |x: u32, y: u32| (y * 8 + x) as f32 / 16.0;
    let hdr = ImageBuffer::from_fn(8, 4, |x, y| match (x, y) {
        (0, 0) => Rgb([0.0; 3]),
        (1, 0) => Rgb([255.0 * f32::exp2(119.0), 1.0, 0.0]),
        (2, 0) => Rgb([128.0 * f32::exp2(-134.0); 3]),
        _ => Rgb([ramp(x, y), 1.0, ramp(y, x)]),
    });
    add("skies/hdr.hdr", hdr.into(), ImageFormat::Hdr);
    let exr = ImageBuffer::from_fn(8, 4, |x, y| match (x, y) {
        (0, 0) => Rgba([f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.5]),
        (1, 0) => Rgba([-1.5, -0.0, f32::MAX, 0.0]),
        (2, 0) => Rgba([f32::MIN_POSITIVE / 8.0, 0.1, 1e-30, 1.0]),
        _ => Rgba([ramp(x, y) / 3.0, 0.7, ramp(y, x), 1.0]),
    });
    add("skies/alpha.exr", exr.clone().into(), ImageFormat::OpenExr);
    let opaque = DynamicImage::from(exr).into_rgb32f();
    add("skies/opaque.exr", opaque.into(), ImageFormat::OpenExr);
}

/// The format, size and hash of the full-size image of `texture`.
fn texels(texture: &Texture) -> (String, [u32; 2], u64) {
    let context = test_render_context();
    let device = context.device();
    let (size, format) = (texture.descriptor.size, texture.descriptor.format);
    let row = size.width * format.block_copy_size(None).unwrap();
    let padded = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("texels"),
        size: (padded * size.height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: None,
            },
        },
        size,
    );
    context.queue().submit(Some(encoder.finish()));
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |result| result.unwrap());
    let _ = device.poll(wgpu::Maintain::Wait);
    let mut hash = std::hash::DefaultHasher::new();
    // The copy leaves the padding after each row unset.
    for padded_row in slice.get_mapped_range().chunks(padded as usize) {
        padded_row[..row as usize].hash(&mut hash);
    }
    (
        format!("{format:?}"),
        [size.width, size.height],
        hash.finish(),
    )
}

#[test]
fn every_asset_loads_the_same_from_a_folder_and_from_its_archive() {
    let assets = TestAssets::engine().copied();
    let project = assets.engine_root().with_file_name("project");
    let mut source = MemorySource::default();
    for add in [
        add_textures,
        add_skies,
        add_models,
        add_shaders,
        add_json_assets,
    ] {
        add(&mut source, &project);
    }
    for (path, content) in &source.files {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    let types = Registries::host_types();
    let folders = AssetRegistry::new_test_with_assets(
        vec![project, assets.engine_root().to_path_buf()],
        test_render_context(),
        types.clone(),
    );
    // Clips have no registered type of their own.
    folders.register_asset_type::<Animation>();
    folders.build_meta().unwrap();
    // Importing a model registers its sub-assets and lists them in its
    // `.meta`, as it has for any game someone ran before packing it.
    let mut listed = Vec::new();
    folders.search_assets("", None, &mut listed);
    for meta in listed {
        let _ = folders.load_dyn_by_id(meta.id);
    }
    let path = assets.engine_root().with_file_name("game.cxassets");
    folders.write_archive(&path, &every_asset(), None).unwrap();
    let files = AssetFiles::packaged(&path, None, None).unwrap();
    let archive = AssetRegistry::new(files, test_render_context(), types).unwrap();
    archive.register_asset_type::<Animation>();
    archive.build_meta().unwrap();

    let mut listed = Vec::new();
    folders.search_assets("", None, &mut listed);
    let mut types_seen = HashSet::new();
    for meta in &listed {
        let from_folder = folders.load_dyn_by_id(meta.id);
        let from_archive = archive.load_dyn_by_id(meta.id);
        match (from_folder, from_archive) {
            (Ok(folder), Ok(archive)) => {
                let same = contents(&folder) == contents(&archive);
                assert!(same, "{} differs", meta.name);
                types_seen.insert(meta.type_uuid);
            }
            // A shader module compiles only inside the shaders including it.
            (Err(folder), Err(archive)) => assert_eq!(folder.kind, archive.kind),
            (_, archive) => panic!("{}: {:?}", meta.name, archive.err()),
        }
        let packed = archive.asset_meta_from_id(meta.id).unwrap();
        assert_eq!(packed.name, meta.name);
        assert_eq!(packed.display_name, meta.display_name);
        assert_eq!(packed.type_uuid, meta.type_uuid);
    }
    let mut packed = Vec::new();
    archive.search_assets("", None, &mut packed);
    assert_eq!(packed.len(), listed.len());
    assert_eq!(types_seen.len(), 11, "every asset type was compared");
}
