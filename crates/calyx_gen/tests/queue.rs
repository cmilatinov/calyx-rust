//! `queue` with a fake Colab machine.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::Duration;

use calyx_gen::audio::{Clip, RATE};
use calyx_gen::catalog::Catalog;
use calyx_gen::colab::{Job, Machine, Units};
use calyx_gen::concept::{concept, Studio};
use calyx_gen::image::Flux2Klein;
use calyx_gen::music::music;
use calyx_gen::project::Project;
use calyx_gen::queue::{Kind, Queue, Worker};
use calyx_gen::recording::Booth;
use calyx_gen::sfx::sfx;
use calyx_gen::sky::sky;
use calyx_gen::stage::Stages;
use calyx_gen::texture::texture;
use calyx_gen::{colab_music, colab_sound};
use image::{GrayImage, Luma, Rgb, Rgb32FImage, RgbImage};
use serde_json::{json, Value};

#[allow(dead_code)]
#[path = "support/meshes.rs"]
mod meshes;
use meshes::contents;
#[path = "support/painted.rs"]
mod painted;
use painted::Game;

/// What happens to one item.
#[derive(Clone, Copy)]
enum Fate {
    Made,
    Fails,
    /// The machine disappears.
    Lost,
    /// The PC is offline for a while, and the machine goes on.
    Offline,
    /// `calyx_gen` is killed.
    Killed,
}

/// Writes the approved image as the object, [`skinned`] as a person with a skeleton,
/// [`maps`] for a texture and [`tone`] for a sound. It uses 50 units in a second, and an
/// item takes at least 20 ms.
struct FakeColab {
    running: Cell<bool>,
    /// How often it has no GPU free before it gives one.
    busy: Cell<u32>,
    /// How often it does not answer.
    silent: Cell<u32>,
    /// How often asking for it fails before it is given.
    start_errors: Cell<u32>,
    /// From which item on another session runs too, which uses as much.
    shared_from: Cell<usize>,
    /// Whether it starts without saying so.
    starts_silently: Cell<bool>,
    fates: RefCell<Vec<Fate>>,
    /// What was asked of it.
    log: RefCell<Vec<String>>,
    /// Called after every item.
    then: RefCell<Box<dyn FnMut(usize)>>,
    made: Cell<usize>,
}

impl FakeColab {
    /// Makes items as `fates` say, and all others.
    fn new(fates: &[Fate]) -> Self {
        Self {
            running: Cell::new(false),
            busy: Cell::new(0),
            silent: Cell::new(0),
            start_errors: Cell::new(0),
            shared_from: Cell::new(usize::MAX),
            starts_silently: Cell::new(false),
            fates: RefCell::new(fates.to_vec()),
            log: RefCell::default(),
            then: RefCell::new(Box::new(|_| {})),
            made: Cell::new(0),
        }
    }

    fn log(&self, text: impl Into<String>) {
        self.log.borrow_mut().push(text.into());
    }

    fn answer(&self) -> Result<(), String> {
        if self.silent.get() == 0 {
            return Ok(());
        }
        self.silent.set(self.silent.get() - 1);
        Err("no network".to_string())
    }

    /// What was asked of it since the last call.
    fn asked(&self) -> Vec<String> {
        self.log.take()
    }
}

impl Machine for FakeColab {
    fn start(&self) -> Result<Option<String>, String> {
        if self.busy.get() > 0 {
            self.busy.set(self.busy.get() - 1);
            return Ok(None);
        }
        if self.start_errors.get() > 0 {
            self.start_errors.set(self.start_errors.get() - 1);
            return Err("no network".to_string());
        }
        assert!(!self.running.replace(true), "it is started once");
        self.log("start");
        if self.starts_silently.take() {
            self.silent.set(3);
            return Err("no network".to_string());
        }
        Ok(Some("L4".to_string()))
    }

    fn is_running(&self) -> Result<bool, String> {
        self.answer()?;
        Ok(self.running.get())
    }

    fn run(&self, job: &Job) -> Result<(), String> {
        assert!(self.running.get(), "a job needs a running machine");
        if job.outputs.is_empty() {
            self.log("set up");
            return Ok(());
        }
        let input = job
            .inputs
            .first()
            .map(|(file, _)| std::fs::read(file).unwrap());
        let seed = job.script.split_once("\\\"seed\\\":").map(|(_, rest)| {
            let digits = rest.split(|c: char| !c.is_ascii_digit()).next();
            digits.unwrap().parse::<u32>().unwrap()
        });
        let is_texture = job.outputs.len() == 5;
        let is_sky = job.outputs[0].1.ends_with("light.exr");
        self.log(match &input {
            None => format!("sound {}", seed.unwrap()),
            Some(_) if is_texture => "texture".to_string(),
            Some(_) if is_sky => format!("sky {}", seed.unwrap()),
            Some(text) => String::from_utf8(text.clone()).unwrap(),
        });
        std::thread::sleep(Duration::from_millis(20));
        let fate = match self.fates.borrow_mut().as_mut_slice() {
            [] => Fate::Made,
            fates => std::mem::replace(&mut fates[0], Fate::Made),
        };
        if !self.fates.borrow().is_empty() {
            self.fates.borrow_mut().remove(0);
        }
        match fate {
            Fate::Made => {
                match (input, job.outputs.as_slice()) {
                    (None, [(_, file)]) if file.ends_with("music.wav") => {
                        let hum = (0..32 * RATE).map(|at| 0.1 * (at as f32 * 0.06).sin());
                        Clip::new(vec![hum.collect()]).write(file).unwrap()
                    }
                    (None, [(_, file)]) => tone(seed.unwrap()).write(file).unwrap(),
                    (Some(picture), [(_, file)]) if is_sky => light(&picture, file),
                    (Some(_), [(_, file)]) => std::fs::write(file, skinned()).unwrap(),
                    // The object comes with its outline.
                    (Some(image), [(_, file), _]) => std::fs::write(file, image).unwrap(),
                    (Some(picture), files) => maps(&picture, files),
                    (None, _) => panic!("a sound is one file"),
                }
                self.made.set(self.made.get() + 1);
                (self.then.borrow_mut())(self.made.get());
                Ok(())
            }
            Fate::Fails => Err("the image is empty".to_string()),
            Fate::Lost => {
                self.running.set(false);
                Err("connection closed".to_string())
            }
            Fate::Offline => {
                self.silent.set(3);
                Err("no network".to_string())
            }
            Fate::Killed => panic!("killed"),
        }
    }

