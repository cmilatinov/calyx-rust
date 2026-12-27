//! `model` and `import` with fake tools, and `prop.py` in the real Blender.

#[path = "support/meshes.rs"]
mod meshes;
#[path = "support/painted.rs"]
mod painted;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::Duration;

use calyx_engine::assets::animation_graph::{AnimationGraph, AnimationMotion};
use calyx_engine::component::{ComponentAnimator, ComponentBone, ComponentSkinnedMesh};
use calyx_engine::utils::{uuid_from_str, TypeUuid};
use calyx_gen::concept::{concept, Studio, PERSON_PHOTOS};
use calyx_gen::gpu::{Gpu, GpuLock, GpuProbe};
use calyx_gen::image::{Part, ToolInfo};
use calyx_gen::image_to_3d::ImageTo3d;
use calyx_gen::import::import;
use calyx_gen::mesh::{Blender, MeshTool, Motion, PersonJob, PropJob, Report, PROP, REVIEW};
use calyx_gen::model::{model, Workshop};
use calyx_gen::pieces::{PiecesJob, PiecesReport};
use calyx_gen::project::Project;
use calyx_gen::stage::Stages;
use meshes::{assert_unmirrored, contents, triangles};
use painted::Game;
use serde_json::{json, Value};

const MESH: &str = "93fd32b1-7127-4c88-8e89-893512af58de";
const COLLIDER: &str = "53a682cb-a207-4c4c-8795-63f38351c7ef";
const TRANSFORM: &str = "c5b3b71f-1f14-4b5b-9881-436118684d29";

/// Writes the seed where the object goes, and remembers the seeds.
struct FakeSculptor {
    info: ToolInfo,
    seeds: RefCell<Vec<u32>>,
}

impl FakeSculptor {
    fn new() -> Self {
        Self {
            info: ToolInfo {
                model: "sculptor".into(),
                license: "MIT".into(),
                arguments: vec!["--res".into(), "512".into()],
                parts: vec![Part {
                    name: "weights".into(),
                    version: "v1".into(),
                    license: "MIT".into(),
                    sha256: vec!["hash of v1".into()],
                }],
            },
            seeds: RefCell::default(),
        }
    }

    /// The seeds of the objects made since the last call.
    fn made(&self) -> Vec<u32> {
        self.seeds.take()
    }
}

impl ImageTo3d for FakeSculptor {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn needs_mib(&self) -> u64 {
        5000
    }

    fn generate(&self, _: &Path, seed: u32, output: &Path, _: &GpuLock) -> Result<(), String> {
        self.seeds.borrow_mut().push(seed);
        std::fs::write(output, seed.to_string()).map_err(|err| err.to_string())
    }
}

/// Copies the object, and finds the first `broken` ones broken.
struct FakeMesher {
    broken: Cell<u32>,
    /// The GPU has to be free while it works.
    lock_file: PathBuf,
}

fn good_report(job: &PropJob) -> Report {
    Report {
        size: [job.size / 2.0, job.size, job.size / 4.0],
        triangles: (0..job.lods).map(|level| job.triangles >> level).collect(),
        open_edges: 0,
        loose: 0.0,
        missing: 0.0,
        made_up: 0.0,
        unpainted: 0.0,
        texture_density: 512.0,
        unfit: None,
        motion: job.person.as_ref().map(|_| Motion {
            slide: 0.001,
            sink: 0.0,
            walk_speed: 0.7,
        }),
    }
}

impl MeshTool for FakeMesher {
    fn version(&self) -> &str {
        "Mesher 1"
    }

    fn make(&self, job: &PropJob) -> Result<Option<Report>, String> {
        std::fs::File::options()
            .write(true)
            .open(&self.lock_file)
            .expect("no GPU job holds the lock");
        if job.person.is_some() {
            std::fs::write(job.folder.join(PROP), two_bones()).unwrap();
        } else {
            std::fs::copy(&job.generated, job.folder.join(PROP)).unwrap();
        }
        std::fs::write(job.folder.join(REVIEW), "views").unwrap();
        let mut report = good_report(job);
        if self.broken.get() > 0 {
            self.broken.set(self.broken.get() - 1);
            report.missing = 0.25;
        }
        Ok(Some(report))
    }

    fn pieces(&self, _: &PiecesJob) -> Result<PiecesReport, String> {
        unreachable!("a prop is no set of pieces")
    }
}

/// A GLB with a root bone that holds a hip.
fn two_bones() -> Vec<u8> {
    let gltf = json!({
        "nodes": [
            { "name": "hip", "translation": [0.0, 0.9, 0.1], "rotation": [0.0, 1.0, 0.0, 0.0] },
            { "name": "root", "children": [0] },
        ],
        "skins": [{ "joints": [1, 0] }],
    });
    let mut text = gltf.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut glb = b"glTF\x02\0\0\0".to_vec();
    glb.extend((12 + 8 + text.len() as u32 + 8).to_le_bytes());
    glb.extend((text.len() as u32).to_le_bytes());
    glb.extend(b"JSON");
    glb.extend(text);
    glb.extend(b"\0\0\0\0BIN\0");
    glb
}

