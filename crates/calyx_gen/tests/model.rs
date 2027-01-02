//! `model` and `import` with fake tools, and `prop.py` in the real Blender.

#[path = "support/meshes.rs"]
mod meshes;
#[path = "support/painted.rs"]
mod painted;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::Duration;

use calyx_authoring::tools;
use calyx_engine::utils::uuid_from_str;
use calyx_gen::catalog::Catalog;
use calyx_gen::colab::{Job, Machine, Units};
use calyx_gen::colab_object;
use calyx_gen::concept::{concept, Studio};
use calyx_gen::gpu::{Gpu, GpuLock, GpuProbe};
use calyx_gen::image::{Part, ToolInfo};
use calyx_gen::image_to_3d::ImageTo3d;
use calyx_gen::import::import;
use calyx_gen::mesh::{Blender, MeshTool, PropJob, Report, PROP, REVIEW};
use calyx_gen::model::{model, Workshop};
use calyx_gen::pieces::{PiecesJob, PiecesReport};
use calyx_gen::project::Project;
use calyx_gen::queue::{Kind, Queue, Worker};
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
    /// What it writes in place of the seed.
    object: Option<Vec<u8>>,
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
            object: None,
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
        let object = self.object.clone();
        std::fs::write(output, object.unwrap_or(seed.to_string().into()))
            .map_err(|err| err.to_string())
    }
}