    fn units(&self) -> Result<Units, String> {
        let sessions = 1 + u32::from(self.made.get() >= self.shared_from.get());
        let running = f64::from(u8::from(self.running.get()));
        Ok(Units {
            per_hour: 180_000.0 * running * f64::from(sessions),
            sessions,
        })
    }

    fn stop(&self) -> Result<(), String> {
        assert!(self.running.replace(false), "only a running one is stopped");
        self.log("stop");
        Ok(())
    }
}

/// Seven beeps, or silence for the seed 5.
fn tone(seed: u32) -> Clip {
    let gain = if seed == 5 { 0.0 } else { 0.02 * seed as f32 };
    let samples = (0..8 * RATE).map(|at| match at % RATE {
        within if at > RATE && within < RATE / 4 => gain * (at as f32 * 0.06).sin(),
        _ => 0.0,
    });
    Clip::new(vec![samples.collect()])
}

/// The picture at half its size, which is quicker, and which rises to the right and faces up the image, with a
/// roughness of 100 and an occlusion of 200.
fn maps(picture: &[u8], files: &[(String, PathBuf)]) {
    let picture = image::load_from_memory(picture).unwrap().to_rgb8();
    let size = picture.width() / 2;
    let grey = |value: u8| GrayImage::from_pixel(size, size, Luma([value]));
    for (_, file) in files {
        let saved = match file.file_stem().unwrap().to_str().unwrap() {
            "color" => RgbImage::from_fn(size, size, |x, y| picture[(x * 2, y * 2)]).save(file),
            "height" => {
                let rising = |x, _| Luma([(x * 100) as u16]);
                image::ImageBuffer::from_fn(size, size, rising).save(file)
            }
            "normal" => RgbImage::from_pixel(size, size, Rgb([128, 200, 231])).save(file),
            "roughness" => grey(100).save(file),
            "occlusion" => grey(200).save(file),
            other => panic!("no map is called {other}"),
        };
        saved.unwrap();
    }
}

/// The light of a picture whose white is 1 and whose sun is 400 times as bright.
fn light(picture: &[u8], file: &Path) {
    let picture = image::load_from_memory(picture).unwrap().to_rgb8();
    let light = Rgb32FImage::from_fn(picture.width(), picture.height(), |x, y| {
        Rgb(match picture[(x, y)].0 {
            [255, 255, 255] => [400.0; 3],
            shown => shown.map(|value| (f32::from(value) / 255.0).powi(2)),
        })
    });
    light.save(file).unwrap();
}

