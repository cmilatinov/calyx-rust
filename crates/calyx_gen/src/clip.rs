//! The `motion` command: animation clips for any rigged character, from a sentence
//! or a video of a person, from key poses, or from both.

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
use crate::text_to_video::{Filmer, FootageRequest, LONGEST};
use crate::video::{VideoRequest, Watcher};

/// The files of a clip in a job's folder, and how the name of each ends in the project.
pub const CLIP: [(&str, &str); 5] = [
    ("clip.glb", ".glb"),
    ("side.png", "_side.png"),
    ("front.png", "_front.png"),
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
const PARTS: [&str; 16] = [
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
];

/// The `[motion]` table of an asset file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClipSettings {
    /// The character's GLB, whose path starts at the asset file.
    pub character: PathBuf,
    /// What the character does, as a sentence. Without it or a video, they stand still and only the
    /// keys move them.
    pub says: Option<String>,
    /// How the sentence becomes a take.
    #[serde(default)]
    pub source: Origin,
    /// A video of a person who does it, instead of a sentence. Its path starts at the
    /// asset file.
    pub video: Option<PathBuf>,
    /// How long the sentence lasts, or how much of the start of the video to use, or the
    /// clip of keys alone, at 30 in a second.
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
    /// The bones whose names say too little, by their part.
    #[serde(default)]
    pub bones: BTreeMap<String, String>,
    #[serde(default, rename = "key")]
    pub keys: Vec<Key>,
}

/// How a sentence becomes a take.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// Kimodo makes the motion.
    #[default]
    Kimodo,
    /// A video is generated first, and the motion is taken from it.
    Video,
}

