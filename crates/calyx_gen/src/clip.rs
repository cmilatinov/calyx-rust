//! The `motion` command: animation clips for any rigged character, from a sentence,
//! from key poses, or from both.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::figure::Bones;
use crate::glb::Glb;
use crate::image::ToolInfo;
use crate::mesh::Blender;
use crate::model::Work;
use crate::motion::{Act, MotionRequest, Recorder};
use crate::project::{AssetFile, Project};

/// The files of a clip in a job's folder, and how the name of each ends in the project.
pub const CLIP: [(&str, &str); 7] = [
    ("clip.glb", ".glb"),
    ("side.png", "_side.png"),
    ("front.png", "_front.png"),
    ("left_hand.png", "_left_hand.png"),
    ("right_hand.png", "_right_hand.png"),
    ("film.mp4", ".mp4"),
    ("places.csv", "_places.csv"),
];

/// The most takes of one run. Each takes minutes.
const TAKES: usize = 8;

/// The frames that one sentence, or a clip of keys alone, may last.
const FRAMES: std::ops::RangeInclusive<u32> = 15..=300;

/// The fewest frames in which a loop is looked for, and those of a loop.
const LOOP: [u32; 2] = [45, 10];

/// What a key can set.
const PARTS: [&str; 20] = [
    "hips",
    "hips_turn",
    "chest_turn",
    "head_turn",
    "left_hand",
    "right_hand",
    "left_hand_aim",
    "right_hand_aim",
    "left_elbow",
    "right_elbow",
    "left_foot",
    "right_foot",
    "left_foot_turn",
    "right_foot_turn",
    "left_knee",
    "right_knee",
    "left_held",
    "right_held",
    "left_hand_on",
    "right_hand_on",
];

/// The `[motion]` table of an asset file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClipSettings {
    /// The character's GLB, whose path starts at the asset file.
    pub character: PathBuf,
    /// What the character does, as a sentence. Without, they stand still and only the
    /// keys move them.
    pub says: Option<String>,
    /// How long the sentence lasts, or the clip without one, at 30 in a second.
    pub frames: u32,
    /// What they do after that, one after the other.
    #[serde(default)]
    pub then: Vec<Act>,
    /// A take is made with each.
    #[serde(default = "first")]
    pub seeds: Vec<u32>,
    /// The first and the last frame of the take to keep.
    pub cut: Option<[u32; 2]>,
    /// How far to turn the clip to the right, in degrees. They look ahead at its start
    /// without.
    #[serde(default)]
    pub turn: f64,
    /// Whether the end has to fit to the start.
    #[serde(default, rename = "loop")]
    pub loops: bool,
    /// Whether they stay where they are, because the game moves them.
    #[serde(default)]
    pub in_place: bool,
    /// How closed the hands are, from 0, flat, to 1, a fist.
    #[serde(default = "relaxed")]
    pub left_grip: f64,
    #[serde(default = "relaxed")]
    pub right_grip: f64,
    /// The bone of what the hand holds. It follows the hand, and the hand aims it.
    pub left_holds: Option<String>,
    pub right_holds: Option<String>,
    /// The bones whose names say too little, by their part.
    #[serde(default)]
    pub bones: BTreeMap<String, String>,
    #[serde(default, rename = "key")]
    pub keys: Vec<Key>,
}

/// A pose at one frame of the clip.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Key {
    pub frame: u32,
    /// The parts that move as in the take again from here on.
    #[serde(default)]
    pub free: Vec<String>,
    /// How closed the hands are from here on.
    pub left_grip: Option<f64>,
    pub right_grip: Option<f64>,
    /// Three numbers for each of [`PARTS`] that it sets.
    #[serde(flatten)]
    pub set: BTreeMap<String, [f64; 3]>,
}

fn first() -> Vec<u32> {
    vec![1]
}

fn relaxed() -> f64 {
    0.3
}