/// A person half a meter tall beside the origin, with hips 0.3 m above the soles and a chest
/// above them.
fn skinned() -> Vec<u8> {
    let points = [[0.9_f32, -0.2, 0.4], [1.1, 0.3, 0.4], [1.0, 0.0, 0.6]];
    // The hips are at (1, 0.1, 0.5) and the chest 0.1 m higher, without a turn.
    let bind = |up: f32| {
        [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [-1.0, -up, -0.5, 1.0],
        ]
    };
    let numbers = points.into_iter().flatten();
    let numbers = numbers.chain([bind(0.1), bind(0.2)].into_iter().flatten().flatten());
    let bin: Vec<u8> = numbers.flat_map(f32::to_le_bytes).collect();
    let json = json!({
        "nodes": [
            { "name": "hips", "translation": [1, 0.1, 0.5], "children": [1] },
            { "name": "chest", "translation": [0, 0.1, 0] },
            { "name": "person", "mesh": 0, "skin": 0 },
            { "name": "Armature", "children": [0, 2] },
        ],
        "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 } }] }],
        "skins": [{ "joints": [0, 1], "inverseBindMatrices": 1 }],
        "accessors": [
            { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" },
            { "bufferView": 1, "componentType": 5126, "count": 2, "type": "MAT4" },
        ],
        "bufferViews": [
            { "buffer": 0, "byteLength": 36 },
            { "buffer": 0, "byteOffset": 36, "byteLength": 128 },
        ],
        "buffers": [{ "byteLength": bin.len() }],
    });
    let mut json = json.to_string().into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut file = b"glTF".to_vec();
    let length = 28 + json.len() + bin.len();
    file.extend([2, length as u32].map(u32::to_le_bytes).concat());
    for (kind, data) in [(b"JSON", json), (b"BIN\0", bin)] {
        file.extend((data.len() as u32).to_le_bytes());
        file.extend(kind);
        file.extend(data);
    }
    file
}

/// A project and a tools folder of its own for each test.
struct Setup {
    root: PathBuf,
}

impl Setup {
    fn new(name: &str) -> Self {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("queue {name}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("game/asset_sources")).unwrap();
        std::fs::write(root.join("game/project.toml"), "").unwrap();
        Self { root }
    }

    /// The asset file of a prop whose concept image holds its name.
    fn prop(&self, name: &str) -> PathBuf {
        let folder = self.output(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("concept-1.png"), name).unwrap();
        let prompt = format!(
            "A single {name}, video game prop concept, whole object fully visible and centered, \
             three-quarter view from slightly above, plain light grey background, flat even \
             diffuse lighting, no shadows, no text"
        );
        let record = json!({ "images": [{ "prompt": prompt, "seed": 1 }] });
        std::fs::write(folder.join("record.json"), record.to_string()).unwrap();
        let path = self.root.join(format!("game/asset_sources/{name}.toml"));
        let text = format!("description = \"{name}\"\n[model]\nsize = 1\n");
        std::fs::write(&path, text).unwrap();
        path
    }

    fn output(&self, name: &str) -> PathBuf {
        self.root.join("game/assets/calyx_gen").join(name)
    }

    fn object(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.output(name).join(format!("{name}_colab.glb"))).ok()
    }

    fn with<T>(&self, run: impl FnOnce(&Queue, &mut Vec<u8>) -> T) -> (T, String) {
        let catalog = Catalog::built_in();
        let tools = self.root.join("tools");
        let stages = Stages::new(&tools);
        let mut out = Vec::new();
        let result = run(&Queue::new(&tools, &catalog, &stages), &mut out);
        (result, String::from_utf8(out).unwrap())
    }

    /// The asset file of a person whose supplied image holds their name.
    fn person(&self, name: &str) -> PathBuf {
        let path = self.prop(name);
        let text = format!("description = \"{name}\"\nimage = \"{name}.png\"\n");
        std::fs::write(&path, text + "[body]\nheight = 1.8\n").unwrap();
        let image = path.with_extension("png");
        std::fs::write(&image, name).unwrap();
        let sha256 = calyx_gen::hash::of_file(&image).unwrap();
        let record = json!({ "images": [{ "sha256": sha256 }] }).to_string();
        std::fs::write(self.output(name).join("record.json"), record).unwrap();
        path
    }

    fn add(&self, assets: &[PathBuf]) -> Result<(), String> {
        self.add_as(Kind::Prop, assets)
    }

    fn add_as(&self, kind: Kind, assets: &[PathBuf]) -> Result<(), String> {
        let project = Project::open(&self.root.join("game"))?;
        self.with(|queue, out| queue.add(kind, &project, assets, out))
            .0
    }

    fn run(&self, machine: &FakeColab) -> String {
        let worker = Worker {
            machine,
            lock_file: self.root.join("colab.lock"),
            poll: Duration::from_millis(1),
            idle: Duration::from_millis(20),
        };
        let (result, said) = self.with(|queue, out| queue.run(&worker, out));
        result.unwrap();
        said
    }

    fn status(&self) -> String {
        let (result, said) = self.with(|queue, out| queue.status(out));
        result.unwrap();
        said
    }
}

/// The units that `said` names after `what`.
fn units(said: &str, what: &str) -> Vec<f64> {
    let rest = said.split(what).skip(1);
    rest.map(|rest| rest.split_once(" units").unwrap().0.parse().unwrap())
        .collect()
}

#[test]
fn approved_props_are_made_in_their_order_with_a_record() {
    let setup = Setup::new("order");
    setup
        .add(&[setup.prop("lamp"), setup.prop("barrel")])
        .unwrap();
    setup.add(&[setup.prop("anvil")]).unwrap();
    assert_eq!(setup.status().matches("waiting").count(), 3);
    let colab = FakeColab::new(&[]);
    let said = setup.run(&colab);
    assert_eq!(
        colab.asked(),
        ["start", "set up", "lamp", "barrel", "anvil", "stop"]
    );
    let items = units(&said, "finished, ");
    assert!(
        items.len() == 3 && items.iter().all(|&item| item >= 1.0),
        "{said}"
    );
    assert_eq!(units(&said, "set the machine up, ").len(), 1, "{said}");
    let all = units(&said, "Stopped the Colab machine, ");
    assert!(all[0] >= items.iter().sum(), "{said}");
    assert_eq!(setup.object("barrel").unwrap(), "barrel");

    let record = std::fs::read(setup.output("lamp").join("colab-record.json")).unwrap();
    let record: Value = serde_json::from_slice(&record).unwrap();
    assert_eq!(record["asset"], "lamp");
    assert_eq!(record["model"], "TRELLIS.2");
    assert_eq!(record["license"], "MIT");
    assert_eq!(record["units"], items[0]);
    assert_eq!(record["seed"], 1);
    assert_eq!(record["concept"]["file"], "concept-1.png");
    assert!(record["parts"].as_array().unwrap().len() > 1);
    assert_eq!(setup.status().matches("finished").count(), 3);
}

#[test]
fn the_approved_image_is_used_whatever_happens_to_the_file() {
    let setup = Setup::new("approved");
    let lamp = setup.prop("lamp");
    setup.add(std::slice::from_ref(&lamp)).unwrap();
    std::fs::write(setup.output("lamp").join("concept-1.png"), "another").unwrap();
    std::fs::remove_file(lamp).unwrap();
    setup.run(&FakeColab::new(&[]));
    assert_eq!(setup.object("lamp").unwrap(), "lamp");
}

#[test]
fn an_image_that_the_developer_supplied_is_made_too() {
    let setup = Setup::new("supplied");
    let lamp = setup.prop("lamp");
    let photo = setup.root.join("game/asset_sources/lamp.jpg");
    std::fs::write(&photo, "a photo").unwrap();
    std::fs::write(
        &lamp,
        "description = \"lamp\"\nimage = \"lamp.jpg\"\n[model]\nsize = 1\n",
    )
    .unwrap();
    // The concept image was made before the asset file named a photo.
    let err = setup.add(std::slice::from_ref(&lamp)).unwrap_err();
    assert!(err.contains("calyx_gen concept"), "{err}");

    let sha256 = calyx_gen::hash::of_file(&photo).unwrap();
    let record = json!({ "images": [{ "supplied_by": "the developer", "sha256": sha256 }] });
    std::fs::write(setup.output("lamp").join("record.json"), record.to_string()).unwrap();
    setup.add(&[lamp]).unwrap();
    setup.run(&FakeColab::new(&[]));
    assert_eq!(setup.object("lamp").unwrap(), "lamp");
    let record = std::fs::read_to_string(setup.output("lamp").join("colab-record.json")).unwrap();
    assert!(record.contains("the developer"), "{record}");
}

#[test]
fn props_added_during_a_run_are_made_too() {
    let setup = Setup::new("meanwhile");
    setup.add(&[setup.prop("lamp")]).unwrap();
    let colab = FakeColab::new(&[]);
    let late = Setup {
        root: setup.root.clone(),
    };
    *colab.then.borrow_mut() = Box::new(move |made| {
        if made == 1 {
            late.add(&[late.prop("barrel")]).unwrap();
        }
    });
    let said = setup.run(&colab);
    assert_eq!(colab.asked(), ["start", "set up", "lamp", "barrel", "stop"]);
    assert!(said.contains("Nothing is waiting"), "{said}");
}

#[test]
fn a_failed_prop_does_not_stop_the_others_and_can_be_added_again() {
    let setup = Setup::new("failed");
    let lamp = setup.prop("lamp");
    setup.add(&[lamp.clone(), setup.prop("barrel")]).unwrap();
    let colab = FakeColab::new(&[Fate::Fails]);
    let said = setup.run(&colab);
    assert!(units(&said, "failed, ")[0] >= 1.0, "{said}");
    let reason = "units: the image is empty";
    assert!(said.contains(reason), "{said}");
    assert_eq!(colab.asked(), ["start", "set up", "lamp", "barrel", "stop"]);
    assert!(setup.object("lamp").is_none() && setup.object("barrel").is_some());
    assert!(setup.status().contains(reason));

    setup.add(&[lamp]).unwrap();
    setup.run(&colab);
    assert_eq!(setup.object("lamp").unwrap(), "lamp");
    assert!(!setup.status().contains("failed"));
}

#[test]
fn a_prop_whose_machine_is_lost_runs_once_more() {
    let setup = Setup::new("lost");
    setup
        .add(&[setup.prop("lamp"), setup.prop("barrel")])
        .unwrap();
    let colab = FakeColab::new(&[Fate::Lost, Fate::Made, Fate::Lost, Fate::Lost]);
    let said = setup.run(&colab);
    let again = ["start", "set up"];
    let lamp = [&again[..], &["lamp"], &again, &["lamp"]].concat();
    let barrel = [&["barrel"][..], &again, &["barrel"]].concat();
    assert_eq!(colab.asked(), [lamp, barrel].concat());
    assert!(said.contains("trying again on a new one"), "{said}");
    // Both attempts count.
    assert!(units(&said, "finished, ")[0] >= 2.0, "{said}");
    assert!(units(&said, "failed, ")[0] >= 2.0, "{said}");
    assert!(setup.object("lamp").is_some());
    assert!(setup.status().contains("barrel: failed"));
}

#[test]
fn a_machine_is_not_forgotten_while_colab_does_not_answer() {
    let setup = Setup::new("offline");
    setup
        .add(&[setup.prop("lamp"), setup.prop("barrel")])
        .unwrap();
    let colab = FakeColab::new(&[Fate::Offline]);
    let said = setup.run(&colab);
    assert_eq!(said.matches("does not answer").count(), 1, "{said}");
    assert_eq!(colab.asked(), ["start", "set up", "lamp", "barrel", "stop"]);
    assert!(setup.object("lamp").is_none() && setup.object("barrel").is_some());
}

#[test]
fn a_machine_that_started_without_an_answer_is_used() {
    let setup = Setup::new("silent start");
    setup.add(&[setup.prop("lamp")]).unwrap();
    let colab = FakeColab::new(&[]);
    colab.starts_silently.set(true);
    setup.run(&colab);
    assert_eq!(colab.asked(), ["start", "set up", "lamp", "stop"]);
}

#[test]
fn errors_while_waiting_for_a_gpu_do_not_count_as_tries() {
    let setup = Setup::new("start errors");
    setup.add(&[setup.prop("lamp")]).unwrap();
    let colab = FakeColab::new(&[Fate::Lost]);
    colab.start_errors.set(3);
    let said = setup.run(&colab);
    let again = ["start", "set up", "lamp"];
    assert_eq!(colab.asked(), [&again[..], &again, &["stop"]].concat());
    assert_eq!(said.matches("no network").count(), 1, "{said}");
    assert!(!said.contains("gives no GPU"), "{said}");
    assert!(setup.object("lamp").is_some());
}

#[test]
fn units_include_another_session_that_starts_later() {
    let setup = Setup::new("shared");
    setup
        .add(&[setup.prop("lamp"), setup.prop("crate"), setup.prop("sign")])
        .unwrap();
    let colab = FakeColab::new(&[]);
    colab.shared_from.set(2);
    let said = setup.run(&colab);
    assert_eq!(said.matches("another Colab session").count(), 1, "{said}");
    let used = units(&said, "finished, ");
    // An item takes at least 20 ms, at 50 units in a second and then at 100.
    assert!(
        used[0] >= 1.0 && used[1..].iter().all(|used| *used >= 2.0),
        "{said}"
    );
}

#[test]
fn the_queue_waits_for_a_free_gpu() {
    let setup = Setup::new("busy");
    setup.add(&[setup.prop("lamp")]).unwrap();
    let colab = FakeColab::new(&[]);
    colab.busy.set(3);
    let said = setup.run(&colab);
    assert_eq!(said.matches("gives no GPU").count(), 1, "{said}");
    assert!(setup.object("lamp").is_some());
}

#[test]
fn a_killed_run_is_continued_without_making_anything_twice() {
    let setup = Setup::new("killed");
    let names = ["lamp", "barrel", "anvil"];
    setup.add(&names.map(|name| setup.prop(name))).unwrap();
    let colab = FakeColab::new(&[Fate::Made, Fate::Killed]);
    let run = std::panic::AssertUnwindSafe(|| setup.run(&colab));
    assert!(std::panic::catch_unwind(run).is_err());
    assert!(setup.status().contains("barrel: running"));
    colab.asked();

    let said = setup.run(&colab);
    assert!(said.contains("that an earlier run left"), "{said}");
    assert_eq!(
        colab.asked(),
        ["stop", "start", "set up", "barrel", "anvil", "stop"]
    );
    assert!(names.iter().all(|name| setup.object(name).is_some()));
}

#[test]
fn a_stored_result_needs_no_machine() {
    let setup = Setup::new("stored");
    let lamp = setup.prop("lamp");
    let colab = FakeColab::new(&[]);
    setup.add(std::slice::from_ref(&lamp)).unwrap();
    setup.run(&colab);
    colab.asked();
    std::fs::remove_file(setup.output("lamp").join("lamp_colab.glb")).unwrap();
    setup.add(&[lamp]).unwrap();
    setup.run(&colab);
    assert!(colab.asked().is_empty());
    assert_eq!(setup.object("lamp").unwrap(), "lamp");
}

#[test]
fn nothing_is_added_when_one_asset_has_a_mistake() {
    let setup = Setup::new("mistake");
    let lamp = setup.prop("lamp");
    let barrel = setup.prop("barrel");
    std::fs::remove_file(setup.output("barrel").join("concept-1.png")).unwrap();
    let err = setup.add(&[lamp, barrel]).unwrap_err();
    assert!(err.contains("calyx_gen concept"), "{err}");
    assert!(setup.status().contains("empty"));
}

#[test]
fn people_from_the_developers_images_are_made_with_their_own_model() {
    let setup = Setup::new("people");
    let farmer = setup.person("farmer");
    setup.add(&[setup.prop("lamp")]).unwrap();
    setup
        .add_as(Kind::Person, std::slice::from_ref(&farmer))
        .unwrap();
    let colab = FakeColab::new(&[]);
    setup.run(&colab);
    // Each kind needs models of its own, and a person gets a skeleton after the body.
    let done = [
        "start", "set up", "lamp", "set up", "set up", "farmer", "farmer", "stop",
    ];
    assert_eq!(colab.asked(), done);
    let folder = setup.output("farmer");
    // 1.8 m tall as the asset file says, on the floor, with the hips above the origin.
    let farmer_file = std::fs::read(folder.join("farmer_colab.glb")).unwrap();
    let (gltf, bin) = contents(&farmer_file);
    let near = |found: &[f64], wanted: &[f64]| {
        let same = found.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1e-5);
        assert!(
            same && found.len() == wanted.len(),
            "{found:?}, not {wanted:?}"
        );
    };
    let list = |value: &Value| serde_json::from_value::<Vec<f64>>(value.clone()).unwrap();
    near(&list(&gltf["accessors"][0]["min"]), &[-0.36, 0.0, -0.36]);
    near(&list(&gltf["accessors"][0]["max"]), &[0.36, 1.8, 0.36]);
    near(&list(&gltf["nodes"][0]["translation"]), &[0.0, 1.08, 0.0]);
    near(&list(&gltf["nodes"][1]["translation"]), &[0.0, 0.36, 0.0]);
    // Each binding still takes the place of its bone to zero.
    let floats: Vec<f64> = bin[36..164]
        .chunks(4)
        .map(|bytes| f64::from(f32::from_le_bytes(bytes.try_into().unwrap())))
        .collect();
    near(&floats[12..16], &[0.0, -1.08, 0.0, 1.0]);
    near(&floats[28..32], &[0.0, -1.44, 0.0, 1.0]);
    let record = std::fs::read(setup.output("farmer").join("colab-record.json")).unwrap();
    let record: serde_json::Value = serde_json::from_slice(&record).unwrap();
    assert_eq!(record["model"], "SDForcer");
    let parts = record["parts"].as_array().unwrap();
    assert!(parts.iter().any(|part| part["name"] == "SkinTokens"));

    let error = setup.add(&[farmer]).unwrap_err();
    assert!(error.contains("[model]"), "{error}");
}

