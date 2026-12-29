//! The `character` command: joins the clips of a finished character, which `motion` made,
//! into the files that `import` makes a prefab of.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::figure::Bones;
use crate::glb::Glb;
use crate::mesh::Blender;
use crate::model::Work;
use crate::person::{Files, MakeHuman, PersonReport, CLIPS, PERSON, REVIEW};
use crate::project::{AssetFile, Project};

/// The `[character]` table of an asset file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharacterSettings {
    /// The GLB with the character and the clip in which they stand. Its path starts at the
    /// asset file.
    pub idle: PathBuf,
    /// The same for the walk.
    pub walk: PathBuf,
    /// The bones that are not found by themselves, as for `motion`.
    #[serde(default)]
    pub bones: BTreeMap<String, String>,
}

/// What to join.
#[derive(Clone, Debug, Serialize)]
pub struct CharacterJob {
    /// Where the results go: [`PERSON`] and [`REVIEW`].
    pub folder: PathBuf,
    /// What the names of the meshes, materials and textures start with.
    pub name: String,
    pub idle: PathBuf,
    pub walk: PathBuf,
    pub bones: Bones,
}

/// Joins the clips of a character.
pub trait JoinTool {
    /// The program that does it and its version, for the record.
    fn version(&self) -> &str;

    fn join(&self, job: &CharacterJob) -> Result<PersonReport, String>;
}

impl JoinTool for Blender {
    fn version(&self) -> &str {
        self.name()
    }

    fn join(&self, job: &CharacterJob) -> Result<PersonReport, String> {
        crate::motion::write_reader(&job.folder)?;
        self.run(&MakeHuman::SCRIPT, &job.folder, job)
    }
}

/// A character's `person-record.json`.
#[derive(Serialize)]
struct Record<'a> {
    asset: &'a str,
    description: &'a str,
    tool: &'a str,
    job: &'a CharacterJob,
    /// What is wrong with each of [`CLIPS`].
    faults: &'a [Vec<String>; 2],
    report: &'a PersonReport,
}

/// Joins the character of every asset file in `assets`. A fault is reported and does not
/// stop anything, since the clips are finished and somebody has looked at them.
pub fn character(
    project: &Project,
    tool: &dyn JoinTool,
    assets: &[PathBuf],
    out: &mut dyn Write,
) -> Result<(), String> {
    for path in assets {
        one(project, tool, path, out).map_err(|err| format!("{}: {err}", path.display()))?;
    }
    Ok(())
}

fn one(
    project: &Project,
    tool: &dyn JoinTool,
    path: &Path,
    out: &mut dyn Write,
) -> Result<(), String> {
    let (name, asset) = project.asset::<AssetFile>(path)?;
    let settings = asset
        .character
        .ok_or_else(|| "it needs a [character] table".to_string())?;
    let beside = |file: &Path| {
        let file = path.parent().unwrap_or(path).join(file);
        std::path::absolute(&file).unwrap_or(file)
    };
    let (idle, walk) = (beside(&settings.idle), beside(&settings.walk));
    let bones = std::fs::read(&idle)
        .map_err(|err| err.to_string())
        .and_then(|file| Bones::find(&Glb::read(&file)?, &settings.bones))
        .map_err(|err| format!("{}: {err}", idle.display()))?;
    let files = Files::new(&project.output(&name)?, &name);
    let work = Work::new()?;
    let job = CharacterJob {
        folder: work.0.clone(),
        name: files.leaf.clone(),
        idle,
        walk,
        bones,
    };
    let _ = writeln!(out, "{name}: joining the clips with {}", tool.version());
    let report = tool.join(&job)?;
    let faults = report.faults();
    let record = Record {
        asset: &name,
        description: &asset.description,
        tool: tool.version(),
        job: &job,
        faults: &faults,
        report: &report,
    };
    let record = serde_json::to_string_pretty(&record).expect("records serialize");
    std::fs::copy(work.0.join(PERSON), &files.glb)
        .and_then(|_| std::fs::copy(work.0.join(REVIEW), &files.review))
        .and_then(|_| std::fs::write(&files.record, record))
        .map_err(|err| format!("cannot write the character: {err}"))?;
    for (clip, faults) in CLIPS.iter().zip(&faults) {
        for fault in faults {
            let _ = writeln!(out, "  {clip}: {fault}");
        }
    }
    let _ = writeln!(
        out,
        "  walks at {:.2} m/s, {} triangles. Look at {}",
        report.walk.speed,
        report.parts.iter().map(|part| part.triangles).sum::<u32>(),
        files.review.display()
    );
    Ok(())
}
