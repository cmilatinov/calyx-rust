//! The `person` command: a person from a few words and numbers, who stands and
//! walks.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use calyx_authoring::blender::{self, Script};
use serde::{Deserialize, Deserializer, Serialize};

use crate::catalog::Catalog;
use crate::gpu::{self, POLL};
use crate::image::ToolInfo;
use crate::mesh::Blender;
use crate::model::Work;
use crate::motion::{MotionRequest, MotionTool, MOTION};
use crate::project::{AssetFile, Project};
use crate::stage::Stages;
use crate::vibe::Hex;

/// The person in a job's folder.
pub const PERSON: &str = "person.glb";

/// Pictures of them standing, of their face, and of their walk.
pub const REVIEW: &str = "review.png";

/// The clips, in the order the animation graph has them.
pub const CLIPS: [&str; 2] = ["idle", "walk"];

/// The frames to generate for each clip, of which the person gets the part that repeats
/// best.
const FRAMES: [u32; 2] = [240, 150];

/// How many seeds to try for a clip before giving up.
const SEEDS: u32 = 3;

/// The `[person]` table of an asset file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersonSettings {
    /// From the soles of the shoes to the top of the hair, in meters.
    pub height: f64,
    pub gender: Gender,
    /// In years, from 18 to 90.
    pub age: u32,
    pub ethnicity: Ethnicity,
    /// From 0, thin, to 1, fat.
    #[serde(default = "half")]
    pub weight: f64,
    /// From 0, weak, to 1, strong.
    #[serde(default = "half")]
    pub muscle: f64,
    /// The name of one of MakeHuman's skins, else the one for the age.
    pub skin: Option<String>,
    /// The name of one of MakeHuman's hair styles. Bald without.
    pub hair: Option<String>,
    /// Dyes the hair and the eyebrows.
    #[serde(default, deserialize_with = "color")]
    pub hair_color: Option<[f64; 3]>,
    /// What they wear, the lower piece first.
    pub clothes: Vec<Garment>,
    /// The longest side of a texture, in pixels.
    #[serde(default = "large")]
    pub texture: u32,
    /// How they stand, as a sentence.
    #[serde(default = "stands")]
    pub idle: String,
    /// How they walk, as a sentence.
    #[serde(default = "walks")]
    pub walk: String,
    /// The seed of both clips. A clip that is no good is made again with the next.
    #[serde(default = "crate::sfx::first_seed")]
    pub seed: u32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Gender {
    Man,
    Woman,
}

/// Which of MakeHuman's shapes and skins they have.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Ethnicity {
    African,
    Asian,
    Caucasian,
}

/// One piece of clothing.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Garment {
    /// Its name in MakeHuman's clothes.
    pub wear: String,
    /// Dyes it. Without, it keeps its own colors.
    #[serde(default, deserialize_with = "color")]
    pub color: Option<[f64; 3]>,
    /// The piece whose edge it covers.
    pub over: Option<String>,
}

fn half() -> f64 {
    0.5
}

fn large() -> u32 {
    2048
}

fn stands() -> String {
    "A person stands upright and still with their arms at their sides.".to_string()
}

fn walks() -> String {
    "A person walks forward at a normal relaxed pace.".to_string()
}

/// Reads a color such as `#8a9ba8`.
fn color<'de, D: Deserializer<'de>>(value: D) -> Result<Option<[f64; 3]>, D::Error> {
    let Hex(parts) = Hex::read(&String::deserialize(value)?).map_err(serde::de::Error::custom)?;
    Ok(Some(parts.map(|part| f64::from(part) / 255.0)))
}

impl PersonSettings {
    /// Whether the values make sense.
    fn check(&self) -> Result<(), String> {
        if !(1.4..=2.1).contains(&self.height) {
            return Err("height has to be from 1.4 to 2.1 meters".to_string());
        }
        if !(18..=90).contains(&self.age) {
            return Err("age has to be from 18 to 90".to_string());
        }
        if [self.weight, self.muscle]
            .iter()
            .any(|share| !(0.0..=1.0).contains(share))
        {
            return Err("weight and muscle have to be from 0 to 1".to_string());
        }
        if !(self.texture.is_power_of_two() && (256..=4096).contains(&self.texture)) {
            return Err("texture has to be 256, 512, 1024, 2048 or 4096".to_string());
        }
        if [&self.idle, &self.walk]
            .iter()
            .any(|text| text.trim().is_empty())
        {
            return Err("idle and walk have to say something".to_string());
        }
        if self.clothes.is_empty() {
            return Err("clothes has to name something to wear".to_string());
        }
        let mut worn = BTreeSet::new();
        for garment in &self.clothes {
            if let Some(below) = garment.over.as_ref().filter(|below| !worn.contains(below)) {
                return Err(format!(
                    "{} is over {below}, which has to come before it",
                    garment.wear
                ));
            }
            if !worn.insert(&garment.wear) {
                return Err(format!("{} is worn twice", garment.wear));
            }
        }
        Ok(())
    }