/// A project whose textures are stored as those of the PC's own image tool.
fn textured(name: &str) -> (Setup, Game) {
    let mut game = Game::new(&format!("queue {name}"));
    game.tool = Flux2Klein::pinned(&Catalog::built_in()).unwrap();
    let root = game.root.clone();
    (Setup { root }, game)
}

fn planks(x: u32, _: u32) -> [u8; 3] {
    if x % 128 < 8 {
        [60, 40, 30]
    } else {
        [150, 110, 80]
    }
}

#[test]
fn an_approved_texture_gets_larger_maps_and_keeps_its_picture_and_material() {
    let (setup, game) = textured("texture");
    let text = "description = \"planks\"\nmaterial = \"metal\"\nseed = 4\n";
    let asset = game.asset("planks.toml", text);
    let add = || setup.add_as(Kind::Texture, std::slice::from_ref(&asset));
    assert!(add().unwrap_err().contains("run `calyx_gen texture`"));
    game.run(texture, std::slice::from_ref(&asset), &planks)
        .unwrap();
    // Another picture than the approved one is not sent.
    game.asset("planks.toml", &text.replace('4', "5"));
    assert!(add().unwrap_err().contains("run `calyx_gen texture`"));
    game.asset("planks.toml", text);

    let folder = game.output("planks");
    let read = |file: &str| std::fs::read(folder.join(file)).unwrap();
    let kept = ["planks.cxmat", "planks.meta", "color.meta"];
    let before = kept.map(read);
    let small = image::open(folder.join("color.png")).unwrap().to_rgb8();
    add().unwrap();
    let colab = FakeColab::new(&[]);
    setup.run(&colab);
    assert_eq!(colab.asked(), ["start", "set up", "texture", "stop"]);

    assert_eq!(kept.map(read), before);
    let open = |name: &str| image::open(folder.join(name)).unwrap();
    let color = open("color.png").to_rgb8();
    assert_eq!(color.dimensions(), (512, 512));
    for at in [1, 30, 350] {
        let (new, old) = (color[(at, 4)], small[(at * 2, 8)]);
        let same = new.0.iter().zip(old.0).all(|(a, b)| a.abs_diff(b) < 12);
        assert!(same, "{new:?} {old:?}");
    }
    assert_eq!(open("height.png").to_luma16()[(300, 0)][0], 30_000);
    // Green stays up the image, and the material sets the metalness.
    assert!(open("normal.png").to_rgb8()[(5, 5)][1] > 190);
    assert_eq!(open("orm.png").to_rgb8()[(5, 5)], Rgb([200, 100, 255]));
    assert_eq!(open("tiled.png").width(), 1536);
    let record = painted::record(&folder);
    assert_eq!(record["model"], "Comfy Tatami");
    assert_eq!(record["picture_tool"]["model"], "FLUX.2 klein 4B");
    assert_eq!(record["images"][0]["seed"], 4);
    assert!(record["units"].as_f64().unwrap() > 0.0);

    // Another relief needs neither a new approval nor the machine.
    game.asset("planks.toml", &format!("{text}relief = 0.0"));
    add().unwrap();
    setup.run(&colab);
    assert!(colab.asked().is_empty());
    let flat = open("normal.png").to_rgb8()[(5, 5)];
    assert_eq!(flat, Rgb([128, 128, 255]));
}