/// A GLB with `image` as the color and the roughness of a prop called `lamp`.
fn painted_glb(image: &image::RgbImage) -> Vec<u8> {
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let mut png = png.into_inner();
    let view = json!({ "byteLength": png.len() });
    png.resize(png.len().next_multiple_of(4), 0);
    let gltf = json!({
        "buffers": [{ "byteLength": png.len() }],
        "bufferViews": [view.clone(), view],
        "images": [
            { "name": "lamp_color", "bufferView": 0 },
            { "name": "lamp_roughness_metalness", "bufferView": 1 },
        ],
    });
    let mut gltf = gltf.to_string().into_bytes();
    gltf.resize(gltf.len().next_multiple_of(4), b' ');
    let length = |bytes: usize| (bytes as u32).to_le_bytes();
    let whole = 12 + 8 + gltf.len() + 8 + png.len();
    let (gltf_length, png_length) = (length(gltf.len()), length(png.len()));
    [
        &b"glTF"[..],
        &length(2),
        &length(whole),
        &gltf_length,
        b"JSON",
        &gltf,
        &png_length,
        b"BIN\0",
        &png,
    ]
    .concat()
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
        picture_match: None,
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
        std::fs::copy(&job.generated, job.folder.join(PROP)).unwrap();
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

struct FreeGpu;

impl GpuProbe for FreeGpu {
    fn free_mib(&self) -> Result<u64, String> {
        Ok(8000)
    }

    fn total_mib(&self) -> Result<u64, String> {
        Ok(8192)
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
        self.model_with(tool, Err("Pixal3D is not installed".into()), mesh, asset)
    }

    fn model_with(
        &self,
        tool: &dyn ImageTo3d,
        pixal3d: Result<&dyn ImageTo3d, String>,
        mesh: &dyn MeshTool,
        asset: &Path,
    ) -> Result<String, String> {
        let mut out = Vec::new();
        let shop = Workshop {
            project: &Project::open(&self.root.join("game"))?,
            tool,
            pixal3d,
            mesh,
            gpu: &self.gpu(),
            stages: &Stages::new(&self.root.join("tools")),
            colab: &colab_object::info(&Catalog::built_in(), &colab_object::PROP)?,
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
fn a_file_can_ask_for_another_generator() {
    let setup = Setup::new("generator");
    let settings = "size = 0.4\ngenerator = \"pixal3d\"";
    let lamp = setup.lamp(settings);
    let (usual, mut pixal3d) = (FakeSculptor::new(), FakeSculptor::new());
    pixal3d.info.model = "pixels".into();
    pixal3d.info.parts[0].sha256 = vec!["hash of its weights".into()];
    let mesher = setup.mesher(0);

    let err = setup.model(&usual, &mesher, &lamp).unwrap_err();
    assert!(err.contains("Pixal3D is not installed"), "{err}");

    setup
        .model_with(&usual, Ok(&pixal3d), &mesher, &lamp)
        .unwrap();
    assert_eq!((usual.made(), pixal3d.made()), (vec![], vec![1]));
    assert_eq!(setup.json("model-record.json")["model"], "pixels");

    // The queue has only TRELLIS.2, and would rent a machine for nothing.
    let tools = setup.root.join("tools");
    let (catalog, stages) = (Catalog::built_in(), Stages::new(&tools));
    let project = Project::open(&setup.root.join("game")).unwrap();
    let err = Queue::new(&tools, &catalog, &stages)
        .add(Kind::Prop, &project, &[lamp], &mut Vec::new())
        .unwrap_err();
    assert!(err.contains("props/lamp"), "{err}");
}

/// Writes `object` for every item of the queue.
struct FakeColab(&'static str);

impl Machine for FakeColab {
    fn start(&self) -> Result<Option<String>, String> {
        Ok(Some("L4".to_string()))
    }

    fn is_running(&self) -> Result<bool, String> {
        Ok(false)
    }

    fn run(&self, job: &Job) -> Result<(), String> {
        for (_, object) in &job.outputs {
            std::fs::write(object, self.0).unwrap();
        }
        Ok(())
    }

    fn units(&self) -> Result<Units, String> {
        Err("nobody asks".to_string())
    }

    fn stop(&self) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn an_object_from_colab_is_used_and_never_replaced_by_a_local_one() {
    let setup = Setup::new("colab");
    let lamp = setup.lamp("size = 0.4\nseed = 9");
    let (tools, catalog) = (setup.root.join("tools"), Catalog::built_in());
    let stages = Stages::new(&tools);
    let queue = Queue::new(&tools, &catalog, &stages);
    let project = Project::open(&setup.root.join("game")).unwrap();
    queue
        .add(
            Kind::Prop,
            &project,
            std::slice::from_ref(&lamp),
            &mut Vec::new(),
        )
        .unwrap();
    let worker = Worker {
        machine: &FakeColab("from Colab"),
        lock_file: setup.root.join("colab.lock"),
        poll: Duration::from_millis(1),
        idle: Duration::ZERO,
    };
    queue.run(&worker, &mut Vec::new()).unwrap();

    // The fake mesher looks whether the GPU is free, and nothing local used it yet.
    std::fs::write(setup.gpu().lock_file, "").unwrap();
    let tool = FakeSculptor::new();
    setup.model(&tool, &setup.mesher(0), &lamp).unwrap();
    assert_eq!(setup.text("lamp_mesh.glb"), "from Colab");
    let record = setup.json("model-record.json");
    assert_eq!(record["model"], "TRELLIS.2");
    assert_eq!(record["seed"], 9);
    let err = setup.model(&tool, &setup.mesher(1), &lamp).unwrap_err();
    assert!(err.contains("props/lamp"), "{err}");
    assert!(tool.made().is_empty());

    // Another seed was not made on Colab.
    let lamp = setup.lamp("size = 0.4\nseed = 5");
    setup.model(&tool, &setup.mesher(0), &lamp).unwrap();
    assert_eq!(tool.made(), [5]);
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
fn a_supplied_image_counts_until_its_file_changes() {
    let game = Game::new("supplied prop");
    let gray = |value: u8| image::RgbImage::from_pixel(40, 90, image::Rgb([value; 3]));
    let picture = game.sources().join("lamp.png");
    gray(90).save(&picture).unwrap();
    let text = "description = \"lamp\"\nimage = \"lamp.png\"\n";
    let supply = |settings: &str| {
        let lamp = [game.asset("lamp.toml", &format!("{text}{settings}"))];
        let concepts = |studio: &Studio, files: &[PathBuf], out: &mut dyn std::io::Write| {
            concept(studio, files, None, out)
        };
        game.run(concepts, &lamp, &|_, _| [0; 3]).unwrap();
    };
    let tool = FakeSculptor {
        object: Some(painted_glb(&gray(128))),
        ..FakeSculptor::new()
    };
    let mesher = FakeMesher {
        broken: Cell::new(0),
        lock_file: game.gpu().lock_file,
    };
    let model_with = |settings: &str| {
        let lamp = game.asset("lamp.toml", &format!("{text}{settings}"));
        let shop = Workshop {
            project: &game.project(),
            tool: &tool,
            pixal3d: Err("not asked for".into()),
            mesh: &mesher,
            gpu: &game.gpu(),
            stages: &Stages::new(&game.sources().join("tools")),
            colab: &colab_object::info(&Catalog::built_in(), &colab_object::PROP).unwrap(),
        };
        model(&shop, &[lamp], &mut Vec::new())
    };
    supply("[model]\nsize = 1");
    model_with("[model]\nsize = 1").unwrap();
    assert_eq!(tool.made(), [1]);
    let record = std::fs::read(game.output("lamp/model-record.json")).unwrap();
    let record: Value = serde_json::from_slice(&record).unwrap();
    let supplied = &record["concept"]["record"]["images"][0];
    assert_eq!(supplied["supplied_by"], "the developer");

    // Neither another seed or number of images nor a new vibe makes it outdated.
    let vibe = include_str!("support/vibe.toml");
    game.asset("vibe.toml", vibe);
    model_with("seed = 8\nimages = 3\n[model]\nsize = 1\nconcept = 2").unwrap();
    assert!(tool.made().is_empty(), "it is the same image");
    let record = std::fs::read(game.output("lamp/model-record.json")).unwrap();
    let record: Value = serde_json::from_slice(&record).unwrap();
    assert!(
        !record["correction"].is_null(),
        "the vibe corrects the prop"
    );

    gray(91).save(&picture).unwrap();
    let err = model_with("[model]\nsize = 1").unwrap_err();
    assert!(err.contains("run `calyx_gen concept`"), "{err}");
    supply("[model]\nsize = 1");
    model_with("[model]\nsize = 1").unwrap();
    assert_eq!(tool.made(), [1]);
    std::fs::remove_file(&picture).unwrap();
    let err = model_with("[model]\nsize = 1").unwrap_err();
    assert!(err.contains("lamp.png"), "{err}");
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
    // And it was not painted by FLUX.3.
    let text = "description = \"oil lamp\"\nseed = 4\npainter = \"flux3\"\n[model]\nsize = 1";
    refused(setup.asset(text), "calyx_gen concept");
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

/// Writes a GLB of `boxes`.
fn write_boxes(path: &Path, boxes: &[Block]) {
    let mut points: Vec<[f32; 3]> = Vec::new();
    let mut corners: Vec<u32> = Vec::new();
    for (center, half) in boxes {
        for axis in 0..3 {
            for side in [-1.0, 1.0] {
                let first = points.len() as u32;
                for (u, v) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    let mut point = *center;
                    point[axis] += side * half[axis];
                    point[(axis + 1) % 3] += u * half[(axis + 1) % 3];
                    point[(axis + 2) % 3] += v * half[(axis + 2) % 3];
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
    let mut bin: Vec<u8> = points
        .iter()
        .flatten()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let split = bin.len();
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
            "baseColorFactor": [0.8, 0.2, 0.1, 1.0], "roughnessFactor": 0.7, "metallicFactor": 0.0,
        }}],
        "meshes": [{ "primitives": [{
            "attributes": { "POSITION": 0 }, "indices": 1, "material": 0,
        }]}],
        "accessors": [
            { "bufferView": 0, "componentType": 5126, "count": points.len(), "type": "VEC3",
              "min": bound(f32::min), "max": bound(f32::max) },
            { "bufferView": 1, "componentType": 5125, "count": corners.len(), "type": "SCALAR" },
        ],
        "bufferViews": [
            { "buffer": 0, "byteOffset": 0, "byteLength": split },
            { "buffer": 0, "byteOffset": split, "byteLength": bin.len() - split },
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
    info: ToolInfo,
    object: Vec<Block>,
}

impl Carpenter {
    fn new(object: Vec<Block>) -> Self {
        Self {
            info: FakeSculptor::new().info,
            object,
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

    fn generate(&self, _: &Path, seed: u32, output: &Path, _: &GpuLock) -> Result<(), String> {
        if seed == 1 {
            let half = |y| ([0.0, y, 0.0], [0.5, 0.05, 0.3]);
            write_boxes(output, &[half(0.7), half(0.1)]);
        } else {
            write_boxes(output, &self.object);
        }
        Ok(())
    }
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
        pixal3d: Err("not asked for".into()),
        mesh: &Blender::find(None, &tools::default_folder()).unwrap(),
        gpu: &game.gpu(),
        stages: &Stages::new(&tools),
        colab: &colab_object::info(&Catalog::built_in(), &colab_object::PROP).unwrap(),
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
            &Blender::find(None, &tools::default_folder()).unwrap(),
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
            &Blender::find(None, &tools::default_folder()).unwrap(),
            &chest,
        )
        .unwrap();
    assert!(!said.contains("rejected"), "{said}");
}

/// Run with `cargo test -p calyx_gen --test model -- --ignored`.
#[test]
#[ignore = "needs an installed Blender"]
fn a_tilt_leans_the_object_back() {
    let setup = Setup::new("tilt");
    let table = setup.lamp("size = 1.6\ntriangles = 400\ntexture = 256\nseed = 2\ntilt = 90");
    let blender = Blender::find(None, &tools::default_folder()).unwrap();
    setup
        .model(&Carpenter::new(table_boxes()), &blender, &table)
        .unwrap();
    // It lies on its back, so what was its height is its depth, and the box that stood on
    // it is behind it.
    let report = &setup.json("model-record.json")["report"];
    let report: Report = serde_json::from_value(report.clone()).unwrap();
    for (found, wanted) in report.size.into_iter().zip([1.6, 0.96, 1.52]) {
        assert!((found - wanted).abs() < 0.03, "{:?}", report.size);
    }
    let glb = std::fs::read(setup.output().join("lamp_mesh.glb")).unwrap();
    let (gltf, bin) = contents(&glb);
    let meshes = triangles(&gltf, bin);
    let furthest = meshes
        .values()
        .flatten()
        .flatten()
        .min_by(|a, b| a.at[2].total_cmp(&b.at[2]))
        .unwrap();
    assert!(furthest.at[0] < -0.4, "{:?}", furthest.at);
}

/// Runs `source` in Blender with an empty folder, and checks that it ends by saying `end`.
fn run_in_blender(source: &str, end: &str) {
    let setup = Setup::new(end);
    let script = setup.root.join("test.py");
    std::fs::write(&script, source).unwrap();
    let output = std::process::Command::new(
        Blender::find(None, &tools::default_folder())
            .unwrap()
            .path(),
    )
    .args(["--background", "--factory-startup", "--python"])
    .arg(&script)
    .arg("--")
    .arg(&setup.root)
    .output()
    .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains(end), "{said}{errors}");
}

/// Run with `cargo test -p calyx_gen --test model -- --ignored`.
#[test]
#[ignore = "needs an installed Blender"]
fn an_object_gets_the_colors_of_its_picture() {
    let source = concat!(
        include_str!("../src/picture_colors.py"),
        include_str!("support/picture_colors.py")
    );
    run_in_blender(source, "the colors are right");
}

/// Run with `cargo test -p calyx_gen --test model -- --ignored`.
#[test]
#[ignore = "needs an installed Blender"]
fn only_a_closed_object_keeps_its_surface() {
    let script = include_str!("../src/prop.py").replace("\nmain()\n", "\n");
    let helpers = include_str!("../src/meshes.py").to_string();
    let source = helpers + &script + include_str!("support/closed_mesh.py");
    run_in_blender(&source, "only closed objects count");
}
