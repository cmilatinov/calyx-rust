//! `photo` with a fake `calyx_ctl`: the scene it makes, and that it closes its
//! own editor and no other.

#[path = "support/painted.rs"]
mod painted;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use calyx_gen::editor::Ctl;
use calyx_gen::photo::photo;
use calyx_gen::texture::texture;
use painted::Game;
use serde_json::{json, Value};

const PORT: u64 = 4000;
const PID: u64 = 77;

/// What `launch` prints and the editor writes.
fn started() -> Value {
    json!({ "port": PORT, "pid": PID })
}

/// Starts editors that are only a flag.
struct FakeCtl<'a> {
    game: &'a Game,
    calls: RefCell<Vec<String>>,
    /// Whether the editor with [`PORT`] runs.
    running: Cell<bool>,
    /// Whether an editor of somebody else runs.
    other: Cell<bool>,
    /// The command that fails.
    broken: &'a str,
    killed: Cell<bool>,
}

impl<'a> FakeCtl<'a> {
    fn new(game: &'a Game, broken: &'a str) -> Self {
        Self {
            game,
            calls: RefCell::default(),
            running: Cell::new(false),
            other: Cell::new(false),
            broken,
            killed: Cell::new(false),
        }
    }

    fn photo(&self, asset: &PathBuf) -> Result<(), String> {
        let (project, gpu) = (self.game.project(), self.game.gpu());
        photo(&project, self, &gpu, &[asset.clone()], &mut Vec::new())
    }

    fn write(&self, file: &str) {
        let folder = self.game.project().folder().join(".calyx");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(file), started().to_string()).unwrap();
    }
}

impl Ctl for FakeCtl<'_> {
    fn run(&self, arguments: &[&str]) -> Result<Value, String> {
        assert!(
            std::fs::File::options()
                .write(true)
                .open(self.game.gpu().lock_file)
                .is_err()
                || cfg!(not(windows)),
            "no GPU job may run beside the editor"
        );
        let call = arguments.join(" ");
        self.calls.borrow_mut().push(call.clone());
        if call.contains(self.broken) && !self.broken.is_empty() {
            return Err(format!("{} failed", self.broken));
        }
        if call == "ping" {
            let open = self.running.get() || self.other.get();
            return open.then(|| json!({})).ok_or("nobody answers".into());
        }
        if call == "launch --release" {
            self.write("remote-headless.json");
            self.running.set(true);
            return Ok(started());
        }
        let own = call
            .strip_prefix("--port 4000 ")
            .expect("it names its own editor");
        assert!(self.running.get());
        if own == "shutdown" {
            self.running.set(false);
        }
        Ok(json!({ "assemblies_loaded": true }))
    }

    fn is_running(&self, pid: u64) -> bool {
        assert_eq!(pid, PID);
        self.running.get()
    }

    fn kill(&self, pid: u64) {
        assert_eq!(pid, PID);
        self.killed.set(true);
        self.running.set(false);
    }
}

/// A game with a finished wall texture.
fn game(name: &str) -> (Game, PathBuf) {
    let game = Game::new(name);
    let wall = game.asset("wall.toml", "description = \"wall\"\nmaterial = \"stone\"");
    game.run(texture, &[wall.clone()], &|_, _| [128; 3])
        .unwrap();
    (game, wall)
}

#[test]
fn a_new_asset_stands_beside_the_approved_ones() {
    let (game, _) = game("photo");
    let vibe = include_str!("support/vibe.toml");
    game.asset(
        "vibe.toml",
        &format!("{vibe}\napproved = [\"wall\", \"crate\"]"),
    );
    for (name, size) in [("crate", 1.0), ("mug", 0.1)] {
        let folder = game.output(name);
        std::fs::create_dir_all(&folder).unwrap();
        let record = json!({ "report": {
            "size": [size, size, size], "triangles": [12], "open_edges": 0, "loose": 0.0,
            "missing": 0.0, "made_up": 0.0, "unpainted": 0.0,
        }});
        std::fs::write(folder.join("model-record.json"), record.to_string()).unwrap();
        std::fs::write(folder.join(format!("{name}_mesh.meta")), "").unwrap();
    }
    let mug = game.asset("mug.toml", "description = \"mug\"");
    let ctl = FakeCtl::new(&game, "");
    ctl.photo(&mug).unwrap();
    assert!(!ctl.running.get() && !ctl.killed.get());

    let text = std::fs::read(game.output("photo/lookdev.cxscene")).unwrap();
    let scene: Value = serde_json::from_slice(&text).unwrap();
    let place = |name: &str| -> Vec<f64> {
        let objects = scene["components"].as_object().unwrap();
        let has_name = |object: &&Value| {
            let mut components = object.as_object().unwrap().values();
            components.any(|component| component["name"] == name)
        };
        let object = objects.values().find(has_name).unwrap();
        let mut components = object.as_object().unwrap().values();
        let transform = components.find(|component| component["transform"].is_object());
        serde_json::from_value(transform.unwrap()["transform"]["position"].clone()).unwrap()
    };
    let [mug, crate_, wall] = ["Asset mug", "Asset crate", "Asset wall"].map(place);
    assert!(mug[0] + 0.05 < wall[0] - 1.0, "beside the approved ones");
    assert!((crate_[0] - wall[0]).abs() < 1e-6);
    assert_eq!(wall[1], 1.0, "a board of 2 m stands on the floor");
    assert!(wall[2] < -1.0, "behind the crate");
    assert!(place("Camera")[2] > 2.0);

    let calls = ctl.calls.borrow();
    let shots: Vec<_> = calls
        .iter()
        .filter(|call| call.contains("screenshot"))
        .collect();
    assert_eq!(shots.len(), 2);
    // Neither is called like the scene, whose `.meta` file it would share.
    assert!(shots[0].ends_with("photo.png") && shots[1].ends_with("new.png"));
}

#[test]
fn its_editor_is_closed_after_a_failure() {
    let (game, wall) = game("photo failure");
    for step in ["info", "scene load", "transform", "screenshot"] {
        let ctl = FakeCtl::new(&game, step);
        let err = ctl.photo(&wall).unwrap_err();
        assert!(err.contains(step), "{err}");
        assert!(!ctl.running.get(), "after {step} failed");
        assert_eq!(ctl.calls.borrow().last().unwrap(), "--port 4000 shutdown");
    }
    // The next job can use the GPU.
    game.gpu().reserve(0, &mut Vec::new()).unwrap();
}

#[test]
fn an_editor_of_somebody_else_is_left_alone() {
    let (game, wall) = game("photo other");
    let ctl = FakeCtl::new(&game, "");
    ctl.other.set(true);
    ctl.write("remote-headless.json");
    let err = ctl.photo(&wall).unwrap_err();
    assert!(err.contains("did not start"), "{err}");
    assert_eq!(*ctl.calls.borrow(), ["ping"]);
    assert!(!ctl.killed.get());
}

#[test]
fn an_editor_that_a_killed_run_left_open_is_closed() {
    let (game, wall) = game("photo left");
    let ctl = FakeCtl::new(&game, "");
    ctl.running.set(true);
    ctl.write("remote-headless.json");
    ctl.write("calyx_gen-editor.json");
    ctl.photo(&wall).unwrap();
    let calls = ctl.calls.borrow();
    assert_eq!(
        calls[..3],
        ["ping", "--port 4000 shutdown", "launch --release"]
    );
}
