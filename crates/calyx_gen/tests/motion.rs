//! `motion` with fake tools, and `clip.py` in the real Blender.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use calyx_authoring::tools;
use calyx_gen::clip::{motion, Animator, Bent, ClipJob, ClipReport, ClipTool, Far, CLIP};
use calyx_gen::gpu::GpuLock;
use calyx_gen::image::ToolInfo;
use calyx_gen::mesh::Blender;
use calyx_gen::motion::{MotionRequest, MotionTool, Recorder, MOTION};
use calyx_gen::project::Project;
use calyx_gen::stage::Stages;
use serde_json::Value;

/// A character of boxes from the glTF sample models, whose bone names say little.
const FIGURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../calyx_scene/tests/fixtures/models/glb/RiggedFigure.glb"
);

const BONES: &str = r#"
    [motion.bones]
    hips = "torso_joint_1"
    head = "neck_joint_2"
    left_upper_arm = "arm_joint_L_1"
    left_forearm = "arm_joint_L_2"
    left_hand = "arm_joint_L_3"
    right_upper_arm = "arm_joint_R_1"
    right_forearm = "arm_joint_R_2"
    right_hand = "arm_joint_R_3"
    left_thigh = "leg_joint_L_1"
    left_shin = "leg_joint_L_2"
    left_foot = "leg_joint_L_3"
    left_toe = "leg_joint_L_5"
    right_thigh = "leg_joint_R_1"
    right_shin = "leg_joint_R_2"
    right_foot = "leg_joint_R_3"
    right_toe = "leg_joint_R_5"
"#;

/// Remembers what every motion was made from. Its people stand with stretched arms, turned
/// away by a third of a circle, as Kimodo's sometimes are. Whoever "glides" moves without
/// a step.
struct FakeMotion {
    info: ToolInfo,
    made: RefCell<Vec<MotionRequest>>,
}

impl MotionTool for FakeMotion {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn generate(&self, request: &MotionRequest, folder: &Path, _: &GpuLock) -> Result<(), String> {
        self.made.borrow_mut().push(request.clone());
        let (mut places, mut turns) = (Vec::new(), Vec::new());
        let step = if request.prompt.contains("glides") {
            0.02
        } else {
            0.0
        };
        for frame in 0..request.frames {
            places.extend([0.0, 0.94, step * frame as f32]);
            for joint in 0..30 {
                let half = if joint == 0 { 60_f32.to_radians() } else { 0.0 };
                turns.extend([0.0, half.sin(), 0.0, half.cos()]);
            }
        }
        for (file, numbers) in MOTION.iter().zip([places, turns]) {
            let bytes: Vec<u8> = numbers.iter().flat_map(|n: &f32| n.to_le_bytes()).collect();
            std::fs::write(folder.join(file), bytes).unwrap();
        }
        Ok(())
    }
}

/// Makes clips in which a foot slides.
struct FakeClip(RefCell<Vec<ClipJob>>);

impl ClipTool for FakeClip {
    fn version(&self) -> &str {
        "Blender 5.0"
    }

    fn clip(&self, job: &ClipJob) -> Result<ClipReport, String> {
        self.0.borrow_mut().push(job.clone());
        for (file, _) in CLIP {
            std::fs::write(job.folder.join(file), "").unwrap();
        }
        Ok(ClipReport {
            frames: 60,
            cut: [0, 59],
            faces: [0.0, 10.0, 90.0],
            speed: 1.5,
            skid: Far {
                limb: "left_foot".to_string(),
                frame: 12,
                meters: 0.3,
            },
            sink: Far::default(),
            snap: Bent::default(),
            wrist: Bent::default(),
            missed: Far::default(),
            seam: 0.0,
        })
    }
}

/// A project and a tools folder of its own for each test.
struct Setup {
    root: PathBuf,
    motion: FakeMotion,
    installed: bool,
    clip: FakeClip,
}