    /// The name of their skin.
    fn skin(&self) -> String {
        self.skin.clone().unwrap_or_else(|| {
            let age = match self.age {
                ..35 => "young",
                35..60 => "middleage",
                60.. => "old",
            };
            let kind = match self.ethnicity {
                Ethnicity::African => "african",
                Ethnicity::Asian => "asian",
                Ethnicity::Caucasian => "caucasian",
            };
            let sex = match self.gender {
                Gender::Man => "male",
                Gender::Woman => "female",
            };
            format!("{age}_{kind}_{sex}")
        })
    }
}

/// What to make of a person.
#[derive(Clone, Debug, Serialize)]
pub struct PersonJob {
    /// Where the results go: [`PERSON`] and [`REVIEW`].
    pub folder: PathBuf,
    /// The mesh of a part is called `<name>_<part>_mesh`, its material `<name>_<part>`,
    /// and its textures are named after that.
    pub name: String,
    pub height: f64,
    pub gender: Gender,
    pub age: u32,
    pub ethnicity: Ethnicity,
    pub weight: f64,
    pub muscle: f64,
    pub skin: String,
    pub hair: Option<String>,
    pub hair_color: Option<[f64; 3]>,
    pub clothes: Vec<Garment>,
    pub texture: u32,
    /// The folder of the motion each clip is cut from.
    pub idle: PathBuf,
    pub walk: PathBuf,
}

/// What to know about a finished person.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PersonReport {
    /// Width, height and depth in meters, with the arms as they are in the model.
    pub size: [f64; 3],
    pub parts: Vec<Part>,
    pub idle: Clip,
    pub walk: Clip,
}

/// The body, the hair or a piece of clothing. Each has a mesh and a material.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Part {
    pub name: String,
    pub triangles: u32,
    pub textures: Vec<String>,
}

/// The measurements that decide whether a clip is good.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Clip {
    pub seconds: f64,
    /// How fast the game has to move the person, in meters per second.
    pub speed: f64,
    /// How fast the feet of the generated motion move while they are on the floor.
    pub slip: f64,
    /// How far the feet move, in meters. Those of a walk move all the time.
    pub slide: f64,
    /// How deep the feet are in the floor, in meters.
    pub sink: f64,
    /// How far the chest bends, in degrees.
    pub lean: f64,
}

impl PersonReport {
    fn clips(&self) -> [&Clip; 2] {
        [&self.idle, &self.walk]
    }

    /// Why each of [`CLIPS`] is no good. Empty for a good one.
    pub fn faults(&self) -> [Vec<String>; 2] {
        let mut faults = self.clips().map(|clip| {
            let mut faults = Vec::new();
            if clip.slip > 0.15 {
                faults.push(format!("the feet slip at {:.2} m/s", clip.slip));
            }
            if clip.sink > 0.03 {
                faults.push(format!("a foot is {:.3} m in the floor", clip.sink));
            }
            faults
        });
        if self.idle.slide > 0.03 {
            faults[0].push(format!("a foot moves {:.3} m", self.idle.slide));
        }
        if self.walk.speed < 0.1 {
            faults[1].push("they stay where they are".to_string());
        }
        faults
    }
}

/// Makes the body of a person and moves it.
pub trait BodyTool {
    fn info(&self) -> &ToolInfo;

    /// The program that runs it and its version, for the record.
    fn version(&self) -> &str;

    /// The names of what a person can have of `kind`: `skins`, `hair` or `clothes`.
    /// All of it may be used in a commercial game.
    fn choices(&self, kind: &str) -> Result<Vec<String>, String>;

    fn make(&self, job: &PersonJob) -> Result<PersonReport, String>;
}

/// MakeHuman's bodies and clothes, put together by `person.py` in Blender.
pub struct MakeHuman {
    blender: Blender,
    /// The folder where Blender finds the add-on MPFB.
    resources: PathBuf,
    info: ToolInfo,
}

impl MakeHuman {
    const SCRIPT: Script = Script {
        file_name: "person.py",
        source: include_str!("person.py"),
        done: "finished person",
    };

    /// The tool as `catalog` pins it, once it is installed in `root`.
    pub fn installed(catalog: &Catalog, root: &Path, blender: Blender) -> Result<Self, String> {
        Ok(Self {
            blender,
            resources: root.join("tools/makehuman"),
            info: ToolInfo::installed(catalog, root, "MakeHuman assets", &["MPFB"], &[])?,
        })
    }
}