/// A blue sky with a wide white glow around its sun, over dark ground.
fn glowing(x: u32, y: u32) -> [u8; 3] {
    let from_sun = (x as f32 - 1500.0).hypot(y as f32 - 300.0);
    match (y, from_sun) {
        (600.., _) => [60, 50, 40],
        (_, ..25.0) => [255; 3],
        (_, ..60.0) => [250, 200, 120],
        _ => [70, 120, 190],
    }
}

#[test]
fn an_approved_sky_gets_the_light_of_its_sun_and_keeps_its_picture() {
    let (setup, game) = textured("sky");
    let text = "description = \"clear sky\"\nseed = 4\n";
    let asset = game.asset("clear.toml", text);
    let add = || setup.add_as(Kind::Sky, std::slice::from_ref(&asset));
    assert!(add().unwrap_err().contains("run `calyx_gen sky`"));
    game.run(sky, std::slice::from_ref(&asset), &glowing)
        .unwrap();
    // Another picture than the approved one is not sent.
    for changed in [text.replace('4', "5"), format!("{text}horizon = 0.5\n")] {
        game.asset("clear.toml", &changed);
        assert!(add().unwrap_err().contains("run `calyx_gen sky`"));
    }
    game.asset("clear.toml", text);

    let folder = game.output("clear");
    let radiance = || image::open(folder.join("sky.exr")).unwrap().to_rgb32f();
    let picture = std::fs::read(folder.join("panorama.png")).unwrap();
    let (on_pc, sun_on_pc) = (
        radiance(),
        painted::record(&folder)["directional_light"].clone(),
    );
    add().unwrap();
    let colab = FakeColab::new(&[]);
    setup.run(&colab);
    assert_eq!(colab.asked(), ["start", "set up", "sky 4", "stop"]);

    assert!(!folder.join("layout.png").exists());
    assert_eq!(std::fs::read(folder.join("panorama.png")).unwrap(), picture);
    let made = radiance();
    // Most of the picture is blue sky, which is as bright as before.
    let brightness = |pixel: &Rgb<f32>| 0.2126 * pixel[0] + 0.7152 * pixel[1] + 0.0722 * pixel[2];
    let (new, old) = (
        brightness(&made[(100, 400)]),
        brightness(&on_pc[(100, 400)]),
    );
    assert!((new / old - 1.0).abs() < 0.02, "{new} {old}");
    // The horizon moved from row 600 to 512, and the sun with it.
    let sun = made[(1500, 256)];
    assert!(sun[0] > 5.0 * on_pc[(1500, 256)][0], "{sun:?}");
    // Calyx counts no more than this.
    assert!(sun[0] <= 50.0, "{sun:?}");
    let record = painted::record(&folder);
    assert_eq!(record["model"], "UniHDR");
    assert_eq!(record["picture_tool"]["model"], "FLUX.2 klein 4B");
    assert_eq!(record["images"][0]["seed"], 4);
    assert!(record["units"].as_f64().unwrap() > 0.0);
    let light = &record["directional_light"];
    for axis in 0..3 {
        let of = |light: &Value| light["towards"][axis].as_f64().unwrap();
        assert!(
            (of(light) - of(&sun_on_pc)).abs() < 0.02,
            "{light} {sun_on_pc}"
        );
    }
}

