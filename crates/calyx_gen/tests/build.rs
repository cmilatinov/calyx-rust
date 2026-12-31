//! `measure` and `build` with fake tools, and their scripts in the real Blender.

#[path = "support/meshes.rs"]
mod meshes;
#[path = "support/painted.rs"]
mod painted;

use std::cell::RefCell;
use std::path::Path;

use calyx_authoring::tools;
use calyx_gen::build::{build, BuildJob, Builder, Built};
use calyx_gen::import::import;
use calyx_gen::measure::{measure, MeasureJob, Measured, Subject, Surveyor};
use calyx_gen::mesh::{Blender, PROP, REVIEW};
use meshes::{assert_unmirrored, contents, triangles};
use painted::Game;
use serde_json::Value;

const LAMP: &str = "description = \"oil lamp\"\n[model]\nsize = 1.0\ntriangles = 400\n\
                    texture = 256\nlods = 2\n";

/// Reports `built`, and remembers the jobs.
struct FakeBuilder {
    built: Built,
    jobs: RefCell<Vec<BuildJob>>,
}

impl FakeBuilder {
    fn new() -> Self {
        Self {
            built: Built {
                size: [0.5, 1.0, 0.25],
                triangles: vec![400, 200],
                hidden: 0,
                open: Vec::new(),
                inside_out: Vec::new(),
                texture_density: 512.0,
            },
            jobs: RefCell::default(),
        }
    }
}

impl Builder for FakeBuilder {
    fn version(&self) -> &str {
        "Builder 1"
    }

    fn build(&self, job: &BuildJob) -> Result<Built, String> {
        std::fs::write(job.folder.join(PROP), "prop").unwrap();
        std::fs::write(job.folder.join(REVIEW), "views").unwrap();
        self.jobs.borrow_mut().push(job.clone());
        Ok(self.built.clone())
    }
}

fn upright(object: &Path) -> Subject {
    Subject {
        object: object.to_path_buf(),
        tilt: 0.0,
    }
}

/// Writes one picture and the measured object.
struct FakeSurveyor;

impl Surveyor for FakeSurveyor {
    fn measure(&self, job: &MeasureJob) -> Result<Option<Measured>, String> {
        assert_eq!((job.size, job.turn), (1.0, 90.0));
        std::fs::create_dir_all(&job.folder).unwrap();
        std::fs::copy(&job.object, job.folder.join("rough.glb")).unwrap();
        Ok(Some(Measured {
            size: [0.5, 1.0, 0.25],
        }))
    }
}

fn run(game: &Game, builder: &dyn Builder, asset: &Path) -> (Result<(), String>, String) {
    let mut out = Vec::new();
    let done = build(&game.project(), builder, &[asset.to_path_buf()], &mut out);
    (done, String::from_utf8(out).unwrap())
}

#[test]
fn a_built_prop_can_be_imported() {
    let game = Game::new("build");
    let lamp = game.asset("lamp.toml", LAMP);
    game.asset("lamp.py", "box((0, 1), (0, 1), (0, 1), '#ffffff')");
    let builder = FakeBuilder::new();
    run(&game, &builder, &lamp).0.unwrap();

    let job = builder.jobs.take().remove(0);
    assert_eq!((job.name.as_str(), job.size), ("lamp", 1.0));
    assert_eq!((job.triangles, job.lods), (400, 2));
    assert!(job.rough.is_none());
    let record = std::fs::read(game.output("lamp").join("model-record.json")).unwrap();
    let record: Value = serde_json::from_slice(&record).unwrap();
    assert_eq!(record["mesh_tool"], "Builder 1");
    assert_eq!(record["script_sha256"].as_str().unwrap().len(), 64);

    import(&game.project(), &[lamp], &mut Vec::new()).unwrap();
}

#[test]
fn a_script_gets_the_object_that_was_measured() {
    let game = Game::new("measured");
    let lamp = game.asset("lamp.toml", LAMP);
    game.asset("lamp.py", "rough()");
    let object = game.asset("generated.glb", "object");
    let mut out = Vec::new();
    let project = game.project();
    measure(
        &project,
        &FakeSurveyor,
        &lamp,
        &upright(&object),
        90.0,
        &mut out,
    )
    .unwrap();
    let out = String::from_utf8(out).unwrap();
    assert!(
        out.contains("0.50 m wide, 1.00 m high, 0.25 m deep"),
        "{out}"
    );

    let builder = FakeBuilder::new();
    run(&game, &builder, &lamp).0.unwrap();
    let rough = builder.jobs.take().remove(0).rough.unwrap();
    assert_eq!(std::fs::read_to_string(rough).unwrap(), "object");
}

