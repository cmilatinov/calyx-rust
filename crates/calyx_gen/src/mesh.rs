//! Turning a generated 3D object into a prop: one closed low-poly mesh of the
//! right size with baked textures.

use std::path::{Path, PathBuf};
use std::process::Command;

use calyx_authoring::blender::{self, Script};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::pieces::{PiecesJob, PiecesReport};

/// What to make of a generated object.
#[derive(Clone, Debug, Serialize)]
pub struct PropJob {
    /// The generated object, a GLB.
    pub generated: PathBuf,
    /// Where the results go: [`PROP`] and [`REVIEW`].
    pub folder: PathBuf,
    /// The mesh is called `<name>_LOD0`, each simpler level `<name>_LOD<n>`,
    /// the material `<name>`, and its textures [`TEXTURES`] after `<name>_`.
    pub name: String,
    /// The longest side, in meters.
    pub size: f64,
    /// The most triangles of the detailed level. Each further one has half.
    pub triangles: u32,
    /// Width and height of each texture. When there is none, it follows from
    /// `texture_density`, or else is 1024.
    pub texture: Option<u32>,
    /// Texture pixels per meter.
    pub texture_density: Option<f32>,
    pub lods: u32,
    /// Only of a person, whose `generated` object is the body. Their GLB has a
    /// skeleton with the clips of [`CLIPS`].
    pub person: Option<PersonJob>,
}

/// The names of a person's clips.
pub const CLIPS: [&str; 2] = ["idle", "walk"];

/// The head of a person, which is an object of its own, and the photos that both
/// objects were made from. The colors come from them.
#[derive(Clone, Debug, Serialize)]
pub struct PersonJob {
    /// The generated head.
    pub head: PathBuf,
    /// The photo it was made from.
    pub head_photo: PathBuf,
    /// The photo the body was made from, with a plain head.
    pub body_photo: PathBuf,
    /// The photo of the whole person, with the head where it belongs.
    pub photo: PathBuf,
}

/// The prop in a job's folder.
pub const PROP: &str = "prop.glb";

/// A picture of it from the front, back, side and top, in that order. Below it a
/// person stands and walks.
pub const REVIEW: &str = "review.png";

/// In the order the GLB has them.
pub const TEXTURES: [&str; 3] = ["color", "roughness_metalness", "normal"];

/// How a person moves.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Motion {
    /// How far a foot moves over the floor while standing, in meters.
    pub slide: f64,
    /// How deep a foot goes into the floor while standing, in meters.
    pub sink: f64,
    /// The speed at which the feet do not slide while walking, in meters per
    /// second.
    pub walk_speed: f64,
}

/// The measurements that decide whether a prop is good.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Report {
    /// Width, height and depth in meters.
    pub size: [f64; 3],
    /// The triangles of every level, the detailed one first.
    pub triangles: Vec<u32>,
    /// Edges that do not join exactly two triangles, on all levels together.
    pub open_edges: u32,
    /// Share of the generated surface in parts apart from the largest one,
    /// which the prop leaves out.
    pub loose: f64,
    /// Share of the generated surface the prop does not follow.
    pub missing: f64,
    /// Share of the prop's surface where the generated object has none.
    pub made_up: f64,
    /// Share of the prop's surface that got no color.
    pub unpainted: f64,
    /// Texture pixels per meter, on average.
    #[serde(default)]
    pub texture_density: f64,
    /// Why a person could not get a skeleton.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unfit: Option<String>,
    /// Only of a person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion: Option<Motion>,
}

/// Works on meshes.
pub trait MeshTool {
    /// Its name and version, for the record.
    fn version(&self) -> &str;

    /// Makes the prop of `job`, or `None` when the generated object is empty.
    fn make(&self, job: &PropJob) -> Result<Option<Report>, String>;

    /// Makes the modular pieces of `job`.
    fn pieces(&self, job: &PiecesJob) -> Result<PiecesReport, String>;
}