/// `concept` without a reference of its own.
fn sheets_of(
    studio: &Studio,
    assets: &[PathBuf],
    out: &mut dyn std::io::Write,
) -> Result<(), String> {
    concept(studio, assets, None, out)
}

#[test]
fn a_texture_from_colab_follows_the_vibe() {
    let (setup, game) = textured("vibe");
    let vibe = include_str!("support/vibe.toml");
    let sheets = game.asset("vibe.toml", vibe);
    let grey = |_, _| [128; 3];
    game.run(sheets_of, &[sheets], &grey).unwrap();
    game.asset("vibe.toml", &format!("{vibe}sheet = 1"));
    let asset = game.asset(
        "planks.toml",
        "description = \"planks\"\nmaterial = \"wood\"",
    );
    game.run(texture, std::slice::from_ref(&asset), &planks)
        .unwrap();
    setup.add_as(Kind::Texture, &[asset]).unwrap();
    setup.run(&FakeColab::new(&[]));
    let folder = game.output("planks");
    // 100 of 255 is smoother than the vibe allows, which begins at 0.4.
    let roughness = image::open(folder.join("orm.png")).unwrap().to_rgb8()[(5, 5)][1];
    assert!(roughness > 100, "{roughness}");
    assert!(
        painted::record(&folder)["correction"]["color_moved"]
            .as_f64()
            .unwrap()
            > 0.0
    );
}