#[test]
fn the_pictures_are_beside_the_developers_own_image() {
    let game = Game::new("own image");
    let lamp = game.asset(
        "lamp.toml",
        &format!("image = \"own.png\"\n{LAMP}concept = 2\n"),
    );
    let object = game.asset("generated.glb", "object");
    let output = game.output("lamp");
    std::fs::create_dir_all(&output).unwrap();
    std::fs::write(output.join("concept-1.png"), "own").unwrap();
    let project = game.project();
    let run = || {
        measure(
            &project,
            &FakeSurveyor,
            &lamp,
            &upright(&object),
            90.0,
            &mut Vec::new(),
        )
    };
    run().unwrap();
    let beside = output.join("measure/concept.png");
    assert_eq!(std::fs::read_to_string(&beside).unwrap(), "own");

    std::fs::remove_file(output.join("concept-1.png")).unwrap();
    run().unwrap();
    assert!(!beside.exists(), "an old picture is left");
}

#[test]
fn a_faulty_prop_is_only_shown() {
    let game = Game::new("faulty");
    let lamp = game.asset("lamp.toml", LAMP);
    game.asset("lamp.py", "");
    let mut builder = FakeBuilder::new();
    builder.built.open = vec!["line 3".into()];
    builder.built.inside_out = vec!["line 7".into()];
    builder.built.size = [0.5, 1.2, 0.25];
    builder.built.triangles = vec![400, 201];
    let (done, said) = run(&game, &builder, &lamp);
    assert_eq!(done.unwrap_err(), "correct the script of lamp");
    for fault in [
        "the part of line 3 has a hole",
        "the part of line 7 is inside out",
        "its longest side is 1.20 m, not 1 m",
        "level 1 has 201 triangles, more than 200",
    ] {
        assert!(said.contains(fault), "{said}");
    }
    assert!(game.output("lamp").join("lamp_review.png").is_file());
    assert!(!game.output("lamp").join("lamp_mesh.glb").exists());
}

#[test]
fn an_asset_without_a_script_is_an_error() {
    let game = Game::new("no script");
    let lamp = game.asset("lamp.toml", LAMP);
    let error = run(&game, &FakeBuilder::new(), &lamp).0.unwrap_err();
    assert!(error.contains("lamp has no script"), "{error}");
}