impl ClipSettings {
    /// Whether the values make sense.
    fn check(&self) -> Result<(), String> {
        let sentences = self
            .says
            .iter()
            .chain(self.then.iter().map(|act| &act.says));
        if sentences.clone().any(|says| says.trim().is_empty()) {
            return Err("says has to say something".to_string());
        }
        let mut lengths = std::iter::once(self.frames).chain(self.then.iter().map(|a| a.frames));
        if !lengths.all(|frames| FRAMES.contains(&frames)) {
            return Err(format!(
                "frames has to be from {} to {}",
                FRAMES.start(),
                FRAMES.end()
            ));
        }
        let keyed = self
            .keys
            .iter()
            .flat_map(|key| [key.left_grip, key.right_grip]);
        let mut grips = keyed.flatten().chain([self.left_grip, self.right_grip]);
        if grips.any(|grip| !(0.0..=1.0).contains(&grip)) {
            return Err("left_grip and right_grip have to be from 0 to 1".to_string());
        }
        if !self.turn.is_finite() {
            return Err("turn has to be a number of degrees".to_string());
        }
        let different: BTreeSet<_> = self.seeds.iter().collect();
        if self.seeds.is_empty() || self.seeds.len() > TAKES || different.len() < self.seeds.len() {
            return Err(format!("seeds has to be 1 to {TAKES} different numbers"));
        }
        let total = self.frames + self.then.iter().map(|act| act.frames).sum::<u32>();
        if let Some([start, end]) = self.cut {
            if start >= end || end >= total {
                return Err(format!(
                    "cut has to be a first and a later last frame, up to {}",
                    total - 1
                ));
            }
        }
        if self.loops {
            let (frames, fewest) = match self.cut {
                Some([start, end]) => (end - start, LOOP[1]),
                None => (total, LOOP[0]),
            };
            if frames < fewest {
                return Err(format!("this loop needs at least {fewest} frames"));
            }
        }
        if self.says.is_none() {
            if self.keys.is_empty() {
                return Err("it needs says, or a [[motion.key]]".to_string());
            }
            if !self.then.is_empty() || self.cut.is_some() || self.loops || self.in_place {
                return Err("then, cut, loop and in_place are only for says".to_string());
            }
        }
        self.check_keys()
    }

    fn check_keys(&self) -> Result<(), String> {
        if self.keys.is_empty() {
            return Ok(());
        }
        let last = match (&self.says, self.cut) {
            (None, _) => self.frames - 1,
            (Some(_), Some([start, end])) => end - start,
            (Some(_), None) => {
                return Err("keys need a cut, whose first frame is their frame 0".to_string())
            }
        };
        if self.says.is_some() && self.seeds.len() > 1 {
            return Err("keys fit one take only, so seeds has to be the chosen one".to_string());
        }
        let (mut used, mut gripped) = (BTreeSet::new(), BTreeSet::new());
        for key in &self.keys {
            if key.frame > last {
                return Err(format!(
                    "a key is at frame {}, but the last one is {last}",
                    key.frame
                ));
            }
            let grips = [("left_grip", key.left_grip), ("right_grip", key.right_grip)];
            for (part, grip) in grips {
                if grip.is_some() && !gripped.insert((key.frame, part)) {
                    return Err(format!("two keys at frame {} set {part}", key.frame));
                }
            }
            if let Some(part) = key.free.iter().find(|part| part.ends_with("_grip")) {
                return Err(format!(
                    "a key cannot free {part}. Set it to the grip of the clip instead"
                ));
            }
            for part in key.set.keys().chain(&key.free) {
                if !PARTS.contains(&part.as_str()) {
                    return Err(format!(
                        "a key cannot set {part}. It can set {}, left_grip, right_grip",
                        PARTS.join(", ")
                    ));
                }
                if !used.insert((key.frame, part)) {
                    return Err(format!("two keys at frame {} set {part}", key.frame));
                }
            }
            if let Some((part, _)) = key.set.iter().find(|(part, value)| {
                let points = ["_aim", "_elbow", "_knee"]
                    .iter()
                    .any(|end| part.ends_with(end));
                value.iter().any(|n| !n.is_finite()) || (points && value.iter().all(|n| *n == 0.0))
            }) {
                return Err(format!("{part} at frame {} points nowhere", key.frame));
            }
        }
        for (part, holds) in [
            ("left_held", &self.left_holds),
            ("right_held", &self.right_holds),
            ("left_hand_on", &self.right_holds),
            ("right_hand_on", &self.left_holds),
        ] {
            if holds.is_none() && self.keys.iter().any(|key| key.set.contains_key(part)) {
                return Err(format!(
                    "{part} needs to know what that is. Set left_holds or right_holds"
                ));
            }
        }
        self.check_grips()
    }