#[test]
fn a_sound_comes_in_takes_to_choose_from() {
    let game = Game::new("queue takes");
    let setup = Setup {
        root: game.root.clone(),
    };
    let text = "description = \"a beep\"\nseconds = 8\nseed = 5\ntakes = 3\nvariations = 2\n";
    let asset = game.asset("beep.toml", text);
    // The description is enough, without any image.
    setup
        .add_as(Kind::Sfx, std::slice::from_ref(&asset))
        .unwrap();
    // The run is ended after the second take.
    let colab = FakeColab::new(&[Fate::Made, Fate::Made, Fate::Killed]);
    let run = std::panic::AssertUnwindSafe(|| setup.run(&colab));
    assert!(std::panic::catch_unwind(run).is_err());
    let takes = ["start", "set up", "sound 5", "sound 6", "sound 7"];
    assert_eq!(colab.asked(), takes);
    let said = setup.run(&colab);
    assert_eq!(
        colab.asked(),
        ["stop", "start", "set up", "sound 7", "stop"]
    );
    assert!(said.contains("listen.html"), "{said}");

    let folder = game.output("beep");
    let loudness = |file: &str| Clip::read(&folder.join(file)).unwrap().loudest_moment();
    for file in [
        "take-2-1.wav",
        "take-2-2.wav",
        "take-3-1.wav",
        "sound-2.wav",
    ] {
        assert!((loudness(file) + 20.0).abs() < 0.1, "{file}");
    }
    // The first one is silent, so the second is in the game.
    let chosen = |take: usize| painted::record(&folder)["takes"][take - 1]["chosen"] == true;
    assert!(!chosen(1) && chosen(2) && !chosen(3));
    let page = std::fs::read_to_string(game.output("listen.html")).unwrap();
    for text in [
        "<h3>Take 1 (seed 5)</h3>\n<p>the generated sound is silent",
        "<h3>Take 2 (seed 6), the one in the game</h3>",
        "src=\"beep/take-3-2.wav\"",
        "src=\"beep/sound-1.wav\"",
    ] {
        assert!(page.contains(text), "{text} is not in {page}");
    }

    // A choice that does not exist shows before a machine is rented.
    game.asset("beep.toml", &format!("{text}take = 4"));
    let err = setup
        .add_as(Kind::Sfx, std::slice::from_ref(&asset))
        .unwrap_err();
    assert!(err.contains("there is no take 4"), "{err}");

    // The number in the asset file chooses another one, without a machine.
    let sfx = |text: &str| {
        let asset = game.asset("beep.toml", text);
        let booth = Booth {
            project: &game.project(),
            tool: Err("MOSS is not installed".to_string()),
            gpu: &game.gpu(),
            stages: &Stages::new(&game.root.join("tools")),
        };
        let colab = colab_sound::info(&Catalog::built_in()).unwrap();
        sfx(&booth, &colab, &[asset], &mut Vec::new())
    };
    let text = text.replace("variations = 2", "variations = 1");
    sfx(&format!("{text}take = 3")).unwrap();
    assert!(!chosen(2) && chosen(3));
    let read = |file: &str| std::fs::read(folder.join(file)).unwrap();
    assert_eq!(read("sound-1.wav"), read("take-3-1.wav"));
    assert!(!folder.join("sound-2.wav").exists() && !folder.join("take-2-2.wav").exists());
    let err = sfx(&format!("{text}take = 1")).unwrap_err();
    assert!(
        err.contains("take 1: the generated sound is silent"),
        "{err}"
    );
    // Only words that have no takes need the model of this PC.
    let err = sfx(&text.replace("a beep", "a bell")).unwrap_err();
    assert_eq!(err, "MOSS is not installed");
    // The game keeps its sound, and the page has the takes to choose another from.
    assert!(folder.join("sound-1.wav").is_file());
    let page = std::fs::read_to_string(game.output("listen.html")).unwrap();
    assert!(page.contains("src=\"beep/take-3-1.wav\"") && !page.contains("in the game"));

    // So do the takes of other words, although the chosen one is silent.
    game.asset(
        "beep.toml",
        &format!("{}take = 1", text.replace("a beep", "a honk")),
    );
    setup.add_as(Kind::Sfx, &[asset]).unwrap();
    let said = setup.run(&FakeColab::new(&[]));
    assert!(
        said.contains("failed") && said.contains("take 1: "),
        "{said}"
    );
    let page = std::fs::read_to_string(game.output("listen.html")).unwrap();
    assert!(page.contains("a honk") && page.contains("src=\"beep/take-2-1.wav\""));
}