/// Run with `cargo test -p calyx_gen --test build -- --ignored`.
#[test]
#[ignore = "needs an installed Blender"]
fn blender_builds_measures_and_repairs() {
    let game = Game::new("blender build");
    let blender = Blender::find(None, &tools::default_folder()).unwrap();
    // The vibe gives the size of the texture, which is not the 1024 of a first guess.
    let vibe = include_str!("support/vibe.toml");
    let vibe = vibe.replace("texture_density = 512", "texture_density = 200");
    game.asset("vibe.toml", &vibe);
    let lamp = game.asset(
        "lamp.toml",
        &LAMP
            .replace("triangles = 400", "triangles = 1000")
            .replace("texture = 256\n", ""),
    );
    // A bevel stays inside its box. The small box is on the object's left, near its
    // front, and the last box is hidden in the first one.
    game.asset(
        "lamp.py",
        "box((-0.3, 0.3), (-0.2, 0.2), (0, 0.7), '#308040', 0.03)\n\
         box((0.1, 0.3), (-0.2, 0), (0.7, 1.0), '#c02020')\n\
         box((-0.1, 0.1), (-0.1, 0.1), (0.2, 0.4), '#ffffff')\n\
         for i in range(5):\n\
         \x20   for j in range(5):\n\
         \x20       x, y = i * 0.07 - 0.26, j * 0.07 - 0.16\n\
         \x20       box((x, x + 0.04), (y, y + 0.04), (0.7, 0.76), '#c02020')\n",
    );
    let (done, said) = run(&game, &blender, &lamp);
    done.unwrap_or_else(|err| panic!("{err}: {said}"));
    let output = game.output("lamp");
    let record = std::fs::read(output.join("model-record.json")).unwrap();
    let record: Value = serde_json::from_slice(&record).unwrap();
    let report: Built = serde_json::from_value(record["report"].clone()).unwrap();
    for (found, wanted) in report.size.into_iter().zip([0.6, 1.0, 0.4]) {
        assert!((found - wanted).abs() < 0.01, "{:?}", report.size);
    }
    assert!(report.hidden >= 12, "{}", report.hidden);

    let mesh = output.join("lamp_mesh.glb");
    let glb = std::fs::read(&mesh).unwrap();
    let (gltf, bin) = contents(&glb);
    let color = gltf["images"].as_array().unwrap().iter();
    let color = color.clone().find(|i| i["name"] == "lamp_color").unwrap();
    let view = &gltf["bufferViews"][color["bufferView"].as_u64().unwrap() as usize];
    let start = view["byteOffset"].as_u64().unwrap_or(0) as usize;
    let png = &bin[start..start + view["byteLength"].as_u64().unwrap() as usize];
    let color = image::load_from_memory(png).unwrap().to_rgb8();
    assert!(color.width() < 1024, "{}", color.width());
    // Mirrored on X for Calyx, as `model` does.
    for (name, triangles) in triangles(&gltf, bin) {
        assert_unmirrored(&name, &triangles);
        // Everything on the green box is red.
        for corners in &triangles {
            let height = corners.iter().map(|corner| corner.at[1]).sum::<f64>() / 3.0;
            // Where the boxes touch, both have a face.
            if (height - 0.7).abs() < 0.01 {
                continue;
            }
            let middle =
                |of: &dyn Fn(&meshes::Corner) -> f64| corners.iter().map(of).sum::<f64>() / 3.0;
            let pixel = |at: f64| (at * f64::from(color.width())) as u32;
            let [x, y] = [0, 1].map(|axis| pixel(middle(&|corner| corner.texture[axis])));
            let [red, green, _] = color[(x, y)].0;
            assert_eq!(red > green, height > 0.7, "{name}: the paint at {height} m");
        }
        for corner in triangles.iter().flatten().filter(|c| c.at[1] > 0.9) {
            let [x, _, z] = corner.at;
            assert!(x < 0.0 && z > -0.01, "the box of {name} is at {x}, {z}");
        }
    }

    let mut out = Vec::new();
    measure(
        &game.project(),
        &blender,
        &lamp,
        &upright(&mesh),
        0.0,
        &mut out,
    )
    .unwrap();
    for picture in ["front", "back", "left", "right", "top", "cut_side"] {
        let picture = output.join(format!("measure/{picture}.png"));
        assert!(picture.is_file(), "{}", picture.display());
    }

    // The upper box goes to the other side.
    game.asset(
        "lamp.py",
        "body = rough()\n\
         split(body, (0, 0, 0.8), (0, 0, 1))\n\
         top = piece(body, lambda x, y, z: z > 0.8)\n\
         remove(body, lambda x, y, z: z > 0.8)\n\
         flip(top)\n",
    );
    let (done, said) = run(&game, &blender, &lamp);
    done.unwrap_or_else(|err| panic!("{err}: {said}"));
}

/// Run with `cargo test -p calyx_gen --test build -- --ignored`.
#[test]
#[ignore = "needs an installed Blender"]
fn blender_names_the_line_of_a_part_with_a_hole() {
    let game = Game::new("blender hole");
    let lamp = game.asset("lamp.toml", LAMP);
    game.asset(
        "lamp.py",
        "box((-0.3, 0.3), (-0.2, 0.2), (0, 1), '#308040')\n\
         part = box((0.5, 0.6), (-0.2, 0.2), (0, 1), '#308040')\n\
         remove(part, lambda x, y, z: z > 0.99)\n",
    );
    let (done, said) = run(
        &game,
        &Blender::find(None, &tools::default_folder()).unwrap(),
        &lamp,
    );
    assert!(done.is_err());
    assert!(
        said.contains("the part of line 2 (4 edges) has a hole"),
        "{said}"
    );
}