struct FreeGpu;

impl GpuProbe for FreeGpu {
    fn free_mib(&self) -> Result<u64, String> {
        Ok(8000)
    }

    fn programs(&self) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
}

/// A project and a tools folder of its own for each test.
struct Setup {
    root: PathBuf,
}

impl Setup {
    fn new(name: &str) -> Self {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("model {name}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("game/asset_sources/props")).unwrap();
        std::fs::write(root.join("game/project.toml"), "").unwrap();
        Self { root }
    }

    /// The asset file of a lamp, with a concept image from an earlier run.
    fn lamp(&self, model: &str) -> PathBuf {
        let folder = self.output();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("concept-1.png"), "a lamp").unwrap();
        let prompt = "A single oil lamp, video game prop concept, whole object fully visible and \
                      centered, three-quarter view from slightly above, plain light grey \
                      background, flat even diffuse lighting, no shadows, no text";
        let record = json!({ "images": [{ "prompt": prompt, "seed": 4 }] });
        std::fs::write(folder.join("record.json"), record.to_string()).unwrap();
        self.asset(&format!(
            "description = \"oil lamp\"\nseed = 4\n[model]\n{model}"
        ))
    }

    /// The asset file of a sailor, with the photos from an earlier run.
    fn sailor(&self, model: &str) -> PathBuf {
        let lamp = self.lamp(model);
        let prompt = "Full-body studio photograph of one real sailor. Natural human proportions, \
                      average build, realistic skin, matte cloth with soft folds. The person \
                      stands upright in a T-pose, both arms raised to shoulder height and \
                      stretched out straight and level to the sides, fingers spread apart, feet a \
                      little apart, whole body visible and centered, seen exactly from the front. \
                      Plain light grey background, flat even diffuse lighting, no shadows, no \
                      text";
        let photos = PERSON_PHOTOS.map(|(name, prompt)| {
            std::fs::write(self.output().join(format!("concept-1-{name}.png")), name).unwrap();
            json!({ "prompt": prompt })
        });
        let record = json!({ "images": [{ "prompt": prompt, "seed": 1, "photos": photos }] });
        std::fs::write(self.output().join("record.json"), record.to_string()).unwrap();
        let text = format!("description = \"sailor\"\nperson = true\n[model]\n{model}");
        std::fs::write(&lamp, text).unwrap();
        lamp
    }

    fn asset(&self, text: &str) -> PathBuf {
        let path = self.root.join("game/asset_sources/props/lamp.toml");
        std::fs::write(&path, text).unwrap();
        path
    }

    fn output(&self) -> PathBuf {
        self.root.join("game/assets/calyx_gen/props/lamp")
    }

    fn mesher(&self, broken: u32) -> FakeMesher {
        FakeMesher {
            broken: Cell::new(broken),
            lock_file: self.gpu().lock_file,
        }
    }

    fn gpu(&self) -> Gpu {
        Gpu {
            probe: Box::new(FreeGpu),
            lock_file: self.root.join("gpu.lock"),
            poll: Duration::from_millis(1),
        }
    }

    fn model(
        &self,
        tool: &dyn ImageTo3d,
        mesh: &dyn MeshTool,
        asset: &Path,
    ) -> Result<String, String> {
        let mut out = Vec::new();
        let shop = Workshop {
            project: &Project::open(&self.root.join("game"))?,
            tool,
            mesh,
            gpu: &self.gpu(),
            stages: &Stages::new(&self.root.join("tools")),
        };
        model(&shop, &[asset.to_path_buf()], &mut out)?;
        Ok(String::from_utf8(out).unwrap())
    }

    fn import(&self, asset: &Path) -> Result<(), String> {
        let project = Project::open(&self.root.join("game"))?;
        import(&project, &[asset.to_path_buf()], &mut Vec::new())
    }

    fn text(&self, file: &str) -> String {
        std::fs::read_to_string(self.output().join(file)).unwrap()
    }

    fn json(&self, file: &str) -> Value {
        serde_json::from_str(&self.text(file)).unwrap()
    }
}

#[test]
fn a_prop_and_where_it_came_from_are_written() {
    let setup = Setup::new("record");
    let lamp = setup.lamp("size = 0.4\nseed = 9\nlods = 2");
    setup
        .model(&FakeSculptor::new(), &setup.mesher(0), &lamp)
        .unwrap();
    assert_eq!(setup.text("lamp_mesh.glb"), "9");
    assert_eq!(setup.text("lamp_review.png"), "views");
    let record = setup.json("model-record.json");
    assert_eq!(record["asset"], "props/lamp");
    assert_eq!(record["model"], "sculptor");
    assert_eq!(record["license"], "MIT");
    assert_eq!(record["mesh_tool"], "Mesher 1");
    assert_eq!(record["seed"], 9);
    assert_eq!(record["report"]["triangles"], json!([3000, 1500]));
    assert_eq!(record["concept"]["file"], "concept-1.png");
    assert_eq!(record["concept"]["record"]["images"][0]["seed"], 4);
}