/// Whether every file of the asset in `folder` allows any use. MakeHuman's packs are
/// listed as CC0, but some files in them name the AGPL or CC BY.
fn is_free(folder: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return false;
    };
    entries.flatten().all(|entry| {
        let path = entry.path();
        let kind = path.extension().and_then(|kind| kind.to_str());
        if !matches!(kind, Some("mhclo" | "mhmat" | "obj")) {
            return true;
        }
        // The license is in the comments at the top.
        let mut top = Vec::new();
        let read = File::open(&path).and_then(|file| file.take(4096).read_to_end(&mut top));
        let top = String::from_utf8_lossy(&top)
            .to_lowercase()
            .replace(['_', '-'], " ");
        read.is_ok() && !top.contains("agpl") && !top.contains("cc by")
    })
}

impl BodyTool for MakeHuman {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn version(&self) -> &str {
        self.blender.name()
    }

    fn choices(&self, kind: &str) -> Result<Vec<String>, String> {
        let folder = self
            .resources
            .join("extensions/.user/user_default/mpfb/data")
            .join(kind);
        let entries = std::fs::read_dir(&folder)
            .map_err(|err| format!("cannot read {}: {err}", folder.display()))?;
        let mut names: Vec<_> = entries
            .flatten()
            .filter(|entry| entry.path().is_dir() && is_free(&entry.path()))
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        Ok(names)
    }

    fn make(&self, job: &PersonJob) -> Result<PersonReport, String> {
        let mut command = Command::new(self.blender.path());
        command.env("BLENDER_USER_RESOURCES", &self.resources);
        let text = serde_json::to_string(job).expect("jobs serialize");
        blender::run_with(command, &job.folder, &Self::SCRIPT, &text, 1)?;
        crate::mesh::read_report(&job.folder)
    }
}

/// What `person` works with.
pub struct Casting<'a> {
    pub project: &'a Project,
    pub body: &'a dyn BodyTool,
    pub motion: &'a dyn MotionTool,
    /// The file whose lock allows to make a motion. It is not that of the GPU, whose
    /// owner may wait for memory for hours.
    pub lock_file: PathBuf,
    pub stages: &'a Stages,
}

/// A person's `person-record.json`: where they came from and what they are.
#[derive(Serialize)]
struct Record<'a> {
    asset: &'a str,
    description: &'a str,
    body: &'a ToolInfo,
    body_tool: &'a str,
    motion: &'a ToolInfo,
    clips: &'a [MotionRequest; 2],
    /// The motions before those, which were no good.
    rejected: &'a [Rejected],
    job: &'a PersonJob,
    report: &'a PersonReport,
}

#[derive(Serialize)]
struct Rejected {
    #[serde(flatten)]
    request: MotionRequest,
    faults: Vec<String>,
}

/// A record as `import` reads it.
#[derive(Deserialize)]
pub(crate) struct Made {
    pub report: PersonReport,
}

/// The files of the person called `name` in their output folder.
pub(crate) struct Files {
    /// The last part of the asset's name.
    pub leaf: String,
    pub glb: PathBuf,
    pub record: PathBuf,
    review: PathBuf,
}

impl Files {
    pub fn new(folder: &Path, name: &str) -> Self {
        let leaf = name.rsplit('/').next().unwrap_or(name).to_string();
        Self {
            glb: folder.join(format!("{leaf}_mesh.glb")),
            record: folder.join("person-record.json"),
            review: folder.join(format!("{leaf}_review.png")),
            leaf,
        }
    }
}

