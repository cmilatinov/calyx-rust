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
    /// Degrees to lean the object back.
    pub tilt: f64,
    /// The most triangles of the detailed level. Each further one has half.
    pub triangles: u32,
    /// Width and height of each texture. When there is none, it follows from
    /// `texture_density`, or else is 1024.
    pub texture: Option<u32>,
    /// Texture pixels per meter.
    pub texture_density: Option<f32>,
    pub lods: u32,
    /// The picture whose colors it gets.
    pub picture: Option<Picture>,
}

/// The image a generated object was made from.
#[derive(Clone, Debug, Serialize)]
pub struct Picture {
    pub image: PathBuf,
    /// White where the object is and black around it.
    pub outline: PathBuf,
}

/// The prop in a job's folder.
pub const PROP: &str = "prop.glb";

/// A picture of it from the front, back, side and top, in that order.
pub const REVIEW: &str = "review.png";

/// In the order the GLB has them.
pub const TEXTURES: [&str; 3] = ["color", "roughness_metalness", "normal"];

/// The measurements that decide whether a prop is good.
#[derive(Clone, Debug, Deserialize, Serialize)]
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
    /// How well the object covers the one in the picture, seen from the same side, up
    /// to 1. `None` when it did not get the picture's colors.
    #[serde(default)]
    pub picture_match: Option<f64>,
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
        if self.unpainted > 0.01 {
            faults.push(format!(
                "{} of its surface has no color",
                percent(self.unpainted)
            ));
        }
        if self.open_edges > 0 {
            faults.push(format!("it has {} open edges", self.open_edges));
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

/// The Python scripts beside this file in Blender, on the CPU.
pub struct Blender {
    path: PathBuf,
    version: String,
}

impl Blender {
    const PROP: Script = Script {
        file_name: "prop.py",
        source: concat!(
            include_str!("meshes.py"),
            include_str!("picture_colors.py"),
            include_str!("prop.py")
        ),
        done: "finished prop",
    };
    const PIECES: Script = Script {
        file_name: "pieces.py",
        source: include_str!("pieces.py"),
        done: "finished pieces",
    };
    pub(crate) const MEASURE: Script = Script {
        file_name: "measure.py",
        source: concat!(include_str!("meshes.py"), include_str!("measure.py")),
        done: "finished measure",
    };
    pub(crate) const BUILD: Script = Script {
        file_name: "build.py",
        source: concat!(
            include_str!("meshes.py"),
            include_str!("shapes.py"),
            include_str!("build.py")
        ),
        done: "finished build",
    };
    pub(crate) const CLIP: Script = Script {
        file_name: "clip.py",
        source: include_str!("clip.py"),
        done: "finished clip",
    };

    /// `chosen`, or the newest Blender installed or in the Calyx Tools folder `tools`.
    pub fn find(chosen: Option<PathBuf>, tools: &Path) -> Result<Self, String> {
        let path = blender::find(chosen, tools)?;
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

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Its name and version.
    pub fn name(&self) -> &str {
        &self.version
    }

    /// Runs `script` on `job` in `folder` and reads the report it writes there.
    pub(crate) fn run<R: DeserializeOwned>(
        &self,
        script: &Script,
        folder: &Path,
        job: &impl Serialize,
    ) -> Result<R, String> {
        let text = serde_json::to_string(job).expect("jobs serialize");
        blender::run(&self.path, folder, script, &text, 1)?;
        read_report(folder)
    }
}

/// Reads the report that a script wrote to `folder`.
pub(crate) fn read_report<R: DeserializeOwned>(folder: &Path) -> Result<R, String> {
    let path = folder.join("report.json");
    let report =
        std::fs::read(&path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    serde_json::from_slice(&report).map_err(|err| format!("{}: {err}", path.display()))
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