#[test]
fn a_broken_prop_is_made_again_with_the_next_seed() {
    let setup = Setup::new("retries");
    let lamp = setup.lamp("size = 0.4\nseed = 9");
    let tool = FakeSculptor::new();
    let said = setup.model(&tool, &setup.mesher(2), &lamp).unwrap();
    assert!(said.contains("25.0% of the generated surface"), "{said}");
    assert_eq!(tool.made(), [9, 10, 11]);
    assert_eq!(setup.text("lamp_mesh.glb"), "11");
    let rejected = &setup.json("model-record.json")["rejected"];
    assert_eq!(rejected[1]["seed"], 10);

    // It gives up after the third, and keeps the last good prop.
    let err = setup.model(&tool, &setup.mesher(9), &lamp).unwrap_err();
    assert!(err.contains("props/lamp"), "{err}");
    assert_eq!(setup.text("lamp_mesh.glb"), "11");
    assert!(tool.made().is_empty(), "generated objects are kept");
}

#[test]
fn only_a_new_image_or_seed_is_generated_again() {
    let setup = Setup::new("stages");
    let tool = FakeSculptor::new();
    let mesher = setup.mesher(0);
    setup
        .model(&tool, &mesher, &setup.lamp("size = 0.4"))
        .unwrap();
    assert_eq!(tool.made(), [1]);
    setup
        .model(&tool, &mesher, &setup.lamp("size = 2.0\ntriangles = 500"))
        .unwrap();
    assert!(tool.made().is_empty());
    let lamp = setup.lamp("size = 0.4");
    std::fs::write(setup.output().join("concept-1.png"), "another lamp").unwrap();
    setup.model(&tool, &mesher, &lamp).unwrap();
    assert_eq!(tool.made(), [1]);
}

#[test]
fn mistakes_stop_before_anything_is_generated() {
    let setup = Setup::new("mistakes");
    let tool = FakeSculptor::new();
    let refused = |asset: PathBuf, message: &str| {
        let err = setup.model(&tool, &setup.mesher(0), &asset).unwrap_err();
        assert!(err.contains(message), "{err}");
    };
    refused(setup.lamp("size = 0"), "more than 0 meters");
    refused(setup.lamp("size = 1\ntexture = 1000"), "texture");
    refused(setup.lamp("size = 1\nlods = 9"), "50 triangles");
    refused(setup.lamp("size = 1\nlods = 99"), "50 triangles");
    refused(setup.lamp("size = 1\nconcept = 2"), "calyx_gen concept");
    refused(setup.asset("description = \"oil lamp\""), "[model]");
    // The image is still that of the oil lamp.
    let other = setup.asset("description = \"desk lamp\"\nseed = 4\n[model]\nsize = 1");
    refused(other, "calyx_gen concept");
    assert!(tool.made().is_empty());
    assert!(setup.import(&setup.lamp("size = 1")).is_err());
}

#[test]
fn a_prefab_has_the_mesh_and_a_collider() {
    let setup = Setup::new("prefab");
    let tool = FakeSculptor::new();
    let lamp = setup.lamp("size = 0.4");
    setup.model(&tool, &setup.mesher(0), &lamp).unwrap();
    setup.import(&lamp).unwrap();
    let model = "calyx_gen/props/lamp/lamp_mesh";
    let mesh = uuid_from_str(&format!("{model}/lamp_LOD0")).to_string();
    let prefab = setup.json("lamp.cxprefab");
    let root = prefab["root"].as_str().unwrap();
    let object = &prefab["data"]["components"][root];
    assert_eq!(object[MESH]["mesh"], *mesh);
    assert_eq!(object[COLLIDER]["shape"]["ConvexHull"]["mesh"], *mesh);
    let meta = setup.json("lamp_mesh.meta");
    assert_eq!(meta["main"]["name"], model);
    assert_eq!(meta["inner"][0]["id"], *mesh);

    let lamp = setup.lamp("size = 0.4\ncollider = \"box\"");
    setup.import(&lamp).unwrap();
    let prefab = setup.json("lamp.cxprefab");
    assert_eq!(prefab["root"], root);
    let objects = &prefab["data"]["components"];
    assert!(objects[root][COLLIDER].is_null());
    let child = prefab["data"]["hierarchy"][root][0].as_str().unwrap();
    assert_eq!(
        objects[child][COLLIDER]["shape"]["Cuboid"]["half_extents"],
        json!([0.1, 0.2, 0.05])
    );
    assert_eq!(
        objects[child][TRANSFORM]["transform"]["position"],
        json!([0.0, 0.2, 0.0])
    );
}

