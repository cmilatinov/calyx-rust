//! `concept` with a fake image tool and a fake GPU.

use std::cell::{Cell, RefCell};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use calyx_gen::concept::{concept, Studio};
use calyx_gen::gpu::{Gpu, GpuLock, GpuProbe};
use calyx_gen::image::{ImageRequest, ImageTool, Part, ToolInfo};
use calyx_gen::project::Project;
use calyx_gen::stage::Stages;
use image::codecs::jpeg::JpegEncoder;
use image::{ImageEncoder, Rgb, RgbImage, Rgba, RgbaImage};

const NEEDS_MIB: u64 = 3600;

/// Writes its request as text where the image goes, and remembers the seeds.
struct FakePainter {
    info: ToolInfo,
    seeds: RefCell<Vec<u64>>,
    fails: Cell<bool>,
}

impl FakePainter {
    fn new(version: &str) -> Self {
        Self {
            info: ToolInfo {
                model: "painter".into(),
                license: "Apache-2.0".into(),
                arguments: vec!["--steps".into(), "4".into()],
                parts: vec![Part {
                    name: "weights".into(),
                    version: version.into(),
                    license: "MIT".into(),
                    sha256: vec![format!("hash of {version}")],
                }],
            },
            seeds: RefCell::default(),
            fails: Cell::new(false),
        }
    }

    /// The seeds of the images made since the last call.
    fn made(&self) -> Vec<u64> {
        self.seeds.take()
    }
}

impl ImageTool for FakePainter {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn needs_mib(&self, _: &ImageRequest) -> u64 {
        NEEDS_MIB
    }

    fn generate(&self, request: &ImageRequest, output: &Path, _: &GpuLock) -> Result<(), String> {
        std::fs::write(output, format!("{request:?}")).unwrap();
        if self.fails.get() {
            return Err("the painter failed".into());
        }
        self.seeds.borrow_mut().push(request.seed);
        Ok(())
    }
}

/// Has `free` MiB, and `more` once the programs were named.
struct FakeProbe {
    free: Cell<u64>,
    more: u64,
}

impl GpuProbe for FakeProbe {
    fn free_mib(&self) -> Result<u64, String> {
        Ok(self.free.get())
    }

    fn total_mib(&self) -> Result<u64, String> {
        Ok(8192)
    }

    fn programs(&self) -> Result<Vec<String>, String> {
        self.free.set(self.more);
        Ok(vec!["brave.exe".into(), "Discord.exe".into()])
    }
}

/// A project and a tools folder of its own for each test.
struct Setup {
    root: PathBuf,
}