    /// Whether each hand of a loop is as closed at its end as at its start.
    fn check_grips(&self) -> Result<(), String> {
        let sides = [
            ("left_grip", self.left_grip, self.keyed(|key| key.left_grip)),
            (
                "right_grip",
                self.right_grip,
                self.keyed(|key| key.right_grip),
            ),
        ];
        for (part, grip, keyed) in sides {
            let starts = keyed.get(&0).copied().unwrap_or(grip);
            let ends = keyed.values().next_back().copied().unwrap_or(grip);
            if self.loops && starts != ends {
                return Err(format!(
                    "{part} is {starts} at the start of the loop and {ends} at its end"
                ));
            }
        }
        Ok(())
    }

    /// What the keys set, by their frame.
    fn keyed(&self, grip: impl Fn(&Key) -> Option<f64>) -> BTreeMap<u32, f64> {
        let set = self
            .keys
            .iter()
            .filter_map(|key| Some((key.frame, grip(key)?)));
        set.collect()
    }

    /// Whether what the hands hold has a bone of its own.
    fn check_held(&self, glb: &Glb, bones: &Bones) -> Result<(), String> {
        let joints = glb.joints();
        let held = [
            ("left_holds", &self.left_holds),
            ("right_holds", &self.right_holds),
        ];
        for (setting, name) in held {
            let Some(name) = name else { continue };
            if !joints.iter().any(|joint| joint.name == *name) {
                return Err(format!("{setting} is {name}, which is none of its bones"));
            }
            if bones.has(name) {
                return Err(format!("{setting} is {name}, which is a part of the body"));
            }
        }
        if self.left_holds.is_some() && self.left_holds == self.right_holds {
            return Err(
                "only one hand can lead what both hold, so leave the other out".to_string(),
            );
        }
        Ok(())
    }

    fn request(&self, seed: u32) -> Option<MotionRequest> {
        let trimmed = |act: &Act| Act {
            says: act.says.trim().to_string(),
            frames: act.frames,
        };
        Some(MotionRequest {
            prompt: self.says.as_ref()?.trim().to_string(),
            seed,
            frames: self.frames,
            then: self.then.iter().map(trimmed).collect(),
        })
    }
}

/// What to make of a take.
#[derive(Clone, Debug, Serialize)]
pub struct ClipJob {
    /// Where the files of [`CLIP`] go.
    pub folder: PathBuf,
    /// What the clip is called in its GLB.
    pub name: String,
    pub character: PathBuf,
    pub bones: Bones,
    /// The folder of the take, unless only keys move the character.
    pub motion: Option<PathBuf>,
    pub frames: u32,
    pub cut: Option<[u32; 2]>,
    pub turn: f64,
    #[serde(rename = "loop")]
    pub loops: bool,
    pub in_place: bool,
    pub left_grip: f64,
    pub right_grip: f64,
    pub left_holds: Option<String>,
    pub right_holds: Option<String>,
    pub keys: Vec<Key>,
}