impl Setup {
    fn new(name: &str) -> Self {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("motion {name}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("game/asset_sources/moves")).unwrap();
        std::fs::write(root.join("game/project.toml"), "").unwrap();
        std::fs::copy(FIGURE, root.join("game/figure.glb")).unwrap();
        Self {
            root,
            motion: FakeMotion {
                info: ToolInfo {
                    model: "motions".to_string(),
                    license: "CC0-1.0".to_string(),
                    arguments: Vec::new(),
                    parts: Vec::new(),
                },
                made: RefCell::new(Vec::new()),
            },
            installed: true,
            clip: FakeClip(RefCell::new(Vec::new())),
        }
    }

    /// Runs `motion` on a clip with these settings for the figure of boxes.
    fn run(&self, tool: &dyn ClipTool, settings: &str) -> Result<String, String> {
        self.run_with(tool, settings, BONES)
    }

    fn run_with(&self, tool: &dyn ClipTool, settings: &str, bones: &str) -> Result<String, String> {
        let path = self.root.join("game/asset_sources/moves/kick.toml");
        let text = format!(
            "description = \"kicks a door in\"\n[motion]\n\
             character = \"../../figure.glb\"\n{settings}\n{bones}"
        );
        std::fs::write(&path, text).unwrap();
        let stages = Stages::new(&self.root.join("tools"));
        let animator = Animator {
            project: &Project::open(&self.root.join("game"))?,
            tool,
            motion: match self.installed {
                true => Ok(Recorder {
                    tool: &self.motion,
                    lock_file: self.root.join("motion.lock"),
                    stages: &stages,
                }),
                false => Err("Kimodo is not installed".to_string()),
            },
        };
        let mut out = Vec::new();
        motion(&animator, &[path], &mut out)?;
        Ok(String::from_utf8(out).unwrap())
    }

    fn output(&self) -> PathBuf {
        self.root.join("game/assets/calyx_gen/moves/kick")
    }

    fn record(&self) -> Value {
        let text = std::fs::read(self.output().join("motion-record.json")).unwrap();
        serde_json::from_slice(&text).unwrap()
    }
}

const SAYS: &str = "says = \"A person kicks.\"\nframes = 60\n";

#[test]
fn every_seed_gives_a_take_and_says_what_is_wrong() {
    let setup = Setup::new("takes");
    let settings =
        format!("{SAYS} seeds = [4, 7]\nthen = [{{ says = \"They jump back.\", frames = 45 }}]");
    let said = setup.run(&setup.clip, &settings).unwrap();
    assert!(said.contains("left_foot slides on the floor by 0.30 m, worst at frame 12"));
    assert!(
        said.contains("looks 0, 10 and 90 degrees to the right"),
        "{said}"
    );
    for seed in [4, 7] {
        for (_, end) in CLIP {
            let file = setup.output().join(format!("kick_{seed}{end}"));
            assert!(file.is_file(), "{}", file.display());
        }
    }
    let record = setup.record();
    assert_eq!(record["takes"][1]["request"]["seed"], 7);
    assert_eq!(record["takes"][1]["request"]["then"][0]["frames"], 45);
    assert_eq!(record["motion"]["license"], "CC0-1.0");
    let job = setup.clip.0.borrow()[0].clone();
    assert_eq!(job.bones.spine, ["torso_joint_2", "torso_joint_3"]);
    assert_eq!(job.bones.neck, ["neck_joint_1"]);

    // The chosen take is not generated again.
    let settings = format!(
        "{SAYS} seeds = [7]\ncut = [10, 40]\n\
         then = [{{ says = \"They jump back.\", frames = 45 }}]\n\
         [[motion.key]]\nframe = 12\nright_foot = [0.1, 0.9, 0.8]\nfree = [\"left_hand\"]"
    );
    setup.run(&setup.clip, &settings).unwrap();
    assert_eq!(setup.motion.made.borrow().len(), 2);
    let job = setup.clip.0.borrow()[2].clone();
    assert_eq!(job.cut, Some([10, 40]));
    assert_eq!(job.keys[0].set["right_foot"], [0.1, 0.9, 0.8]);
}

#[test]
fn keys_alone_need_no_motion() {
    let mut setup = Setup::new("keys");
    setup.installed = false;
    let settings = "frames = 30\n[[motion.key]]\nframe = 12\nhips = [0, -0.2, 0]";
    setup.run(&setup.clip, settings).unwrap();
    assert!(setup.motion.made.borrow().is_empty());
    assert!(setup.output().join("kick_side.png").is_file());
    let record = setup.record();
    assert!(record["motion"].is_null() && record["takes"][0]["request"].is_null());
    let failed = setup.run(&setup.clip, SAYS).unwrap_err();
    assert_eq!(failed, "Kimodo is not installed");
}

#[test]
fn mistakes_stop_before_any_take_is_made() {
    let setup = Setup::new("mistakes");
    let key = |frame: u32, sets: &str| {
        format!("{SAYS} cut = [10, 40]\n[[motion.key]]\nframe = {frame}\n{sets}")
    };
    for (settings, why) in [
        ("frames = 60".to_string(), "needs says, or a [[motion.key]]"),
        (SAYS.replace("60", "900"), "frames has to be from 15 to 300"),
        (format!("{SAYS} seeds = [1, 1]"), "different numbers"),
        (format!("{SAYS} cut = [40, 60]"), "up to 59"),
        (
            SAYS.replace("60", "20") + "loop = true",
            "at least 45 frames",
        ),
        (
            format!("{SAYS} loop = true\ncut = [4, 9]"),
            "at least 10 frames",
        ),
        (format!("{SAYS} right_grip = 2.0"), "from 0 to 1"),
        (format!("{SAYS} jump = true"), "unknown field `jump`"),
        (
            format!("{SAYS} left_holds = \"sword\""),
            "none of its bones",
        ),
        (
            format!("{SAYS} left_holds = \"leg_joint_R_3\""),
            "a part of the body",
        ),
        (
            key(3, "left_hand_on = [0.4, 0.1, 0.0]"),
            "left_hand_on needs to know",
        ),
        (key(3, "left_grip = -0.1"), "from 0 to 1"),
        (key(3, "free = [\"left_grip\"]"), "cannot free left_grip"),
        (
            key(3, "left_grip = 0.9").replace("cut", "loop = true\ncut"),
            "left_grip is 0.3 at the start of the loop and 0.9 at its end",
        ),
        (
            key(
                3,
                "left_grip = 0.1\n[[motion.key]]\nframe = 3\nleft_grip = 0.2",
            ),
            "two keys at frame 3 set left_grip",
        ),
        (key(31, "hips = [0, 1, 0]"), "the last one is 30"),
        (key(3, "tail = [0, 1, 0]"), "a key cannot set tail"),
        (key(3, "right_elbow = [0, 0, 0]"), "points nowhere"),
        (
            key(3, "hips = [0, 1, 0]\nfree = [\"hips\"]"),
            "two keys at frame 3 set hips",
        ),
        (
            key(3, "hips = [0, 1, 0]").replace("cut = [10, 40]", ""),
            "keys need a cut",
        ),
        (
            key(3, "hips = [0, 1, 0]").replace("cut", "seeds = [1, 2]\ncut"),
            "keys fit one take only",
        ),
    ] {
        let failed = setup.run(&setup.clip, &settings).unwrap_err();
        assert!(failed.contains(why), "{failed}");
    }
    assert!(setup.motion.made.borrow().is_empty());
}

/// The numbers of a frame in the table of places, whose first one is the frame.
fn places(table: &str, frame: usize) -> Vec<f64> {
    let line = table.lines().nth(frame + 1).unwrap();
    line.split(',').map(|n| n.parse().unwrap()).collect()
}

#[test]
#[ignore = "needs Blender"]
fn blender_moves_a_character_as_the_keys_say() {
    let setup = Setup::new("in blender");
    let blender = Blender::find(None, &tools::default_folder()).unwrap();
    let settings = format!(
        "{SAYS} cut = [10, 40]\n\
         [[motion.key]]\nframe = 12\nhips = [0.0, -0.1, 0.0]\nright_hand = [0.1, 0.9, 0.3]\n\
         [[motion.key]]\nframe = 24\nfree = [\"hips\", \"right_hand\"]"
    );
    setup.run(&blender, &settings).unwrap();
    let record = setup.record();
    let report: ClipReport = serde_json::from_value(record["takes"][0]["report"].clone()).unwrap();
    assert_eq!((report.frames, report.cut), (31, [10, 40]));
    // They look ahead, although the take is turned away.
    assert!(
        report.faces.iter().all(|face| face.abs() < 0.1),
        "{report:?}"
    );
    assert!(report.skid.meters < 0.005, "{report:?}");
    assert!(report.missed.meters < 0.005, "{report:?}");

    let table = std::fs::read_to_string(setup.output().join("kick_1_places.csv")).unwrap();
    let columns: Vec<_> = table.lines().next().unwrap().split(',').collect();
    let at = |frame: usize, name: &str| {
        let first = columns
            .iter()
            .position(|c| *c == format!("{name}_right"))
            .unwrap();
        places(&table, frame)[first..first + 3].to_vec()
    };
    let same = |is: Vec<f64>, wanted: Vec<f64>| {
        let near = is.iter().zip(&wanted).all(|(a, b)| (a - b).abs() < 0.003);
        assert!(near, "{is:?} instead of {wanted:?}");
    };
    same(at(12, "right_hand"), vec![0.1, 0.9, 0.3]);
    let mut lower = at(0, "hips");
    lower[1] -= 0.1;
    same(at(12, "hips"), lower);
    same(at(12, "right_foot"), at(0, "right_foot"));
    // What is free moves as in the take again.
    same(at(24, "right_hand"), at(30, "right_hand"));
    same(at(24, "hips"), at(0, "hips"));
    assert!(at(0, "right_hand")[0] > 0.3 && at(0, "left_hand")[0] < -0.3);

    let glb = std::fs::read(setup.output().join("kick_1.glb")).unwrap();
    let length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let gltf: Value = serde_json::from_slice(&glb[20..20 + length]).unwrap();
    assert_eq!(gltf["animations"].as_array().unwrap().len(), 1);
    assert_eq!(gltf["animations"][0]["name"], "kick");
    assert_eq!(gltf["skins"][0]["joints"].as_array().unwrap().len(), 19);
}

/// How the only animation of a GLB turns a bone in its first frame.
fn first_turn(glb: &Path, bone: &str) -> Vec<f32> {
    let glb = std::fs::read(glb).unwrap();
    let length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let gltf: Value = serde_json::from_slice(&glb[20..20 + length]).unwrap();
    let number = |value: &Value| value.as_u64().unwrap_or(0) as usize;
    let animation = &gltf["animations"][0];
    let channel = animation["channels"].as_array().unwrap().iter().find(|c| {
        let node = number(&c["target"]["node"]);
        c["target"]["path"] == "rotation" && gltf["nodes"][node]["name"] == bone
    });
    let sampler = &animation["samplers"][number(&channel.unwrap()["sampler"])];
    let accessor = &gltf["accessors"][number(&sampler["output"])];
    let view = &gltf["bufferViews"][number(&accessor["bufferView"])];
    let start = 28 + length + number(&view["byteOffset"]) + number(&accessor["byteOffset"]);
    (0..4)
        .map(|n| start + 4 * n)
        .map(|at| f32::from_le_bytes(glb[at..at + 4].try_into().unwrap()))
        .collect()
}

#[test]
#[ignore = "needs Blender"]
fn a_character_without_toes_looks_the_same_way() {
    let setup = Setup::new("toes");
    let blender = Blender::find(None, &tools::default_folder()).unwrap();
    let settings = "frames = 15\n[[motion.key]]\nframe = 0\nright_hand = [0.1, 0.9, 0.3]";
    let glb = setup.output().join("kick.glb");
    setup.run(&blender, settings).unwrap();
    let with = first_turn(&glb, "arm_joint_R_1");
    let bones: Vec<_> = BONES.lines().filter(|line| !line.contains("toe")).collect();
    setup
        .run_with(&blender, settings, &bones.join("\n"))
        .unwrap();
    let without = first_turn(&glb, "arm_joint_R_1");
    let alike: f32 = with.iter().zip(&without).map(|(a, b)| a * b).sum();
    assert!(alike.abs() > 0.999, "{with:?} and {without:?}");
}

/// Calyx reads a mirrored GLB, whose right side is where the left one of others is.
#[test]
#[ignore = "needs Blender"]
fn a_mirrored_character_stretches_its_arms_outward() {
    let setup = Setup::new("mirrored");
    let blender = Blender::find(None, &tools::default_folder()).unwrap();
    let swapped = BONES.replace("left_", "side_").replace("right_", "left_");
    let swapped = swapped.replace("side_", "right_");
    for bones in [BONES, &swapped] {
        setup.run_with(&blender, SAYS, bones).unwrap();
        let table = std::fs::read_to_string(setup.output().join("kick_1_places.csv")).unwrap();
        let columns = table.lines().next().unwrap().split(',');
        let first = places(&table, 0);
        for (column, place) in columns.zip(first) {
            let far = match column {
                "right_hand_right" | "right_foot_right" => place,
                "left_hand_right" | "left_foot_right" => -place,
                _ => continue,
            };
            let least = if column.contains("hand") { 0.3 } else { 0.0 };
            assert!(far > least, "{column} is {place} with {bones}");
        }
    }
}

#[test]
#[ignore = "needs Blender"]
fn a_foot_that_does_not_go_back_with_the_floor_slides() {
    let setup = Setup::new("floor");
    let blender = Blender::find(None, &tools::default_folder()).unwrap();
    let slides = |more: &str| {
        let says = SAYS.replace("kicks", "glides");
        let settings = format!("{says} cut = [10, 40]\n{more}");
        setup.run(&blender, &settings).unwrap();
        setup.record()["takes"][0]["report"]["skid"]["meters"]
            .as_f64()
            .unwrap()
    };
    let free = slides("in_place = true");
    let key = "[[motion.key]]\nframe = 0\nright_foot = [0.1, 0.09, 0.0]";
    let held = slides(&format!("in_place = true\n{key}"));
    assert!(free > 0.2, "{free}");
    assert!((held - free).abs() < 0.03, "{held} and {free}");
}

#[test]
#[ignore = "needs Blender"]
fn a_club_follows_the_hand_that_holds_it() {
    let said = in_blender("held.py", &[FIGURE]);
    assert!(said.contains("the club follows"), "{said}");
}

#[test]
#[ignore = "needs Blender"]
fn spread_fingers_close_to_a_fist() {
    let said = in_blender("hands.py", &[]);
    assert!(said.contains("the hands close"), "{said}");
}

/// What a script in `tests/support` says about `clip.py`.
fn in_blender(script: &str, more: &[&str]) -> String {
    let crate_folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    let output = std::process::Command::new(
        Blender::find(None, &tools::default_folder())
            .unwrap()
            .path(),
    )
    .args(["--background", "--python-exit-code", "1", "--python"])
    .arg(crate_folder.join("tests/support").join(script))
    .arg("--")
    .arg(crate_folder.join("src"))
    .args(more)
    .output()
    .unwrap();
    (String::from_utf8_lossy(&output.stdout) + String::from_utf8_lossy(&output.stderr)).into()
}