impl Report {
    /// Why the prop is broken. Empty for a good one.
    pub fn faults(&self, job: &PropJob) -> Vec<String> {
        let percent = |share: f64| format!("{:.1}%", share * 100.0);
        let mut faults = Vec::new();
        if self.loose > 0.05 {
            faults.push(format!("{} of it is in loose parts", percent(self.loose)));
        }
        if self.missing > 0.02 {
            faults.push(format!(
                "{} of the generated surface is missing",
                percent(self.missing)
            ));
        }
        if self.made_up > 0.02 {
            faults.push(format!(
                "{} of its surface is not in the generated object",
                percent(self.made_up)
            ));
        }
        // The solid mesh of a person closes the gaps under the hem of a jacket, in the
        // collar and between the thighs, where the generated surface has nothing to bake.
        let unpainted = if job.person.is_some() { 0.03 } else { 0.01 };
        if self.unpainted > unpainted {
            faults.push(format!(
                "{} of its surface has no color",
                percent(self.unpainted)
            ));
        }
        if self.open_edges > 0 {
            faults.push(format!("it has {} open edges", self.open_edges));
        }
        faults.extend(self.unfit.clone());
        if let Some(motion) = &self.motion {
            if motion.slide > 0.02 {
                faults.push(format!("a foot slides {:.3} m standing", motion.slide));
            }
            if motion.sink > 0.01 {
                faults.push(format!("a foot sinks {:.3} m into the floor", motion.sink));
            }
        }
        let thinnest = self.size.into_iter().fold(f64::INFINITY, f64::min);
        if thinnest < 0.01 * job.size {
            faults.push("it is flat".to_string());
        }
        for (level, count) in self.triangles.iter().enumerate() {
            let budget = job.triangles >> level;
            if *count > budget {
                faults.push(format!(
                    "level {level} has {count} triangles, more than {budget}"
                ));
            }
        }
        faults
    }
}

/// `prop.py`, with `rig.py` for people, and `pieces.py` in Blender, on the CPU.
pub struct Blender {
    path: PathBuf,
    version: String,
}

impl Blender {
    const PROP: Script = Script {
        file_name: "prop.py",
        source: concat!(include_str!("rig.py"), include_str!("prop.py")),
        done: "finished prop",
    };
    const PIECES: Script = Script {
        file_name: "pieces.py",
        source: include_str!("pieces.py"),
        done: "finished pieces",
    };

    /// `chosen`, or the newest Blender installed.
    pub fn find(chosen: Option<PathBuf>) -> Result<Self, String> {
        let path = blender::find(chosen)?;
        let output = Command::new(&path)
            .arg("--version")
            .output()
            .map_err(|err| format!("cannot run Blender at {}: {err}", path.display()))?;
        let text = String::from_utf8_lossy(&output.stdout);
        Ok(Self {
            version: text.lines().next().unwrap_or("Blender").trim().to_string(),
            path,
        })
    }

    /// Runs `script` on `job` in `folder` and reads the report it writes there.
    fn run<R: DeserializeOwned>(
        &self,
        script: &Script,
        folder: &Path,
        job: &impl Serialize,
    ) -> Result<R, String> {
        let text = serde_json::to_string(job).expect("jobs serialize");
        blender::run(&self.path, folder, script, &text, 1)?;
        let path = folder.join("report.json");
        let report =
            std::fs::read(&path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        serde_json::from_slice(&report).map_err(|err| format!("{}: {err}", path.display()))
    }
}

impl MeshTool for Blender {
    fn version(&self) -> &str {
        &self.version
    }

    fn make(&self, job: &PropJob) -> Result<Option<Report>, String> {
        self.run(&Self::PROP, &job.folder, job)
    }

    fn pieces(&self, job: &PiecesJob) -> Result<PiecesReport, String> {
        self.run(&Self::PIECES, &job.folder, job)
    }
}