#[test]
fn a_prop_made_again_keeps_every_id() {
    let setup = Setup::new("ids");
    let tool = FakeSculptor::new();
    let files = ["lamp.meta", "lamp_mesh.meta", "lamp.cxprefab"];
    let made = |settings: &str| {
        let lamp = setup.lamp(settings);
        setup.model(&tool, &setup.mesher(0), &lamp).unwrap();
        setup.import(&lamp).unwrap();
        files.map(|file| setup.text(file))
    };
    let before = made("size = 0.4\nseed = 1");
    for file in files {
        std::fs::remove_file(setup.output().join(file)).unwrap();
    }
    assert_eq!(made("size = 0.8\nseed = 2\nlods = 3"), before);
}

/// The center of a box and half its size.
type Block = ([f32; 3], [f32; 3]);

#[test]
fn a_person_stands_and_walks_on_their_bones() {
    let setup = Setup::new("person");
    let sailor = setup.sailor("size = 1.8");
    let sculptor = FakeSculptor::new();
    let said = setup.model(&sculptor, &setup.mesher(0), &sailor).unwrap();
    assert!(said.contains("walks at 0.70 m/s"), "{said}");
    let record = setup.json("model-record.json");
    // The body and the head are objects of their own.
    assert_eq!(sculptor.made(), [1, 1]);
    assert_eq!(record["concept"]["photos"].as_array().unwrap().len(), 2);

    setup.import(&sailor).unwrap();
    let model = "calyx_gen/props/lamp/lamp_mesh";
    let part = |name: &str| uuid_from_str(&format!("{model}/{name}")).to_string();
    let prefab = setup.json("lamp.cxprefab");
    let (objects, hierarchy) = (&prefab["data"]["components"], &prefab["data"]["hierarchy"]);
    let root = prefab["root"].as_str().unwrap();
    assert!(objects[root][MESH].is_null());
    let skinned = &objects[root][&ComponentSkinnedMesh::type_uuid().to_string()];
    assert_eq!(skinned["mesh"], *part("lamp_LOD0"));
    assert_eq!(skinned["root_bone"], root);

    // The root holds the capsule and the root bone, and that holds the hip.
    let child = |object: &str, index: usize| hierarchy[object][index].as_str().unwrap();
    let capsule = &objects[child(root, 0)][COLLIDER]["shape"]["Capsule"];
    // It reaches from the floor to the top of the head.
    let reach = capsule["height"].as_f64().unwrap() + capsule["radius"].as_f64().unwrap();
    assert!((reach - 0.9).abs() < 1e-9);
    let hip = &objects[child(child(root, 1), 0)];
    assert_eq!(hip[&ComponentBone::type_uuid().to_string()]["name"], "hip");
    assert_eq!(
        hip[TRANSFORM]["transform"]["position"],
        json!([0.0, 0.9, 0.1])
    );
    assert_eq!(
        hip[TRANSFORM]["transform"]["rotation"],
        json!([0.0, 1.0, 0.0, 0.0])
    );

    // The engine reads the graph, which starts with standing.
    let graph: AnimationGraph = serde_json::from_str(&setup.text("lamp_moves.cxanim")).unwrap();
    let animator = &objects[root][&ComponentAnimator::type_uuid().to_string()];
    assert_eq!(
        animator["animation_graph"],
        setup.json("lamp_moves.meta")["main"]["id"]
    );
    let states: Vec<_> = graph.node_weights().collect();
    assert_eq!(graph.start_node, Some(states[0].id));
    assert_eq!(graph.parameters[0].name, "walking");
    for (state, name) in states.iter().zip(["idle", "walk"]) {
        assert_eq!(state.name, name);
        let AnimationMotion::AnimationClip(clip) = &state.motion else {
            panic!("{name} is no clip");
        };
        assert_eq!(serde_json::to_value(&clip.animation).unwrap(), *part(name));
    }
}

#[test]
fn a_person_has_no_levels_of_detail() {
    let setup = Setup::new("person lods");
    let sailor = setup.sailor("size = 1.8\nlods = 2");
    let said = setup
        .model(&FakeSculptor::new(), &setup.mesher(0), &sailor)
        .unwrap_err();
    assert!(said.contains("leave out lods"), "{said}");
}