/// A pose at one frame of the clip.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Key {
    pub frame: u32,
    /// The parts that move as in the take again from here on.
    #[serde(default)]
    pub free: Vec<String>,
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
    /// Whether the clip starts from a motion, and not from keys alone.
    fn has_take(&self) -> bool {
        self.says.is_some() || self.video.is_some()
    }

    /// Whether a sentence becomes a video first.
    fn is_filmed(&self) -> bool {
        self.source == Origin::Video
    }

    /// Whether the values make sense.
    fn check(&self) -> Result<(), String> {
        if self.video.is_some() {
            if self.says.is_some() {
                return Err("it can have says or video, not both".to_string());
            }
            if !self.then.is_empty() {
                return Err("then is only for says".to_string());
            }
            if self.seeds.len() > 1 {
                return Err("a video gives one take, so there is nothing for seeds".to_string());
            }
        }
        if self.is_filmed() {
            if self.says.is_none() {
                return Err("source is only for says".to_string());
            }
            if !self.then.is_empty() {
                return Err("then does not work with source = \"video\"".to_string());
            }
            if self.frames > LONGEST {
                return Err(format!(
                    "a generated video has {LONGEST} frames, so frames cannot be more"
                ));
            }
        }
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
        if [self.left_grip, self.right_grip]
            .iter()
            .any(|grip| !(0.0..=1.0).contains(grip))
        {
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
        if !self.has_take() {
            if self.keys.is_empty() {
                return Err("it needs says, video, or a [[motion.key]]".to_string());
            }
            if !self.then.is_empty() || self.cut.is_some() || self.loops || self.in_place {
                return Err("then, cut, loop and in_place are only for says or video".to_string());
            }
        }
        self.check_keys()
    }

    fn check_keys(&self) -> Result<(), String> {
        if self.keys.is_empty() {
            return Ok(());
        }
        let last = match (self.has_take(), self.cut) {
            (false, _) => self.frames - 1,
            (true, Some([start, end])) => end - start,
            (true, None) => {
                return Err("keys need a cut, whose first frame is their frame 0".to_string())
            }
        };
        if self.says.is_some() && self.seeds.len() > 1 {
            return Err("keys fit one take only, so seeds has to be the chosen one".to_string());
        }
        let mut used = BTreeSet::new();
        for key in &self.keys {
            if key.frame > last {
                return Err(format!(
                    "a key is at frame {}, but the last one is {last}",
                    key.frame
                ));
            }
            for part in key.set.keys().chain(&key.free) {
                if !PARTS.contains(&part.as_str()) {
                    return Err(format!(
                        "a key cannot set {part}. It can set {}",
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
        Ok(())
    }

    fn sentence(&self, seed: u32) -> Option<MotionRequest> {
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
    /// The same for a sentence that becomes a video.
    pub film: Result<Filmer<'a>, String>,
    /// The same for a clip with a video, generated or not.
    pub video: Result<Watcher<'a>, String>,
}

impl Animator<'_> {
    fn recorder(&self) -> Result<&Recorder<'_>, String> {
        self.motion.as_ref().map_err(Clone::clone)
    }

    fn filmer(&self) -> Result<&Filmer<'_>, String> {
        self.film.as_ref().map_err(Clone::clone)
    }

    fn watcher(&self) -> Result<&Watcher<'_>, String> {
        self.video.as_ref().map_err(Clone::clone)
    }
}

/// A clip's `motion-record.json`: where it came from and what it is.
#[derive(Serialize)]
struct Record<'a> {
    asset: &'a str,
    description: &'a str,
    /// Nothing generated a clip of keys alone.
    motion: Option<&'a ToolInfo>,
    /// What generated the videos of the takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    video: Option<&'a ToolInfo>,
    tool: &'a str,
    takes: &'a [Take],
}

#[derive(Serialize)]
struct Take {
    name: String,
    request: Option<Source>,
    job: ClipJob,
    report: ClipReport,
    faults: Vec<String>,
}

/// What a take is made from.
#[derive(Serialize)]
#[serde(untagged)]
enum Source {
    Words(MotionRequest),
    Video(VideoRequest),
    Filmed {
        #[serde(flatten)]
        footage: FootageRequest,
        #[serde(flatten)]
        video: VideoRequest,
    },
}

/// One asset file, once its values make sense.
struct Wanted {
    name: String,
    description: String,
    character: PathBuf,
    bones: Bones,
    video: Option<VideoRequest>,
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
    for settings in clips.iter().map(|clip| &clip.settings) {
        if settings.is_filmed() {
            animator.filmer()?;
            animator.watcher()?;
        } else if settings.says.is_some() {
            animator.recorder()?;
        }
    }
    for clip in &clips {
        if let Some(video) = &clip.video {
            let checked = animator.watcher()?.check(video);
            checked.map_err(|err| format!("{}: {err}", clip.name))?;
        }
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
    let beside = |other: &Path| {
        let whole = path.parent().unwrap_or(path).join(other);
        std::path::absolute(&whole).unwrap_or(whole)
    };
    let character = beside(&settings.character);
    let in_character = |err: String| in_file(format!("{}: {err}", character.display()));
    let file = std::fs::read(&character).map_err(|err| in_character(err.to_string()))?;
    let bones = Glb::read(&file)
        .and_then(|glb| Bones::find(&glb, &settings.bones))
        .map_err(in_character)?;
    let video = settings.video.as_deref().map(beside);
    let video = video
        .map(|video| VideoRequest::new(video, settings.frames))
        .transpose()
        .map_err(in_file)?;
    Ok(Wanted {
        name,
        description: asset.description,
        character,
        bones,
        video,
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
        let (name, request, motion) = match (settings.sentence(seed), &clip.video) {
            (Some(words), _) => {
                let _ = write!(out, "{}, seed {seed}: ", clip.name);
                let (request, motion) = if settings.is_filmed() {
                    filmed(animator, words, out)?
                } else {
                    let motion = animator.recorder()?.record(&words, out)?;
                    (Source::Words(words), motion)
                };
                (format!("{leaf}_{seed}"), Some(request), Some(motion))
            }
            (None, Some(video)) => {
                let _ = write!(out, "{}: ", clip.name);
                let motion = animator.watcher()?.watch(video, out)?;
                let request = Source::Video(video.clone());
                (leaf.to_string(), Some(request), Some(motion))
            }
            (None, None) => {
                let _ = writeln!(out, "{}", clip.name);
                (leaf.to_string(), None, None)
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
        motion: if settings.is_filmed() || clip.video.is_some() {
            Some(animator.watcher()?.tool.info())
        } else if settings.says.is_some() {
            Some(animator.recorder()?.tool.info())
        } else {
            None
        },
        video: if settings.is_filmed() {
            Some(animator.filmer()?.tool.info())
        } else {
            None
        },
        tool: animator.tool.version(),
        takes: &takes,
    };
    let record = serde_json::to_string_pretty(&record).expect("records serialize");
    std::fs::write(output.join("motion-record.json"), record)
        .map_err(|err| format!("cannot write the record: {err}"))
}

/// The motion of somebody who does what `words` say in a generated video.
fn filmed(
    animator: &Animator,
    words: MotionRequest,
    out: &mut dyn Write,
) -> Result<(Source, PathBuf), String> {
    let footage = FootageRequest {
        prompt: words.prompt,
        seed: words.seed,
    };
    let path = animator.filmer()?.film(&footage, out)?;
    let _ = writeln!(out, "  its video is {}", path.display());
    let video = VideoRequest::new(path, words.frames)?;
    let _ = write!(out, "  its motion: ");
    let motion = animator.watcher()?.watch(&video, out)?;
    Ok((Source::Filmed { footage, video }, motion))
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
