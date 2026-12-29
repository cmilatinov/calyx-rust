//! `person` and the `import` of a person with fake tools, and `person.py` in
//! the real Blender.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

use calyx_engine::assets::animation_graph::{AnimationGraph, AnimationMotion};
use calyx_engine::component::{ComponentAnimator, ComponentBone, ComponentSkinnedMesh};
use calyx_engine::utils::{uuid_from_str, TypeUuid};
use calyx_gen::catalog::Catalog;
use calyx_gen::character::{character, CharacterJob, JoinTool};
use calyx_gen::gpu::GpuLock;
use calyx_gen::image::ToolInfo;
use calyx_gen::import::import;
use calyx_gen::mesh::Blender;
use calyx_gen::motion::{MotionRequest, MotionTool, Recorder, MOTION};
use calyx_gen::person::{
    person, BodyTool, Casting, Clip, Ethnicity, Garment, Gender, MakeHuman, Part, PersonJob,
    PersonReport, PERSON, REVIEW,
};
use calyx_gen::project::Project;
use calyx_gen::stage::Stages;
use serde_json::{json, Value};

const COLLIDER: &str = "53a682cb-a207-4c4c-8795-63f38351c7ef";
const TRANSFORM: &str = "c5b3b71f-1f14-4b5b-9881-436118684d29";

const SAILOR: &str = r##"
    height = 1.8
    gender = "man"
    age = 45
    ethnicity = "caucasian"
    hair = "short"
    clothes = [{ wear = "trousers" }, { wear = "sweater", color = "#336699", over = "trousers" }]
"##;

fn info(model: &str) -> ToolInfo {
    ToolInfo {
        model: model.to_string(),
        license: "CC0-1.0".to_string(),
        arguments: Vec::new(),
        parts: Vec::new(),
    }
}

/// Remembers the sentence and seed of every motion.
struct FakeMotion {
    info: ToolInfo,
    made: RefCell<Vec<(String, u32)>>,
}

impl MotionTool for FakeMotion {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn generate(&self, request: &MotionRequest, folder: &Path, _: &GpuLock) -> Result<(), String> {
        let made = (request.prompt.clone(), request.seed);
        self.made.borrow_mut().push(made);
        for file in MOTION {
            std::fs::write(folder.join(file), "").unwrap();
        }
        Ok(())
    }
}

/// Makes people of two bones whose first walks stay in one place.
struct FakeBody {
    info: ToolInfo,
    bad_walks: Cell<u32>,
    jobs: RefCell<Vec<PersonJob>>,
}

impl BodyTool for FakeBody {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn version(&self) -> &str {
        "Blender 5.0"
    }

    fn choices(&self, kind: &str) -> Result<Vec<String>, String> {
        let names = match kind {
            "skins" => vec!["middleage_caucasian_male", "tanned"],
            "hair" => vec!["short"],
            _ => vec!["trousers", "sweater"],
        };
        Ok(names.into_iter().map(String::from).collect())
    }