/// The measurements that show what is wrong with a clip.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ClipReport {
    pub frames: u32,
    /// The first and the last frame of the take that it has.
    pub cut: [u32; 2],
    /// How far the hips are turned to the right at the start, in the middle and at the
    /// end, in degrees.
    pub faces: [f64; 3],
    /// How fast the character gets away, in meters per second.
    pub speed: f64,
    /// The longest way that a foot slides on the floor.
    pub skid: Far,
    /// How deep the character is in the floor.
    pub sink: Far,
    /// The farthest that a bone turns from one frame to the next.
    pub snap: Bent,
    /// The most that a hand is bent against its forearm.
    pub wrist: Bent,
    /// How far a limb is too short for where it has to be.
    pub missed: Far,
    /// How far a bone is turned at the end of a loop from where it starts, in degrees.
    pub seam: f64,
}

/// A distance in meters, and where and when it was the largest.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Far {
    pub limb: String,
    pub frame: u32,
    pub meters: f64,
}

/// An angle in degrees, and where and when it was the largest.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Bent {
    pub limb: String,
    pub frame: u32,
    pub degrees: f64,
}

impl ClipReport {
    /// What to look at in the pictures. Some of it can be meant, such as a slide.
    pub fn faults(&self) -> Vec<String> {
        let mut faults = Vec::new();
        let far = [
            (&self.skid, 0.05, "slides on the floor"),
            (&self.sink, 0.04, "is in the floor"),
            (&self.missed, 0.03, "cannot reach its place"),
        ];
        for (far, most, what) in far {
            if far.meters > most {
                faults.push(format!(
                    "{} {what} by {:.2} m, worst at frame {}",
                    far.limb, far.meters, far.frame
                ));
            }
        }
        for (bent, most, what) in [
            (&self.snap, 50.0, "turns by"),
            (&self.wrist, 80.0, "is bent by"),
        ] {
            if bent.degrees > most {
                faults.push(format!(
                    "{} {what} {:.0} degrees at frame {}",
                    bent.limb, bent.degrees, bent.frame
                ));
            }
        }
        if self.seam > 5.0 {
            faults.push(format!("the loop jumps by {:.0} degrees", self.seam));
        }
        faults
    }
}

/// Puts a motion on a character.
pub trait ClipTool {
    /// The program that runs it and its version, for the record.
    fn version(&self) -> &str;

    fn clip(&self, job: &ClipJob) -> Result<ClipReport, String>;
}

/// What `motion` works with.
pub struct Animator<'a> {
    pub project: &'a Project,
    pub tool: &'a dyn ClipTool,
    /// Or why there is none, which matters only to a clip with a sentence.
    pub motion: Result<Recorder<'a>, String>,
}

impl Animator<'_> {
    fn recorder(&self) -> Result<&Recorder<'_>, String> {
        self.motion.as_ref().map_err(Clone::clone)
    }
}

/// A clip's `motion-record.json`: where it came from and what it is.
#[derive(Serialize)]
struct Record<'a> {
    asset: &'a str,
    description: &'a str,
    /// Nothing generated a clip of keys alone.
    motion: Option<&'a ToolInfo>,
    tool: &'a str,
    takes: &'a [Take],
}

#[derive(Serialize)]
struct Take {
    name: String,
    request: Option<MotionRequest>,
    job: ClipJob,
    report: ClipReport,
    faults: Vec<String>,
}

/// One asset file, once its values make sense.
struct Wanted {
    name: String,
    description: String,
    character: PathBuf,
    bones: Bones,
    settings: ClipSettings,
}

/// Makes the takes of every asset file in `assets`. A fault is reported and does not
/// stop anything, since only a look at the pictures shows whether it matters.
pub fn motion(animator: &Animator, assets: &[PathBuf], out: &mut dyn Write) -> Result<(), String> {
    // A mistake in any file shows before the first take needs its minutes.
    let clips = assets
        .iter()
        .map(|path| wanted(animator.project, path))
        .collect::<Result<Vec<_>, String>>()?;
    if clips.iter().any(|clip| clip.settings.says.is_some()) {
        animator.recorder()?;
    }
    for clip in &clips {
        one(animator, clip, out).map_err(|err| format!("{}: {err}", clip.name))?;
    }
    Ok(())
}