#[test]
fn a_person_who_cannot_stand_or_walk_is_rejected() {
    let person = PersonJob {
        head: PathBuf::new(),
        head_photo: PathBuf::new(),
        body_photo: PathBuf::new(),
        photo: PathBuf::new(),
    };
    let job = PropJob {
        generated: PathBuf::new(),
        folder: PathBuf::new(),
        name: "sailor".to_string(),
        size: 1.8,
        triangles: 2000,
        texture: None,
        texture_density: None,
        lods: 1,
        person: Some(person),
    };
    let faults = |change: fn(&mut Report)| {
        let mut report = good_report(&job);
        change(&mut report);
        report.faults(&job).join(", ")
    };
    assert_eq!(faults(|_| {}), "");
    assert_eq!(faults(|report| report.unpainted = 0.02), "");
    assert!(faults(|report| report.unpainted = 0.04).contains("no color"));
    assert!(faults(|report| report.unfit = Some("no legs".into())).contains("no legs"));
    let moves = |slide, sink| Motion {
        slide,
        sink,
        walk_speed: 1.0,
    };
    let mut report = good_report(&job);
    report.motion = Some(moves(0.03, 0.0));
    assert!(report.faults(&job)[0].contains("slides"));
    report.motion = Some(moves(0.0, 0.02));
    assert!(report.faults(&job)[0].contains("sinks"));
}

/// Writes a GLB of `boxes`.
fn write_boxes(path: &Path, boxes: &[Block]) {
    let mut points: Vec<[f32; 3]> = Vec::new();
    let mut corners: Vec<u32> = Vec::new();
    for (center, half) in boxes {
        for axis in 0..3 {
            for side in [-1.0, 1.0] {
                let (across, up) = ((axis + 1) % 3, (axis + 2) % 3);
                // A generated object has many small triangles.
                let [wide, high] = [across, up].map(|axis| (half[axis] / 0.01).ceil() as u32);
                for (i, j) in (0..wide).flat_map(|i| (0..high).map(move |j| (i, j))) {
                    let first = points.len() as u32;
                    for (u, v) in [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)] {
                        let mut point = *center;
                        point[axis] += side * half[axis];
                        point[across] += (2.0 * u as f32 / wide as f32 - 1.0) * half[across];
                        point[up] += (2.0 * v as f32 / high as f32 - 1.0) * half[up];
                        points.push(point);
                    }
                    let order = if side > 0.0 {
                        [0, 1, 2, 0, 2, 3]
                    } else {
                        [0, 2, 1, 0, 3, 2]
                    };
                    corners.extend(order.map(|corner| first + corner));
                }
            }
        }
    }
    let mut bin: Vec<u8> = points
        .iter()
        .flatten()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let split = bin.len();
    // Every piece of a side shows the whole texture, which has one color.
    let corner = |k: usize| [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]][k % 4];
    bin.extend(
        (0..points.len())
            .flat_map(corner)
            .flat_map(|v| v.to_le_bytes()),
    );
    let places = bin.len();
    let mut texture = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(64, 64, image::Rgb([231, 124, 89]))
        .write_to(&mut texture, image::ImageFormat::Png)
        .unwrap();
    let mut texture = texture.into_inner();
    texture.resize(texture.len().next_multiple_of(4), 0);
    bin.extend(&texture);
    let pixels = bin.len();
    bin.extend(corners.iter().flat_map(|v| v.to_le_bytes()));
    let bound = |pick: fn(f32, f32) -> f32| {
        points
            .iter()
            .copied()
            .reduce(|a, b| [0, 1, 2].map(|i| pick(a[i], b[i])))
            .unwrap()
    };
    let mut text = json!({
        "asset": { "version": "2.0" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0 }],
        "materials": [{ "pbrMetallicRoughness": {
            "baseColorTexture": { "index": 0 }, "roughnessFactor": 0.7, "metallicFactor": 0.0,
        }}],
        "textures": [{ "source": 0 }],
        "images": [{ "bufferView": 2, "mimeType": "image/png" }],
        "meshes": [{ "primitives": [{
            "attributes": { "POSITION": 0, "TEXCOORD_0": 2 }, "indices": 1, "material": 0,
        }]}],
        "accessors": [
            { "bufferView": 0, "componentType": 5126, "count": points.len(), "type": "VEC3",
              "min": bound(f32::min), "max": bound(f32::max) },
            { "bufferView": 3, "componentType": 5125, "count": corners.len(), "type": "SCALAR" },
            { "bufferView": 1, "componentType": 5126, "count": points.len(), "type": "VEC2" },
        ],
        "bufferViews": [
            { "buffer": 0, "byteOffset": 0, "byteLength": split },
            { "buffer": 0, "byteOffset": split, "byteLength": places - split },
            { "buffer": 0, "byteOffset": places, "byteLength": pixels - places },
            { "buffer": 0, "byteOffset": pixels, "byteLength": bin.len() - pixels },
        ],
        "buffers": [{ "byteLength": bin.len() }],
    })
    .to_string()
    .into_bytes();
    while text.len() % 4 != 0 {
        text.push(b' ');
    }
    let mut glb = b"glTF".to_vec();
    let total = 12 + 8 + text.len() + 8 + bin.len();
    for part in [2, total as u32, text.len() as u32] {
        glb.extend(part.to_le_bytes());
    }
    glb.extend(b"JSON");
    glb.extend(&text);
    glb.extend((bin.len() as u32).to_le_bytes());
    glb.extend(b"BIN\0");
    glb.extend(&bin);
    std::fs::write(path, glb).unwrap();
}