    fn make(&self, job: &PersonJob) -> Result<PersonReport, String> {
        self.jobs.borrow_mut().push(job.clone());
        std::fs::write(job.folder.join(PERSON), two_bones()).unwrap();
        std::fs::write(job.folder.join(REVIEW), "").unwrap();
        let bad = self.bad_walks.get();
        self.bad_walks.set(bad.saturating_sub(1));
        let clip = |speed| Clip {
            seconds: 2.0,
            speed,
            slip: 0.01,
            slide: 0.0,
            sink: 0.0,
            lean: 2.0,
        };
        let parts = ["skin", "sweater"].map(|part| Part {
            name: part.to_string(),
            triangles: 100,
            textures: vec![format!("{}_{part}_color", job.name)],
        });
        Ok(PersonReport {
            size: [1.1, job.height, 0.4],
            parts: parts.to_vec(),
            idle: clip(0.0),
            walk: clip(if bad > 0 { 0.0 } else { 0.7 }),
        })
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
    glb_of(&gltf)
}

fn glb_of(gltf: &Value) -> Vec<u8> {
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

/// A project and a tools folder of its own for each test.
struct Setup {
    root: PathBuf,
    motion: FakeMotion,
    body: FakeBody,
}

impl Setup {
    fn new(name: &str) -> Self {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("person {name}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("game/asset_sources/people")).unwrap();
        std::fs::write(root.join("game/project.toml"), "").unwrap();
        Self {
            root,
            motion: FakeMotion {
                info: info("motions"),
                made: RefCell::new(Vec::new()),
            },
            body: FakeBody {
                info: info("bodies"),
                bad_walks: Cell::new(0),
                jobs: RefCell::new(Vec::new()),
            },
        }
    }

    /// The asset file of a sailor with this `[person]` table.
    fn sailor(&self, settings: &str) -> PathBuf {
        let path = self.root.join("game/asset_sources/people/sailor.toml");
        let text = format!("description = \"a sailor\"\n[person]\n{settings}");
        std::fs::write(&path, text).unwrap();
        path
    }

    fn person(&self, body: &dyn BodyTool, asset: &Path) -> Result<String, String> {
        let mut out = Vec::new();
        let cast = Casting {
            project: &Project::open(&self.root.join("game"))?,
            body,
            motion: Recorder {
                tool: &self.motion,
                lock_file: self.root.join("motion.lock"),
                stages: &Stages::new(&self.root.join("tools")),
            },
        };
        person(&cast, &[asset.to_path_buf()], &mut out)?;
        Ok(String::from_utf8(out).unwrap())
    }

    fn import(&self, asset: &Path) -> Result<(), String> {
        let project = Project::open(&self.root.join("game"))?;
        import(&project, &[asset.to_path_buf()], &mut Vec::new())
    }

    fn seeds(&self) -> Vec<u32> {
        self.motion
            .made
            .borrow()
            .iter()
            .map(|made| made.1)
            .collect()
    }

    fn output(&self) -> PathBuf {
        self.root.join("game/assets/calyx_gen/people/sailor")
    }

    fn json(&self, file: &str) -> Value {
        let text = std::fs::read_to_string(self.output().join(file)).unwrap();
        serde_json::from_str(&text).unwrap()
    }
}

#[test]
fn a_person_and_where_they_came_from_are_written() {
    let setup = Setup::new("record");
    let sailor = setup.sailor(&format!("{SAILOR}\nwalk = \"They march.\""));
    let said = setup.person(&setup.body, &sailor).unwrap();
    assert!(said.contains("walks at 0.70 m/s, 200 triangles"), "{said}");
    let job = setup.body.jobs.borrow()[0].clone();
    assert_eq!(job.skin, "middleage_caucasian_male");
    assert_eq!(job.clothes[1].color, Some([0.2, 0.4, 0.6]));
    let record = setup.json("person-record.json");
    assert_eq!(record["body"]["license"], "CC0-1.0");
    assert_eq!(record["clips"][1]["prompt"], "They march.");
    assert!(setup.output().join("sailor_review.png").is_file());

    // Other clothes need no new motion.
    let sailor = setup.sailor(&format!(
        "{SAILOR}\nwalk = \"They march.\"\nskin = \"tanned\""
    ));
    setup.person(&setup.body, &sailor).unwrap();
    assert_eq!(setup.seeds(), [1, 1]);
}

#[test]
fn only_a_bad_clip_is_made_again() {
    let setup = Setup::new("seeds");
    setup.body.bad_walks.set(1);
    let sailor = setup.sailor(SAILOR);
    let said = setup.person(&setup.body, &sailor).unwrap();
    assert!(said.contains("rejected walk: they stay"), "{said}");
    assert_eq!(setup.seeds(), [1, 1, 2]);
    let record = setup.json("person-record.json");
    assert_eq!(record["clips"][0]["seed"], 1);
    assert_eq!(record["clips"][1]["seed"], 2);
    assert_eq!(record["rejected"][0]["seed"], 1);

    let setup = Setup::new("no seed left");
    setup.body.bad_walks.set(3);
    let failed = setup
        .person(&setup.body, &setup.sailor(SAILOR))
        .unwrap_err();
    assert!(failed.contains("people/sailor"), "{failed}");
    assert_eq!(setup.seeds(), [1, 1, 2, 3]);
    assert!(!setup.output().join("person-record.json").exists());
}

#[test]
fn mistakes_stop_before_any_motion_is_made() {
    let setup = Setup::new("mistakes");
    for (from, to, why) in [
        ("height = 1.8", "height = 18", "height has to be"),
        ("age = 45", "age = 12", "age has to be from 18"),
        ("\"short\"", "\"mohawk\"", "hair, which has short"),
        ("\"sweater\"", "\"cape\"", "clothes, which has trousers"),
        (
            "over = \"trousers\"",
            "over = \"coat\"",
            "has to come before",
        ),
        ("#336699", "blue", "no color"),
        ("hair =", "hat =", "unknown field `hat`"),
    ] {
        let sailor = setup.sailor(&SAILOR.replacen(from, to, 1));
        let failed = setup.person(&setup.body, &sailor).unwrap_err();
        assert!(failed.contains(why), "{failed}");
    }
    let failed = setup.import(&setup.sailor(SAILOR)).unwrap_err();
    assert!(failed.contains("run `calyx_gen person`"), "{failed}");
    assert!(setup.seeds().is_empty());
}

#[test]
fn a_person_stands_and_walks_on_their_bones() {
    let setup = Setup::new("prefab");
    let sailor = setup.sailor(SAILOR);
    setup.person(&setup.body, &sailor).unwrap();
    setup.import(&sailor).unwrap();
    let model = "calyx_gen/people/sailor/sailor_mesh";
    let id = |name: &str| uuid_from_str(&format!("{model}/{name}")).to_string();
    let prefab = setup.json("sailor.cxprefab");
    let (objects, hierarchy) = (&prefab["data"]["components"], &prefab["data"]["hierarchy"]);
    let root = prefab["root"].as_str().unwrap();
    let children = hierarchy[root].as_array().unwrap();
    let component =
        |object: &Value, id: uuid::Uuid| objects[object.as_str().unwrap()][id.to_string()].clone();

    // Every part is an object that the bones below the root move.
    let skinned: Vec<_> = children
        .iter()
        .map(|child| component(child, ComponentSkinnedMesh::type_uuid()))
        .filter(|mesh| !mesh.is_null())
        .collect();
    assert_eq!(skinned.len(), 2);
    for (mesh, part) in skinned.iter().zip(["skin", "sweater"]) {
        assert_eq!(mesh["mesh"], *id(&format!("sailor_{part}_mesh")));
        assert_eq!(mesh["root_bone"], root);
    }
    let bone = children
        .iter()
        .find(|child| !component(child, ComponentBone::type_uuid()).is_null())
        .unwrap();
    let hip = &hierarchy[bone.as_str().unwrap()][0];
    assert_eq!(component(hip, ComponentBone::type_uuid())["name"], "hip");
    let place = &objects[hip.as_str().unwrap()][TRANSFORM]["transform"];
    assert_eq!(place["position"], json!([0.0, 0.9, 0.1]));
    assert_eq!(place["rotation"], json!([0.0, 1.0, 0.0, 0.0]));

    // The capsule reaches from the floor to the top of the head.
    let capsule = children
        .iter()
        .map(|child| &objects[child.as_str().unwrap()][COLLIDER]["shape"]["Capsule"])
        .find(|capsule| !capsule.is_null())
        .unwrap();
    let reach = capsule["height"].as_f64().unwrap() + capsule["radius"].as_f64().unwrap();
    assert!((reach - 0.9).abs() < 1e-9);

    // The engine reads the graph, which starts with standing.
    let text = std::fs::read_to_string(setup.output().join("sailor_moves.cxanim")).unwrap();
    let graph: AnimationGraph = serde_json::from_str(&text).unwrap();
    let animator = &objects[root][&ComponentAnimator::type_uuid().to_string()];
    assert_eq!(
        animator["animation_graph"],
        setup.json("sailor_moves.meta")["main"]["id"]
    );
    let states: Vec<_> = graph.node_weights().collect();
    assert_eq!(graph.start_node, Some(states[0].id));
    assert_eq!(graph.parameters[0].name, "walking");
    for (state, name) in states.iter().zip(["idle", "walk"]) {
        assert_eq!(state.name, name);
        let AnimationMotion::AnimationClip(clip) = &state.motion else {
            panic!("{name} is no clip");
        };
        assert_eq!(serde_json::to_value(&clip.animation).unwrap(), *id(name));
    }
    let parts = setup.json("sailor_mesh.meta");
    let named = |name: &str| {
        let parts = parts["inner"].as_array().unwrap();
        parts.iter().any(|part| part["id"] == *id(name))
    };
    assert!(["sailor_skin", "sailor_skin_color", "walk"]
        .into_iter()
        .all(named));
}

/// Writes a motion of `frames` frames in Kimodo's format: someone who glides
/// forward at `speed` meters per second, swinging the legs twice a second.
fn write_motion(folder: &Path, frames: usize, speed: f32) {
    std::fs::create_dir_all(folder).unwrap();
    let (mut places, mut turns) = (Vec::new(), Vec::new());
    for frame in 0..frames {
        let time = frame as f32 / 30.0;
        places.extend([0.0, 0.94, speed * time]);
        for joint in 0..30 {
            // The left leg and the right one.
            let side = match joint {
                22 => 1.0,
                26 => -1.0,
                _ => 0.0,
            };
            let swing = side * speed.min(1.0) * 0.4 * (time * std::f32::consts::TAU).sin();
            turns.extend([(swing / 2.0).sin(), 0.0, 0.0, (swing / 2.0).cos()]);
        }
    }
    for (file, numbers) in MOTION.iter().zip([places, turns]) {
        let bytes: Vec<u8> = numbers.iter().flat_map(|n: &f32| n.to_le_bytes()).collect();
        std::fs::write(folder.join(file), bytes).unwrap();
    }
}

#[test]
#[ignore = "needs Blender and the installed MakeHuman"]
fn blender_dresses_a_person_who_moves() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("person in blender");
    let _ = std::fs::remove_dir_all(&folder);
    write_motion(&folder.join("idle"), 90, 0.0);
    write_motion(&folder.join("walk"), 150, 1.0);
    let tools = calyx_authoring::tools::default_folder();
    let blender = Blender::find(None, &tools).unwrap();
    let tool = MakeHuman::installed(&Catalog::built_in(), &tools, blender).unwrap();
    let trousers = Garment {
        wear: "toigo_wool_pants".to_string(),
        color: Some([0.2, 0.4, 0.6]),
        over: None,
    };
    let job = PersonJob {
        folder: folder.clone(),
        name: "sailor".to_string(),
        height: 1.8,
        gender: Gender::Man,
        age: 45,
        ethnicity: Ethnicity::Asian,
        weight: 0.5,
        muscle: 0.5,
        skin: "middleage_asian_male".to_string(),
        hair: Some("short02".to_string()),
        hair_color: None,
        clothes: vec![trousers],
        texture: 256,
        idle: folder.join("idle"),
        walk: folder.join("walk"),
    };
    let report = tool.make(&job).unwrap();
    assert!((report.size[1] - 1.8).abs() < 0.001);
    assert!((report.walk.seconds - 1.0).abs() < 0.05, "{report:?}");
    assert!((report.walk.speed - 1.0).abs() < 0.1, "{report:?}");
    assert!(report.idle.slide < 0.001, "{report:?}");
    let names: Vec<_> = report.parts.iter().map(|part| part.name.as_str()).collect();
    let all = [
        "skin",
        "eyes",
        "brows",
        "lashes",
        "hair",
        "toigo_wool_pants",
    ];
    assert_eq!(names, all);

    let glb = std::fs::read(folder.join(PERSON)).unwrap();
    let length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let gltf: Value = serde_json::from_slice(&glb[20..20 + length]).unwrap();
    let named = |kind: &str| -> Vec<String> {
        let things = gltf[kind].as_array().unwrap();
        let mut names: Vec<_> = things
            .iter()
            .map(|thing| thing["name"].as_str().unwrap().to_string())
            .collect();
        names.sort();
        names
    };
    assert_eq!(named("animations"), ["idle", "walk"]);
    let mut expected = all.map(|part| format!("sailor_{part}_mesh"));
    expected.sort();
    assert_eq!(named("meshes"), expected);
    let mut textures: Vec<_> = report
        .parts
        .iter()
        .flat_map(|p| p.textures.clone())
        .collect();
    textures.sort();
    assert_eq!(named("images"), textures);
    assert_eq!(gltf["skins"].as_array().unwrap().len(), 1);
}

/// Joins without Blender. Its walks slip.
struct FakeJoin(RefCell<Vec<CharacterJob>>);

impl JoinTool for FakeJoin {
    fn version(&self) -> &str {
        "Blender 5.0"
    }

    fn join(&self, job: &CharacterJob) -> Result<PersonReport, String> {
        self.0.borrow_mut().push(job.clone());
        std::fs::write(job.folder.join(PERSON), two_bones()).unwrap();
        std::fs::write(job.folder.join(REVIEW), "").unwrap();
        let clip = |speed, slip| Clip {
            seconds: 2.0,
            speed,
            slip,
            slide: 0.0,
            sink: 0.0,
            lean: 2.0,
        };
        Ok(PersonReport {
            size: [1.8, 1.8, 0.4],
            parts: vec![Part {
                name: "body".to_string(),
                triangles: 100,
                textures: vec![format!("{}_body_0", job.name)],
            }],
            idle: clip(0.0, 0.0),
            walk: clip(1.1, 0.4),
        })
    }
}

/// A GLB with the bones of somebody with two arms and two legs.
fn figure() -> Vec<u8> {
    let mut nodes = vec![json!({ "name": "hips", "children": [1, 4, 8] })];
    let mut chain = |names: &[&str]| {
        for (index, name) in names.iter().enumerate() {
            let next = nodes.len() + 1;
            nodes.push(match index + 1 < names.len() {
                true => json!({ "name": name, "children": [next] }),
                false => json!({ "name": name }),
            });
        }
    };
    chain(&["spine", "neck", "head"]);
    chain(&["left_thigh", "left_shin", "left_foot", "left_toe"]);
    chain(&["right_thigh", "right_shin", "right_foot", "right_toe"]);
    chain(&["left_upper_arm", "left_forearm", "left_hand"]);
    chain(&["right_upper_arm", "right_forearm", "right_hand"]);
    nodes[1]["children"] = json!([2, 12, 15]);
    let joints: Vec<_> = (0..nodes.len()).collect();
    glb_of(&json!({ "nodes": nodes, "skins": [{ "joints": joints }] }))
}

#[test]
fn a_finished_character_becomes_a_prefab_who_stands_and_walks() {
    let setup = Setup::new("character");
    let sources = setup.root.join("game/asset_sources/people");
    let asset = sources.join("sailor.toml");
    let text = "description = \"a sailor\"\n[character]\nidle = \"idle.glb\"\nwalk = \"walk.glb\"";
    std::fs::write(&asset, text).unwrap();
    let project = Project::open(&setup.root.join("game")).unwrap();
    let tool = FakeJoin(RefCell::new(Vec::new()));
    let mut out = Vec::new();
    let mut join = || character(&project, &tool, std::slice::from_ref(&asset), &mut out);

    assert!(join().unwrap_err().contains("idle.glb"));
    let failed = setup.import(&asset).unwrap_err();
    assert!(failed.contains("run `calyx_gen character`"), "{failed}");

    std::fs::write(sources.join("idle.glb"), figure()).unwrap();
    join().unwrap();
    let jobs = tool.0.borrow();
    let bones = serde_json::to_value(&jobs[0].bones).unwrap();
    assert_eq!(bones["hips"], "hips");
    assert!(jobs[0].walk.ends_with("people/walk.glb"));
    let said = String::from_utf8(out).unwrap();
    assert!(said.contains("walk: the feet slip at 0.40 m/s"), "{said}");

    setup.import(&asset).unwrap();
    assert!(setup.output().join("sailor.cxprefab").is_file());
    assert!(setup.output().join("sailor_moves.cxanim").is_file());
}

#[test]
#[ignore = "needs Blender"]
fn blender_joins_the_clips_of_a_character() {
    let crate_folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("character in blender");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let blender = Blender::find(None, &calyx_authoring::tools::default_folder()).unwrap();
    let output = std::process::Command::new(blender.path())
        .args(["--background", "--python-exit-code", "1", "--python"])
        .arg(crate_folder.join("tests/support/character.py"))
        .arg("--")
        .arg(crate_folder.join("src"))
        .arg(&folder)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout) + String::from_utf8_lossy(&output.stderr);
    assert!(said.contains("the clips join"), "{said}");
}