#[test]
fn music_comes_in_takes_that_play_without_an_end() {
    let game = Game::new("queue music");
    let setup = Setup {
        root: game.root.clone(),
    };
    let text = "description = \"beeps\"\nseconds = 10\nseed = 6\ntakes = 2\n";
    let asset = game.asset("theme.toml", text);
    let add = || setup.add_as(Kind::Music, std::slice::from_ref(&asset));
    assert!(add().unwrap_err().contains("needs `bpm` and `key`"));
    game.asset(
        "theme.toml",
        &format!("{text}bpm = 60\nkey = \"D minor\"\ntake = 2"),
    );
    add().unwrap();
    let colab = FakeColab::new(&[]);
    setup.run(&colab);
    assert_eq!(
        colab.asked(),
        ["start", "set up", "sound 6", "sound 7", "stop"]
    );
    let folder = game.output("theme");
    let read = |file: &str| std::fs::read(folder.join(file)).unwrap();
    assert_eq!(read("music.wav"), read("take-2-1.wav"));
    let clip = Clip::read(&folder.join("take-1-1.wav")).unwrap();
    assert!((8.5..=11.5).contains(&clip.seconds()), "{}", clip.seconds());
    assert!((clip.loudness() + 20.0).abs() < 0.1, "{}", clip.loudness());
    let record = painted::record(&folder);
    assert_eq!(record["model"], "ACE-Step 1.5 XL SFT");
    assert_eq!(record["request"]["key"], "D minor");
    assert_eq!(record["takes"][1]["chosen"], true);

    // Choosing the other one does not need the model of this PC.
    let asset = game.asset(
        "theme.toml",
        &format!("{text}bpm = 60\nkey = \"D minor\"\ntake = 1"),
    );
    let booth = Booth {
        project: &game.project(),
        tool: Err("ACE-Step is not installed".to_string()),
        gpu: &game.gpu(),
        stages: &Stages::new(&game.root.join("tools")),
    };
    let colab = colab_music::info(&Catalog::built_in()).unwrap();
    music(&booth, &colab, &[asset], &mut Vec::new()).unwrap();
    assert_eq!(read("music.wav"), read("take-1-1.wav"));
}