/// Makes two halves lying apart with seed 1, and its object with later seeds.
struct Carpenter {
    /// Made of a photo as small as [`HEAD_PHOTO`].
    head: Vec<Block>,
    info: ToolInfo,
    object: Vec<Block>,
}

impl Carpenter {
    fn new(object: Vec<Block>) -> Self {
        Self {
            info: FakeSculptor::new().info,
            object,
            head: head_boxes(),
        }
    }
}

impl ImageTo3d for Carpenter {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn needs_mib(&self) -> u64 {
        0
    }

    fn generate(&self, photo: &Path, seed: u32, output: &Path, _: &GpuLock) -> Result<(), String> {
        let is_head = image::image_dimensions(photo).is_ok_and(|(width, _)| width == HEAD_PHOTO);
        if is_head {
            write_boxes(output, &self.head);
        } else if seed == 1 {
            let half = |y| ([0.0, y, 0.0], [0.5, 0.05, 0.3]);
            write_boxes(output, &[half(0.7), half(0.1)]);
        } else {
            write_boxes(output, &self.object);
        }
        Ok(())
    }
}

/// The width of the photo of a head.
const HEAD_PHOTO: u32 = 256;

/// A head on a neck that ends in shoulders.
fn head_boxes() -> Vec<Block> {
    vec![
        ([0.0, 0.7, 0.0], [0.25, 0.3, 0.27]),
        ([0.0, 0.25, 0.0], [0.14, 0.2, 0.14]),
        ([0.0, 0.03, 0.0], [0.4, 0.03, 0.2]),
    ]
}

/// The photo `size` pixels wide of `boxes` from the front, which fills it to `high`
/// meters.
fn photo(boxes: &[Block], size: u32, high: f32) -> image::RgbImage {
    let meters = 1.1 * high / size as f32;
    image::RgbImage::from_fn(size, size, |x, y| {
        let x = (x as f32 - size as f32 / 2.0) * meters;
        let y = 1.05 * high - y as f32 * meters;
        let hit = |(middle, half): &Block| {
            (x - middle[0]).abs() < half[0] && (y - middle[1]).abs() < half[1]
        };
        image::Rgb(match boxes.iter().any(hit) {
            true => [200, 40, 40],
            false => [220; 3],
        })
    })
}

/// A table with a box on its front right corner, for who looks at its front.
fn table_boxes() -> Vec<Block> {
    let leg = |x, z| ([x, 0.33, z], [0.04, 0.33, 0.04]);
    vec![
        ([0.0, 0.7, 0.0], [0.5, 0.05, 0.3]),
        leg(-0.4, -0.2),
        leg(-0.4, 0.2),
        leg(0.4, -0.2),
        leg(0.4, 0.2),
        ([0.4, 0.85, 0.2], [0.1, 0.1, 0.1]),
    ]
}

/// Four drawers in front of a block, with gaps of 4 of the 320 voxels.
fn drawer_boxes() -> Vec<Block> {
    let drawer = |y| ([0.0, y, 0.0], [0.35, 0.125 - 2.0 / 320.0, 0.06]);
    let mut parts = [-0.375, -0.125, 0.125, 0.375].map(drawer).to_vec();
    parts.push(([0.0, 0.0, -0.3], [0.35, 0.5, 0.25]));
    parts
}

/// Run with `cargo test -p calyx_gen --test model -- --ignored`.
#[test]
#[ignore = "needs an installed Blender"]
fn a_prop_from_blender_follows_the_vibe() {
    let game = Game::new("vibe prop");
    let vibe = include_str!("support/vibe.toml");
    let concepts = |studio: &Studio, assets: &[PathBuf], out: &mut dyn std::io::Write| {
        concept(studio, assets, None, out)
    };
    let paint = |file: &Path| {
        let files = [file.to_path_buf()];
        game.run(concepts, &files, &|_, _| [128; 3]).unwrap();
    };
    paint(&game.asset("vibe.toml", vibe));
    game.asset("vibe.toml", &format!("{vibe}sheet = 1"));
    let settings = "description = \"table\"\n[model]\nsize = 1.6\ntriangles = 400\nseed = 2";
    let table = game.asset("table.toml", settings);
    paint(&table);
    let tools = game.sources().join("tools");
    let shop = Workshop {
        project: &game.project(),
        tool: &Carpenter::new(table_boxes()),
        mesh: &Blender::find(None).unwrap(),
        gpu: &game.gpu(),
        stages: &Stages::new(&tools),
    };
    model(&shop, &[table], &mut Vec::new()).unwrap();

    let record = std::fs::read(game.output("table/model-record.json")).unwrap();
    let record: Value = serde_json::from_slice(&record).unwrap();
    let density = record["report"]["texture_density"].as_f64().unwrap();
    // A texture has a power of two pixels, so it is within a factor of 1.42.
    assert!((360.0..=725.0).contains(&density), "{density}");
    // The red table moves a part of the way to the rusty red.
    let moved = record["correction"]["color_moved"].as_f64().unwrap();
    assert!((0.01..0.1).contains(&moved), "{moved}");
}