fn wanted(project: &Project, path: &Path) -> Result<Wanted, String> {
    let (name, asset) = project.asset::<AssetFile>(path)?;
    let in_file = |err: String| format!("{}: {err}", path.display());
    let settings = asset
        .motion
        .ok_or_else(|| in_file("it needs a [motion] table".to_string()))?;
    settings.check().map_err(in_file)?;
    let character = path.parent().unwrap_or(path).join(&settings.character);
    let character = std::path::absolute(&character).unwrap_or(character);
    let in_character = |err: String| in_file(format!("{}: {err}", character.display()));
    let file = std::fs::read(&character).map_err(|err| in_character(err.to_string()))?;
    let glb = Glb::read(&file).map_err(in_character)?;
    let bones = Bones::find(&glb, &settings.bones).map_err(in_character)?;
    settings.check_held(&glb, &bones).map_err(in_character)?;
    Ok(Wanted {
        name,
        description: asset.description,
        character,
        bones,
        settings,
    })
}

fn one(animator: &Animator, clip: &Wanted, out: &mut dyn Write) -> Result<(), String> {
    let settings = &clip.settings;
    let output = animator.project.output(&clip.name)?;
    let leaf = clip.name.rsplit('/').next().unwrap_or(&clip.name);
    // Without a sentence there is nothing that a seed could change.
    let seeds = match settings.says {
        Some(_) => settings.seeds.as_slice(),
        None => &[0],
    };
    let mut takes = Vec::new();
    for &seed in seeds {
        let request = settings.request(seed);
        let (name, motion) = match &request {
            Some(request) => {
                let _ = write!(out, "{}, seed {seed}: ", clip.name);
                let motion = animator.recorder()?.record(request, out)?;
                (format!("{leaf}_{seed}"), Some(motion))
            }
            None => {
                let _ = writeln!(out, "{}", clip.name);
                (leaf.to_string(), None)
            }
        };
        let work = Work::new()?;
        let job = ClipJob {
            folder: work.0.clone(),
            name: leaf.to_string(),
            character: clip.character.clone(),
            bones: clip.bones.clone(),
            motion,
            frames: settings.frames,
            cut: settings.cut,
            turn: settings.turn,
            loops: settings.loops,
            in_place: settings.in_place,
            left_grip: settings.left_grip,
            right_grip: settings.right_grip,
            left_holds: settings.left_holds.clone(),
            right_holds: settings.right_holds.clone(),
            keys: settings.keys.clone(),
        };
        let _ = writeln!(
            out,
            "  moving the character with {}",
            animator.tool.version()
        );
        let report = animator.tool.clip(&job)?;
        for (file, end) in CLIP {
            std::fs::copy(work.0.join(file), output.join(format!("{name}{end}")))
                .map_err(|err| format!("cannot write the clip: {err}"))?;
        }
        let faults = report.faults();
        let [start, middle, end] = report.faces;
        let _ = writeln!(
            out,
            "  frames {} to {}, {:.2} m/s, looks {start:.0}, {middle:.0} and {end:.0} degrees to the right",
            report.cut[0], report.cut[1], report.speed
        );
        for fault in &faults {
            let _ = writeln!(out, "  {fault}");
        }
        let _ = writeln!(
            out,
            "  Look at {}",
            output.join(format!("{name}_side.png")).display()
        );
        takes.push(Take {
            name,
            request,
            job,
            report,
            faults,
        });
    }
    let record = Record {
        asset: &clip.name,
        description: &clip.description,
        motion: match settings.says {
            Some(_) => Some(animator.recorder()?.tool.info()),
            None => None,
        },
        tool: animator.tool.version(),
        takes: &takes,
    };
    let record = serde_json::to_string_pretty(&record).expect("records serialize");
    std::fs::write(output.join("motion-record.json"), record)
        .map_err(|err| format!("cannot write the record: {err}"))
}

impl ClipTool for Blender {
    fn version(&self) -> &str {
        self.name()
    }

    fn clip(&self, job: &ClipJob) -> Result<ClipReport, String> {
        crate::motion::write_reader(&job.folder)?;
        self.run(&Self::CLIP, &job.folder, job)
    }
}