impl Setup {
    fn new(name: &str) -> Self {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("concept {name}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("game/asset_sources/props")).unwrap();
        std::fs::write(root.join("game/project.toml"), "").unwrap();
        Self { root }
    }

    fn game(&self) -> PathBuf {
        self.root.join("game")
    }

    fn asset(&self, name: &str, text: &str) -> PathBuf {
        let path = self.game().join("asset_sources").join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    fn output(&self, name: &str) -> PathBuf {
        self.game().join("assets/calyx_gen").join(name)
    }

    fn gpu(&self, free: u64) -> Gpu {
        Gpu {
            probe: Box::new(FakeProbe {
                free: Cell::new(free),
                more: NEEDS_MIB,
            }),
            lock_file: self.root.join("gpu.lock"),
            poll: Duration::from_millis(1),
        }
    }

    fn run_on(
        &self,
        gpu: &Gpu,
        tool: &FakePainter,
        assets: &[PathBuf],
        reference: Option<&Path>,
    ) -> Result<String, String> {
        let flux3 = Err("FLUX.3 is not installed".to_string());
        self.run_with(gpu, tool, flux3, assets, reference)
    }

    fn run_with(
        &self,
        gpu: &Gpu,
        tool: &FakePainter,
        flux3: Result<&dyn ImageTool, String>,
        assets: &[PathBuf],
        reference: Option<&Path>,
    ) -> Result<String, String> {
        let mut out = Vec::new();
        let studio = Studio {
            project: &Project::open(&self.game())?,
            tool,
            flux3,
            gpu,
            stages: &Stages::new(&self.root.join("tools")),
        };
        concept(&studio, assets, reference, &mut out)?;
        Ok(String::from_utf8(out).unwrap())
    }

    fn run(&self, tool: &FakePainter, assets: &[PathBuf]) -> Result<String, String> {
        self.run_on(&self.gpu(8000), tool, assets, None)
    }
}

#[test]
fn each_asset_gets_its_images_and_a_record() {
    let setup = Setup::new("images");
    let tool = FakePainter::new("v1");
    let assets = [
        setup.asset(
            "props/crate.toml",
            "description = \"\"\"wooden crate\nwith rope handles.\"\"\"\nseed = 7\nimages = 2",
        ),
        setup.asset("lamp.toml", "description = \"oil lamp\""),
    ];
    setup.run(&tool, &assets).unwrap();
    assert_eq!(tool.made(), [7, 8, 1]);

    let folder = setup.output("props/crate");
    let image = std::fs::read_to_string(folder.join("concept-2.png")).unwrap();
    assert!(image.contains("seed: 8"), "{image}");
    assert!(setup.output("lamp").join("concept-1.png").is_file());

    let record = std::fs::read(folder.join("record.json")).unwrap();
    let record: serde_json::Value = serde_json::from_slice(&record).unwrap();
    assert_eq!(record["asset"], "props/crate");
    assert_eq!(record["model"], "painter");
    assert_eq!(record["license"], "Apache-2.0");
    assert_eq!(record["parts"][0]["version"], "v1");
    assert_eq!(record["images"][1]["file"], "concept-2.png");
    assert_eq!(record["images"][1]["seed"], 8);
    let prompt = record["images"][1]["prompt"].as_str().unwrap();
    for words in [
        "A single wooden crate with rope handles, ",
        "whole object",
        "plain light grey background",
    ] {
        assert!(prompt.contains(words), "{prompt}");
    }
}

#[test]
fn an_asset_file_can_ask_for_another_painter() {
    let setup = Setup::new("painter");
    let (flux2, flux3) = (FakePainter::new("v2"), FakePainter::new("v3"));
    let text = "description = \"oil lamp\"";
    let lamp = setup.asset("lamp.toml", text);
    let sign = setup.asset("sign.toml", &format!("{text}\npainter = \"flux3\""));
    let assets = [lamp, sign];

    // Nothing is made before all of it can be.
    let err = setup.run(&flux2, &assets).unwrap_err();
    assert!(err.contains("FLUX.3 is not installed"), "{err}");
    assert!(flux2.made().is_empty());

    let gpu = setup.gpu(8000);
    setup
        .run_with(&gpu, &flux2, Ok(&flux3), &assets, None)
        .unwrap();
    assert_eq!((flux2.made(), flux3.made()), (vec![1], vec![1]));
    let record = |name| -> serde_json::Value {
        let record = std::fs::read(setup.output(name).join("record.json")).unwrap();
        serde_json::from_slice(&record).unwrap()
    };
    assert_eq!(record("lamp")["painter"], "flux2");
    assert_eq!(record("sign")["painter"], "flux3");
    assert_eq!(record("sign")["parts"][0]["version"], "v3");
}

#[test]
fn only_what_a_change_affects_is_made_again() {
    let setup = Setup::new("stages");
    let tool = FakePainter::new("v1");
    let text = "description = \"wooden crate\"\nseed = 7\n";
    let crate_file = [setup.asset("crate.toml", text)];
    setup.run(&tool, &crate_file).unwrap();
    assert_eq!(tool.made(), [7]);
    let said = setup.run(&tool, &crate_file).unwrap();
    assert!(said.contains("made before"), "{said}");
    assert!(tool.made().is_empty());

    // One more image makes only that one, and one fewer removes it.
    setup.asset("crate.toml", &format!("{text}images = 2"));
    setup.run(&tool, &crate_file).unwrap();
    assert_eq!(tool.made(), [8]);
    let second = setup.output("crate").join("concept-2.png");
    assert!(second.is_file());
    setup.asset("crate.toml", text);
    setup.run(&tool, &crate_file).unwrap();
    assert!(!second.exists());

    // The reference counts by its contents.
    let reference = setup.root.join("look.png");
    for (contents, made) in [("a", vec![7]), ("a", vec![]), ("b", vec![7])] {
        std::fs::write(&reference, contents).unwrap();
        setup
            .run_on(&setup.gpu(8000), &tool, &crate_file, Some(&reference))
            .unwrap();
        assert_eq!(tool.made(), made, "with the reference {contents}");
    }

    setup.asset("crate.toml", "description = \"iron crate\"\nseed = 7");
    setup.run(&tool, &crate_file).unwrap();
    assert_eq!(tool.made(), [7]);
    let newer = FakePainter::new("v2");
    setup.run(&newer, &crate_file).unwrap();
    assert_eq!(newer.made(), [7]);
}

#[test]
fn a_reference_that_changes_during_the_run_is_refused() {
    let setup = Setup::new("reference");
    let assets = [setup.asset("crate.toml", "description = \"crate\"")];
    let reference = setup.root.join("look.png");
    std::fs::write(&reference, "before").unwrap();
    /// Changes the reference while the job waits for memory.
    struct Probe(PathBuf);
    impl GpuProbe for Probe {
        fn free_mib(&self) -> Result<u64, String> {
            std::fs::write(&self.0, "after").unwrap();
            Ok(8000)
        }
        fn total_mib(&self) -> Result<u64, String> {
            Ok(8192)
        }
        fn programs(&self) -> Result<Vec<String>, String> {
            Ok(Vec::new())
        }
    }
    let gpu = Gpu {
        probe: Box::new(Probe(reference.clone())),
        ..setup.gpu(8000)
    };
    let tool = FakePainter::new("v1");
    let err = setup
        .run_on(&gpu, &tool, &assets, Some(&reference))
        .unwrap_err();
    assert!(err.contains("changed during the run"), "{err}");
    assert!(tool.made().is_empty());
}

#[test]
fn a_failed_image_is_not_kept() {
    let setup = Setup::new("failure");
    let tool = FakePainter::new("v1");
    let assets = [setup.asset("crate.toml", "description = \"crate\"")];
    tool.fails.set(true);
    assert!(setup.run(&tool, &assets).is_err());
    assert!(!setup.output("crate").exists());
    tool.fails.set(false);
    setup.run(&tool, &assets).unwrap();
    assert_eq!(tool.made(), [1]);
}

#[test]
fn a_mistake_in_any_file_stops_before_the_first_image() {
    let setup = Setup::new("mistakes");
    let tool = FakePainter::new("v1");
    let good = setup.asset("crate.toml", "description = \"crate\"");
    let outside = setup.root.join("outside.toml");
    std::fs::write(&outside, "description = \"crate\"").unwrap();
    for (bad, message) in [
        (setup.asset("a.toml", "description = \" \""), "empty"),
        (setup.asset("b.toml", "describe = \"crate\""), "describe"),
        (
            setup.asset("c.toml", "description = \"crate\"\nimage = \"none.png\""),
            "none.png",
        ),
        (
            setup.asset("d.toml", "description = \"crate\"\nimage = \"a.toml\""),
            "a.toml is no PNG or JPEG image that can be read",
        ),
        (outside, "is not in"),
        (setup.root.join("none.toml"), "cannot open"),
    ] {
        let err = setup.run(&tool, &[good.clone(), bad]).unwrap_err();
        assert!(err.contains(message), "{err}");
    }
    assert!(tool.made().is_empty());
}

#[test]
fn an_image_of_the_developer_becomes_the_concept() {
    let setup = Setup::new("supplied");
    let tool = FakePainter::new("v1");
    let made = setup.asset("props/lamp.toml", "description = \"lamp\"\nimages = 2");
    setup.run(&tool, &[made]).unwrap();
    assert_eq!(tool.made(), [1, 2]);

    let picture = RgbaImage::from_fn(90, 30, |x, _| {
        Rgba([200, 40, 30, if x < 45 { 0 } else { 255 }])
    });
    let file = setup.asset("props/lamp.png", "");
    picture.save(&file).unwrap();
    let text = "description = \"lamp\"\nimages = 2\nimage = \"lamp.png\"";
    let lamp = setup.asset("props/lamp.toml", text);
    // A look that is not chosen yet does not matter to it.
    setup.asset("vibe.toml", include_str!("support/vibe.toml"));
    setup.run(&tool, &[lamp]).unwrap();
    assert!(tool.made().is_empty(), "nothing is generated");

    let folder = setup.output("props/lamp");
    let concept = image::open(folder.join("concept-1.png")).unwrap();
    assert_eq!(concept.to_rgba8(), picture);
    assert!(!folder.join("concept-2.png").exists());
    let record = std::fs::read(folder.join("record.json")).unwrap();
    let record: serde_json::Value = serde_json::from_slice(&record).unwrap();
    let hash = calyx_gen::hash::of_file(&file).unwrap();
    let image = serde_json::json!({
        "file": "concept-1.png",
        "supplied_by": "the developer",
        "source": "lamp.png",
        "sha256": hash,
    });
    let expected = serde_json::json!({ "asset": "props/lamp", "images": [image] });
    assert_eq!(record, expected);
}

#[test]
fn a_phone_photo_stands_upright() {
    let setup = Setup::new("upright");
    // Lies on its side: the left half is the top of the scene once it is
    // turned right, as orientation 6 asks for.
    let photo = RgbImage::from_fn(64, 32, |x, _| Rgb(if x < 32 { [250; 3] } else { [5; 3] }));
    let mut file = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut file, 95);
    let mut exif = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0".to_vec();
    exif.extend([0; 4]);
    encoder.set_exif_metadata(exif).unwrap();
    encoder.encode_image(&photo).unwrap();
    // The contents say what it is, and not the name.
    std::fs::write(setup.asset("lamp.png", ""), file).unwrap();
    let lamp = setup.asset("lamp.toml", "description = \"lamp\"\nimage = \"lamp.png\"");
    setup.run(&FakePainter::new("v1"), &[lamp]).unwrap();
    let concept = image::open(setup.output("lamp").join("concept-1.png"));
    let concept = concept.unwrap().to_rgb8();
    assert_eq!(concept.dimensions(), (32, 64));
    assert!(concept[(16, 8)][0] > 200 && concept[(16, 56)][0] < 50);
}

#[test]
fn a_job_waits_for_memory_and_names_the_programs_using_the_gpu() {
    let setup = Setup::new("memory");
    let tool = FakePainter::new("v1");
    let assets = [setup.asset("crate.toml", "description = \"crate\"")];
    let said = setup
        .run_on(&setup.gpu(1200), &tool, &assets, None)
        .unwrap();
    for text in ["3600 MiB is needed", "1200 MiB is free", "brave.exe"] {
        assert!(said.contains(text), "{text} is not in: {said}");
    }
    assert_eq!(tool.made(), [1]);
}

#[test]
fn a_job_waits_for_another_job() {
    let setup = Setup::new("turns");
    let assets = [setup.asset("crate.toml", "description = \"crate\"")];
    let lock = setup.gpu(8000).reserve(0, &mut Vec::new()).unwrap();
    std::thread::scope(|scope| {
        let other = scope.spawn(|| {
            let tool = FakePainter::new("v1");
            let said = setup.run(&tool, &assets).unwrap();
            (said, tool.made())
        });
        std::thread::sleep(Duration::from_millis(200));
        assert!(!setup.output("crate").exists());
        drop(lock);
        let (said, made) = other.join().unwrap();
        assert!(said.contains("Waiting for another calyx_gen"), "{said}");
        assert_eq!(made, [1]);
    });
}

#[test]
fn an_editor_somebody_else_started_is_left_alone() {
    let setup = Setup::new("editor");
    let tool = FakePainter::new("v1");
    let assets = [setup.asset("crate.toml", "description = \"crate\"")];
    // What a headless editor on this project looks like from outside.
    let editor = TcpListener::bind("127.0.0.1:0").unwrap();
    editor.set_nonblocking(true).unwrap();
    let discovery = setup.game().join(".calyx/remote-headless.json");
    std::fs::create_dir_all(discovery.parent().unwrap()).unwrap();
    let port = editor.local_addr().unwrap().port();
    std::fs::write(&discovery, format!("{{\"port\": {port}, \"pid\": 1}}")).unwrap();
    setup
        .run_on(&setup.gpu(1200), &tool, &assets, None)
        .unwrap();
    assert_eq!(
        editor.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert!(discovery.is_file());
}

#[test]
fn git_tracks_asset_files_and_ignores_what_is_made() {
    let setup = Setup::new("git");
    let assets = [setup.asset("crate.toml", "description = \"crate\"")];
    setup.run(&FakePainter::new("v1"), &assets).unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(setup.game())
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    git(&["init", "--quiet"]);
    let seen = git(&["ls-files", "--others", "--exclude-standard"]);
    assert_eq!(seen, "asset_sources/crate.toml\nproject.toml\n");
}

#[test]
fn a_project_has_its_full_path() {
    // Blender would look for the images of `../../sandbox` in its own folder.
    let project = Project::open(Path::new("../../sandbox")).unwrap();
    assert!(project.folder().is_absolute());
}

#[test]
fn a_person_is_drawn_whole_with_open_hands() {
    let setup = Setup::new("body");
    let tool = FakePainter::new("v1");
    let text = "description = \"old farmer in blue overalls.\"\n[body]\nheight = ";
    let farmer = [setup.asset("farmer.toml", &format!("{text}1.8"))];
    setup.run(&tool, &farmer).unwrap();
    let image = std::fs::read_to_string(setup.output("farmer").join("concept-1.png")).unwrap();
    for words in [
        "a single old farmer in blue overalls, ",
        "arms straight and raised sideways",
        "clear gaps between the fingers",
        "front view",
    ] {
        assert!(image.contains(words), "{image}");
    }
    assert!(!image.contains("prop"), "{image}");

    tool.made();
    setup.asset("farmer.toml", &format!("{text}180"));
    let error = setup.run(&tool, &farmer).unwrap_err();
    assert!(error.contains("height"), "{error}");
    assert!(tool.made().is_empty());
}