/// Run with `cargo test -p calyx_gen --test model -- --ignored`.
#[test]
#[ignore = "needs an installed Blender"]
fn blender_makes_a_prop_and_rejects_a_broken_one() {
    let setup = Setup::new("blender");
    let table = setup.lamp("size = 1.6\ntriangles = 400\ntexture = 256\nlods = 2");
    let said = setup
        .model(
            &Carpenter::new(table_boxes()),
            &Blender::find(None).unwrap(),
            &table,
        )
        .unwrap();
    assert!(said.contains("in loose parts"), "{said}");
    let record = setup.json("model-record.json");
    assert_eq!(record["seed"], 2);
    let report: Report = serde_json::from_value(record["report"].clone()).unwrap();
    for (found, wanted) in report.size.into_iter().zip([1.6, 1.52, 0.96]) {
        assert!((found - wanted).abs() < 0.03, "{:?}", report.size);
    }

    let glb = std::fs::read(setup.output().join("lamp_mesh.glb")).unwrap();
    let (gltf, bin) = contents(&glb);
    let names = |list: &str| -> Vec<String> {
        let list = gltf[list].as_array().unwrap().iter();
        list.map(|entry| entry["name"].as_str().unwrap().to_string())
            .collect()
    };
    let mut nodes = names("nodes");
    nodes.sort();
    assert_eq!(nodes, ["lamp_LOD0", "lamp_LOD1"]);
    let mut images = names("images");
    images.sort();
    assert_eq!(
        images,
        ["lamp_color", "lamp_normal", "lamp_roughness_metalness"]
    );
    for image in gltf["images"].as_array().unwrap() {
        assert_eq!(image["mimeType"], "image/png");
    }
    for mesh in gltf["meshes"].as_array().unwrap() {
        let position = mesh["primitives"][0]["attributes"]["POSITION"]
            .as_u64()
            .unwrap();
        let accessor = &gltf["accessors"][position as usize];
        let base = accessor["min"][1].as_f64().unwrap();
        assert!(base.abs() < 0.03, "it stands at {base}");
    }

    // The generated table has one color, and so has every part of the texture with its
    // margin, also where the bake finds nothing.
    let color = gltf["images"]
        .as_array()
        .unwrap()
        .iter()
        .find(|image| image["name"] == "lamp_color")
        .unwrap();
    let view = &gltf["bufferViews"][color["bufferView"].as_u64().unwrap() as usize];
    let [start, length] =
        ["byteOffset", "byteLength"].map(|key| view[key].as_u64().unwrap_or(0) as usize);
    let color = image::load_from_memory(&bin[start..start + length])
        .unwrap()
        .to_rgb8();
    for corner in triangles(&gltf, bin).values().flatten().flatten() {
        let [u, v] = corner.texture.map(|at| (at * 256.0) as i32);
        for (x, y) in [(u - 3, v), (u + 3, v), (u, v - 3), (u, v + 3)] {
            let [x, y] = [x, y].map(|at| at.clamp(0, 255) as u32);
            let seen = color.get_pixel(x, y).0;
            let close = seen.iter().zip([231u8, 124, 89]);
            assert!(
                close.clone().all(|(a, b)| a.abs_diff(b) < 12),
                "{seen:?} at {x}, {y}"
            );
        }
    }

    // Calyx is left-handed, so the right of who looks at the front, along -Z, is
    // -X there. The box is as high as the prop.
    for (name, triangles) in triangles(&gltf, bin) {
        assert_unmirrored(&name, &triangles);
        let box_corners: Vec<_> = triangles
            .iter()
            .flatten()
            .filter(|c| c.at[1] > 1.4)
            .collect();
        assert!(box_corners.len() > 3, "{name} has no box");
        for corner in box_corners {
            let [x, _, z] = corner.at;
            assert!(x < -0.4 && z > 0.1, "the box of {name} is at {x}, {z}");
        }
    }
}

/// Run with `cargo test -p calyx_gen --test model -- --ignored`.
#[test]
#[ignore = "needs an installed Blender"]
fn narrow_gaps_do_not_tear_a_prop() {
    let setup = Setup::new("drawers");
    let chest = setup.lamp("size = 1.0\ntriangles = 400\ntexture = 256\nseed = 2");
    let said = setup
        .model(
            &Carpenter::new(drawer_boxes()),
            &Blender::find(None).unwrap(),
            &chest,
        )
        .unwrap();
    assert!(!said.contains("rejected"), "{said}");
}

