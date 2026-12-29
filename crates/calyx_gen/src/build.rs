//! The `build` command: makes a prop with the Blender script beside its asset
//! file, which models it from shapes or repairs a generated object.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::hash;
use crate::mesh::{Blender, PROP, REVIEW};
use crate::model::{Files, Work};
use crate::project::{AssetFile, Project};
use crate::vibe::Vibe;

/// How far the longest side may be from the one in the asset file, as a share.
const SIZE_ERROR: f64 = 0.05;

/// What to build.
#[derive(Clone, Debug, Serialize)]
pub struct BuildJob {
    /// The asset's Python script.
    pub script: PathBuf,
    /// The object that `measure` was run on.
    pub rough: Option<PathBuf>,
    /// Where the results go: [`PROP`] and [`REVIEW`].
    pub folder: PathBuf,
    /// Names the meshes, the material and the textures, as in a
    /// [`PropJob`](crate::mesh::PropJob).
    pub name: String,
    /// The longest side, in meters.
    pub size: f64,
    /// The most triangles of the detailed level. Each further one has half.
    pub triangles: u32,
    pub texture: Option<u32>,
    pub texture_density: Option<f32>,
    pub lods: u32,
}

/// What came out.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Built {
    /// Width, height and depth in meters.
    pub size: [f64; 3],
    /// The triangles of every level, the detailed one first.
    pub triangles: Vec<u32>,
    /// The triangles that were taken away because no one can see them.
    pub hidden: u32,
    /// The script's lines that made a part with a hole.
    pub open: Vec<String>,
    /// The script's lines that made a part whose inside shows.
    pub inside_out: Vec<String>,
    /// Texture pixels per meter, on average.
    pub texture_density: f64,
}

impl Built {
    /// What is wrong with it. Empty for a good one.
    pub fn faults(&self, job: &BuildJob) -> Vec<String> {
        let mut faults = Vec::new();
        for (parts, what) in [
            (&self.open, "has a hole"),
            (&self.inside_out, "is inside out"),
        ] {
            faults.extend(
                parts
                    .iter()
                    .map(|line| format!("the part of {line} {what}")),
            );
        }
        let longest = self.size.into_iter().fold(0.0, f64::max);
        if (longest - job.size).abs() > SIZE_ERROR * job.size {
            faults.push(format!(
                "its longest side is {longest:.2} m, not {} m",
                job.size
            ));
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

/// Runs an asset's script.
pub trait Builder {
    /// Its name and version, for the record.
    fn version(&self) -> &str;

    fn build(&self, job: &BuildJob) -> Result<Built, String>;
}

impl Builder for Blender {
    fn version(&self) -> &str {
        self.name()
    }

    fn build(&self, job: &BuildJob) -> Result<Built, String> {
        self.run(&Self::BUILD, &job.folder, job)
    }
}

/// A prop's `model-record.json`: where it came from and what it is.
#[derive(Serialize)]
struct Record<'a> {
    asset: &'a str,
    mesh_tool: &'a str,
    script_sha256: String,
    /// The generated object it was measured on.
    rough_sha256: Option<String>,
    report: &'a Built,
    /// The `record.json` of the asset's concept images.
    concept: Option<Value>,
}

/// Builds the prop of every asset file in `assets`. A faulty one is not
/// written, but its picture is, and it does not stop the others.
pub fn build(
    project: &Project,
    builder: &dyn Builder,
    assets: &[PathBuf],
    out: &mut dyn Write,
) -> Result<(), String> {
    let density = Vibe::of(project)?.map(|vibe| vibe.texture_density);
    let jobs = assets
        .iter()
        .map(|path| job(project, path, density))
        .collect::<Result<Vec<_>, String>>()?;
    let mut faulty = Vec::new();
    for (name, job) in &jobs {
        let _ = writeln!(out, "{name}: building it with {}", builder.version());
        if !prop(project, builder, name, job, out)? {
            faulty.push(name.as_str());
        }
    }
    if faulty.is_empty() {
        Ok(())
    } else {
        Err(format!("correct the script of {}", faulty.join(", ")))
    }
}

/// The name and the job of the asset file at `path`, without a folder yet.
fn job(project: &Project, path: &Path, density: Option<f32>) -> Result<(String, BuildJob), String> {
    let (name, asset) = project.asset::<AssetFile>(path)?;
    let settings = asset.model_settings(path)?;
    let script = path.with_extension("py");
    let script = std::path::absolute(&script)
        .ok()
        .filter(|path| path.is_file())
        .ok_or_else(|| format!("{name} has no script; write {}", script.display()))?;
    let output = project.output(&name)?;
    let rough = crate::measure::rough(&output).and_then(|path| std::path::absolute(path).ok());
    Ok((
        name.clone(),
        BuildJob {
            script,
            rough,
            folder: PathBuf::new(),
            name: Files::new(&output, &name).leaf,
            size: settings.size,
            triangles: settings.triangles,
            texture: settings.texture,
            texture_density: density,
            lods: settings.lods.get(),
        },
    ))
}

/// Builds one prop. False when it has faults.
fn prop(
    project: &Project,
    builder: &dyn Builder,
    name: &str,
    job: &BuildJob,
    out: &mut dyn Write,
) -> Result<bool, String> {
    let output = project.output(name)?;
    let files = Files::new(&output, name);
    let work = Work::new()?;
    let job = BuildJob {
        folder: work.0.clone(),
        ..job.clone()
    };
    let built = builder.build(&job)?;
    let failed = |err| format!("cannot write the prop {name}: {err}");
    std::fs::copy(work.0.join(REVIEW), &files.review).map_err(failed)?;
    let look = files.review.display();
    let faults = built.faults(&job);
    if !faults.is_empty() {
        let _ = writeln!(out, "  rejected: {}. Look at {look}", faults.join(", "));
        return Ok(false);
    }
    let record = Record {
        asset: name,
        mesh_tool: builder.version(),
        script_sha256: hash::of_file(&job.script)?,
        rough_sha256: job.rough.as_deref().map(hash::of_file).transpose()?,
        report: &built,
        concept: std::fs::read(output.join("record.json"))
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok()),
    };
    let record = serde_json::to_string_pretty(&record).expect("records serialize");
    std::fs::copy(work.0.join(PROP), &files.glb)
        .and_then(|_| std::fs::write(&files.record, record))
        .map_err(failed)?;
    let [width, height, depth] = built.size;
    let _ = writeln!(
        out,
        "  {width:.2} x {height:.2} x {depth:.2} m, {:?} triangles. Look at {look}",
        built.triangles
    );
    Ok(true)
}