/// Makes the person of every asset file in `assets`. A clip that is no good is
/// made again with the next seed.
pub fn person(cast: &Casting, assets: &[PathBuf], out: &mut dyn Write) -> Result<(), String> {
    // A mistake in any file shows before the first motion takes its minutes.
    let people = assets
        .iter()
        .map(|path| {
            let (name, asset) = cast.project.asset::<AssetFile>(path)?;
            let settings = asset
                .person
                .as_ref()
                .ok_or_else(|| "it needs a [person] table".to_string())
                .and_then(|settings| {
                    settings.check()?;
                    find_choices(cast.body, settings)?;
                    Ok(settings.clone())
                })
                .map_err(|err| format!("{}: {err}", path.display()))?;
            Ok((name, asset.description, settings))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut broken = Vec::new();
    for (name, description, settings) in &people {
        if !one(cast, name, description, settings, out).map_err(|err| format!("{name}: {err}"))? {
            broken.push(name.as_str());
        }
    }
    if broken.is_empty() {
        return Ok(());
    }
    Err(format!(
        "every seed gave a bad motion for {}; describe the motion in other words",
        broken.join(", ")
    ))
}

/// Fails with the names there are when a person wants something that is not
/// among them.
fn find_choices(tool: &dyn BodyTool, settings: &PersonSettings) -> Result<(), String> {
    let wanted = [
        ("skins", vec![settings.skin()]),
        ("hair", settings.hair.iter().cloned().collect()),
        (
            "clothes",
            settings.clothes.iter().map(|g| g.wear.clone()).collect(),
        ),
    ];
    for (kind, names) in wanted {
        let choices = tool.choices(kind)?;
        if let Some(name) = names.iter().find(|name| !choices.contains(name)) {
            return Err(format!(
                "there is no {name} in {kind}, which has {}",
                choices.join(", ")
            ));
        }
    }
    Ok(())
}

/// Makes one person. False when every seed gave a bad motion.
fn one(
    cast: &Casting,
    name: &str,
    description: &str,
    settings: &PersonSettings,
    out: &mut dyn Write,
) -> Result<bool, String> {
    let output = cast.project.output(name)?;
    let files = Files::new(&output, name);
    let request = |prompt: &str, frames| MotionRequest {
        prompt: prompt.trim().to_string(),
        seed: settings.seed,
        frames,
    };
    let mut clips = [
        request(&settings.idle, FRAMES[0]),
        request(&settings.walk, FRAMES[1]),
    ];
    let mut rejected = Vec::new();
    loop {
        let mut motions = Vec::new();
        for (clip, request) in CLIPS.iter().zip(&clips) {
            let _ = write!(out, "{name}, {clip}, seed {}: ", request.seed);
            motions.push(motion_of(cast, request, out)?);
        }
        let [idle, walk] = motions.try_into().expect("one motion for each clip");
        let work = Work::new()?;
        let job = PersonJob {
            folder: work.0.clone(),
            name: files.leaf.clone(),
            height: settings.height,
            gender: settings.gender,
            age: settings.age,
            ethnicity: settings.ethnicity,
            weight: settings.weight,
            muscle: settings.muscle,
            skin: settings.skin(),
            hair: settings.hair.clone(),
            hair_color: settings.hair_color,
            clothes: settings.clothes.clone(),
            texture: settings.texture,
            idle,
            walk,
        };
        let _ = writeln!(out, "  making the body with {}", cast.body.version());
        let report = cast.body.make(&job)?;
        let faults = report.faults();
        if faults.iter().any(|faults| !faults.is_empty()) {
            for (index, faults) in faults.into_iter().enumerate() {
                if faults.is_empty() {
                    continue;
                }
                let _ = writeln!(out, "  rejected {}: {}", CLIPS[index], faults.join(", "));
                rejected.push(Rejected {
                    request: clips[index].clone(),
                    faults,
                });
                clips[index].seed += 1;
            }
            if clips.iter().any(|clip| clip.seed >= settings.seed + SEEDS) {
                return Ok(false);
            }
            continue;
        }
        let record = Record {
            asset: name,
            description,
            body: cast.body.info(),
            body_tool: cast.body.version(),
            motion: cast.motion.info(),
            clips: &clips,
            rejected: &rejected,
            job: &job,
            report: &report,
        };
        let record = serde_json::to_string_pretty(&record).expect("records serialize");
        std::fs::copy(work.0.join(PERSON), &files.glb)
            .and_then(|_| std::fs::copy(work.0.join(REVIEW), &files.review))
            .and_then(|_| std::fs::write(&files.record, record))
            .map_err(|err| format!("cannot write the person: {err}"))?;
        for (clip, made) in CLIPS.iter().zip(report.clips()) {
            // Words such as "old" and "relaxed" bend people over.
            if made.lean > 20.0 {
                let _ = writeln!(out, "  bends {:.0} degrees in {clip}", made.lean);
            }
        }
        let _ = writeln!(
            out,
            "  walks at {:.2} m/s, {} triangles. Look at {}",
            report.walk.speed,
            report.parts.iter().map(|part| part.triangles).sum::<u32>(),
            files.review.display()
        );
        return Ok(true);
    }
}

/// The folder of the motion of `request`, made now unless an earlier run made it.
fn motion_of(
    cast: &Casting,
    request: &MotionRequest,
    out: &mut dyn Write,
) -> Result<PathBuf, String> {
    let info = cast.motion.info();
    let stage = cast
        .stages
        .stage("motion", &(request, &info.arguments, info.versions()));
    if let Some(folder) = stage.finished() {
        let _ = writeln!(out, "generated before");
        return Ok(folder);
    }
    let _ = writeln!(out, "generating it with {}", info.model);
    let lock = gpu::take_turn(&cast.lock_file, POLL, out)?;
    // Another process may have made it while this one waited.
    if let Some(folder) = stage.finished() {
        return Ok(folder);
    }
    stage.run(|folder| {
        cast.motion.generate(request, folder, &lock)?;
        if MOTION.iter().all(|file| folder.join(file).is_file()) {
            Ok(())
        } else {
            Err(format!("{} wrote no motion", info.model))
        }
    })
}

#[cfg(test)]
mod tests;