/// A person of boxes 1.8 m high, whose hands are at `hands`, left out for a
/// T-pose.
fn person_boxes(hands: Option<f32>) -> Vec<Block> {
    let mut boxes = vec![
        ([0.0, 1.15, 0.0], [0.18, 0.3, 0.12]),
        ([0.0, 1.5, 0.0], [0.05, 0.08, 0.05]),
        ([0.0, 1.68, 0.0], [0.09, 0.12, 0.1]),
    ];
    for side in [-1.0, 1.0] {
        boxes.push(([side * 0.12, 0.45, 0.0], [0.07, 0.45, 0.07]));
        boxes.push(([side * 0.12, 0.05, 0.08], [0.06, 0.05, 0.14]));
        boxes.push(match hands {
            None => ([side * 0.54, 1.38, 0.0], [0.4, 0.05, 0.05]),
            Some(y) => ([side * 0.23, y, 0.0], [0.05, 0.38, 0.05]),
        });
    }
    boxes
}

/// Run with `cargo test -p calyx_gen --test model -- --ignored`.
#[test]
#[ignore = "needs an installed Blender"]
fn blender_gives_a_person_a_skeleton_that_moves() {
    let setup = Setup::new("blender person");
    let settings = "size = 1.8\ntriangles = 2000\ntexture = 256\nseed = 2";
    let blender = Blender::find(None).unwrap();
    let sailor = setup.sailor(settings);
    let save = |file: &str, photo: image::RgbImage| {
        photo.save(setup.output().join(file)).unwrap();
    };
    for file in ["concept-1.png", "concept-1-body.png"] {
        save(file, photo(&person_boxes(None), 1024, 1.8));
    }
    save("concept-1-head.png", photo(&head_boxes(), HEAD_PHOTO, 1.0));
    setup
        .model(&Carpenter::new(person_boxes(None)), &blender, &sailor)
        .unwrap();
    let report = setup.json("model-record.json")["report"].clone();
    let report: Report = serde_json::from_value(report).unwrap();
    let motion = report.motion.unwrap();
    assert!((0.4..1.5).contains(&motion.walk_speed), "{motion:?}");

    let glb = std::fs::read(setup.output().join("lamp_mesh.glb")).unwrap();
    let (gltf, _) = contents(&glb);
    // The capsule is as high as the size says.
    let position = &gltf["meshes"][0]["primitives"][0]["attributes"]["POSITION"];
    let bounds = &gltf["accessors"][position.as_u64().unwrap() as usize];
    for (axis, size) in report.size.into_iter().enumerate() {
        let [low, high] = ["min", "max"].map(|end| bounds[end][axis].as_f64().unwrap());
        assert!((high - low - size).abs() < 1e-3, "{:?}", report.size);
    }
    assert!((report.size[1] - 1.8).abs() < 1e-3 && report.size[0] > 1.85);
    let mut clips: Vec<_> = gltf["animations"].as_array().unwrap().iter().collect();
    clips.sort_by_key(|clip| clip["name"].as_str());
    let names: Vec<_> = clips.iter().map(|clip| &clip["name"]).collect();
    assert_eq!(names, ["idle", "walk"]);
    // The engine moves at most 100 bones and mixes four for a point.
    assert_eq!(gltf["skins"][0]["joints"].as_array().unwrap().len(), 53);
    let mesh = &gltf["meshes"][0]["primitives"][0]["attributes"];
    assert!(mesh["JOINTS_1"].is_null() && !mesh["JOINTS_0"].is_null());

    let mut limping = person_boxes(None);
    let foot = limping
        .iter_mut()
        .find(|(center, _)| center[0] > 0.0 && center[1] < 0.1);
    foot.unwrap().0[1] += 0.08;
    let leg = limping
        .iter_mut()
        .find(|(center, _)| center[0] > 0.0 && center[1] == 0.45);
    leg.unwrap().0[1] += 0.08;
    let odd = [
        (person_boxes(Some(1.05)), "arms are not stretched out"),
        (limping, "feet are not level"),
    ];
    for (number, (body, fault)) in odd.into_iter().enumerate() {
        let mut shown = Vec::new();
        let shop = Workshop {
            project: &Project::open(&setup.root.join("game")).unwrap(),
            tool: &Carpenter::new(body),
            mesh: &blender,
            gpu: &setup.gpu(),
            stages: &Stages::new(&setup.root.join(format!("other tools {number}"))),
        };
        // It goes on with the next seeds.
        let said = model(&shop, std::slice::from_ref(&sailor), &mut shown).unwrap_err();
        let shown = String::from_utf8(shown).unwrap();
        assert_eq!(shown.matches(fault).count(), 3, "{said}: {shown}");
    }
}
