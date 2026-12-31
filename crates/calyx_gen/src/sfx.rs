//! The `sfx` command: sound effects and ambience, ready to play in a game. The queue
//! finishes its takes here too.

use std::io::Write;
use std::num::{NonZeroU32, NonZeroUsize};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::audio::Clip;
use crate::colab_sound::LONGEST_SECONDS;
use crate::concept::one_line;
use crate::image::ToolInfo;
use crate::project::{description, Project};
use crate::recording::{write, Booth, Record};
use crate::sound_tool::{SoundRequest, SoundTool};
use crate::stage::{Stage, Stages};
use crate::takes::{check_choice, named, remove_earlier, Made, Takes, SOUND_FILE, TAKE_FILE};

pub(crate) const SOUND: &str = "sound.wav";

/// The asset file of a sound.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SoundFile {
    /// The sound in plain words.
    #[serde(deserialize_with = "description")]
    pub description: String,
    /// How long a sound to generate. What is silent is cut off. A loop has this
    /// length, but may be 15 % shorter or longer.
    pub seconds: f32,
    /// How many separate sounds to cut out of the generated one, such as four
    /// footsteps of somebody walking. A sound that a game repeats needs four.
    #[serde(default = "one")]
    pub variations: NonZeroUsize,
    /// Whether it plays without an end, such as wind.
    #[serde(default, rename = "loop")]
    pub looped: bool,
    /// The seed of the first take. Each other one has the next.
    #[serde(default = "first_seed")]
    pub seed: u32,
    /// How many the queue makes to choose from.
    #[serde(default = "four")]
    pub takes: NonZeroU32,
    /// The number of the chosen one. The first that can be used when left out.
    pub take: Option<NonZeroU32>,
}

pub(crate) fn four() -> NonZeroU32 {
    NonZeroU32::new(4).expect("it is not zero")
}

fn one() -> NonZeroUsize {
    NonZeroUsize::MIN
}

pub(crate) fn first_seed() -> u32 {
    1
}

impl SoundFile {
    /// What to ask a tool for that makes up to `longest` seconds, for the take with
    /// `number`.
    pub(crate) fn request(&self, number: u32, longest: f32) -> Result<SoundRequest, String> {
        check_choice(self.take, self.takes)?;
        Ok(SoundRequest {
            prompt: one_line(&self.description),
            seed: u64::from(self.seed) + u64::from(number) - 1,
            seconds: self.generated_seconds(longest)?,
        })
    }

    /// How long a sound to generate: a loop is cut from a longer one.
    fn generated_seconds(&self, longest: f32) -> Result<f32, String> {
        if self.looped && self.variations.get() > 1 {
            return Err("a loop has no variations".to_string());
        }
        let needed = match self.looped {
            true => Clip::seconds_for_loop(self.seconds),
            false => self.seconds,
        };
        let shortest = if self.looped {
            Clip::SHORTEST_LOOP
        } else {
            0.5
        };
        if self.seconds.is_nan() || self.seconds < shortest || needed > longest {
            return Err(format!(
                "seconds has to be from 0.5 to {longest} for a sound, and from {} to {} for a loop",
                Clip::SHORTEST_LOOP,
                Clip::longest_loop(longest)
            ));
        }
        // A longer one gives more places to choose from.
        Ok(if self.looped { longest } else { needed })
    }
}

/// Makes the sounds of every asset file in `assets`. Writes `sound-<n>.wav`
/// and `record.json` to each asset's output folder. They are mono, so that a
/// game can place them in a scene. Takes that the queue made with `colab` are used
/// before the tool of this PC makes one.
pub fn sfx(
    booth: &Booth<dyn SoundTool>,
    colab: &ToolInfo,
    assets: &[PathBuf],
    out: &mut dyn Write,
) -> Result<(), String> {
    let longest = match &booth.tool {
        Ok(tool) => tool.longest_seconds(),
        Err(_) => LONGEST_SECONDS,
    };
    // A mistake in any file shows before the first sound takes its time.
    let assets = assets
        .iter()
        .map(|path| {
            let (name, asset) = booth.project.asset::<SoundFile>(path)?;
            let number = asset.take.unwrap_or(NonZeroU32::MIN).get();
            let request = asset
                .request(number, longest)
                .map_err(|err| format!("{}: {err}", path.display()))?;
            Ok((name, asset, request))
        })
        .collect::<Result<Vec<_>, String>>()?;
    for (name, asset, request) in &assets {
        let stored = stored_takes(booth.stages, colab, asset)?;
        if !stored.is_empty() {
            let _ = writeln!(out, "{name}: made on Colab");
            write_takes(booth.project, name, asset, colab, None, stored, out)?;
            continue;
        }
        let tool = booth.tool()?;
        let _ = write!(out, "{name}: ");
        let clips = generated(booth, tool, request, out)
            .and_then(|clip| finished(asset, clip))
            .map_err(|err| format!("{name}: {err}"))?;
        let record = Record {
            asset: name,
            description: &asset.description,
            tool: tool.info(),
            request,
            units: None,
            sounds: Vec::new(),
            takes: Vec::new(),
        };
        let clips = named(SOUND_FILE, clips);
        let folder = booth.project.output(name)?;
        remove_earlier(&folder, SOUND_FILE)?;
        remove_earlier(&folder, TAKE_FILE)?;
        write(booth.project, record, asset.looped, clips, out)?;
    }
    Ok(())
}

/// The stage that keeps the sound `info` makes for `request`, as [`SOUND`].
pub(crate) fn sound_stage(stages: &Stages, info: &ToolInfo, request: &SoundRequest) -> Stage {
    stages.stage("sound", &(request, &info.arguments, info.versions()))
}

/// The takes of `asset` that the queue made with `colab`, by their numbers.
pub(crate) fn stored_takes(
    stages: &Stages,
    colab: &ToolInfo,
    asset: &SoundFile,
) -> Result<Vec<(u32, SoundRequest, PathBuf)>, String> {
    let mut takes = Vec::new();
    for number in 1..=asset.takes.get() {
        let request = asset.request(number, LONGEST_SECONDS)?;
        if let Some(folder) = sound_stage(stages, colab, &request).finished() {
            takes.push((number, request, folder.join(SOUND)));
        }
    }
    Ok(takes)
}

/// Finishes the `takes` of the asset called `name`, makes the chosen one its sound and
/// returns the listening page, which has all of them.
pub(crate) fn write_takes(
    project: &Project,
    name: &str,
    asset: &SoundFile,
    tool: &ToolInfo,
    units: Option<f64>,
    takes: Vec<(u32, SoundRequest, PathBuf)>,
    out: &mut dyn Write,
) -> Result<PathBuf, String> {
    let takes = takes.into_iter().map(|(number, request, sound)| Made {
        number,
        seed: request.seed,
        clips: Clip::read(&sound).and_then(|clip| finished(asset, clip)),
        request,
    });
    let takes = Takes {
        name,
        description: &asset.description,
        tool,
        units,
        looped: asset.looped,
        chosen: asset.take,
        made: takes.collect(),
    };
    takes.write(project, |clips| named(SOUND_FILE, clips), out)
}

/// The sound of `request` as the tool makes it.
fn generated(
    booth: &Booth<dyn SoundTool>,
    tool: &dyn SoundTool,
    request: &SoundRequest,
    out: &mut dyn Write,
) -> Result<Clip, String> {
    let stage = sound_stage(booth.stages, tool.info(), request);
    let folder = booth.made(&stage, tool.needs_mib(), out, |folder, lock| {
        tool.generate(request, &folder.join(SOUND), lock)
    })?;
    Clip::read(&folder.join(SOUND))
}

/// The sounds a game plays, cut out of the generated `clip` and mixed to mono.
fn finished(asset: &SoundFile, clip: Clip) -> Result<Vec<Clip>, String> {
    if clip.is_clipped() {
        return Err("the generated sound is distorted; try another seed".to_string());
    }
    let clip = clip.mono();
    let trimmed = clip
        .trimmed()
        .ok_or("the generated sound is silent; try another seed")?;
    if asset.looped {
        let looped = trimmed
            .best_loop(asset.seconds)
            .ok_or("the generated sound has no steady part for a loop; try another seed")?;
        return Ok(vec![looped.clip]);
    }
    let wanted = asset.variations.get();
    if wanted == 1 {
        return Ok(vec![trimmed]);
    }
    let mut events = clip.events();
    if events.len() < wanted {
        return Err(format!(
            "the generated sound has {} separate sounds instead of {wanted}; ask for more \
             seconds or pauses, or try another seed",
            events.len()
        ));
    }
    // One of an unusual length may be two that run into each other.
    events.sort_by_key(Clip::frames);
    let usual = events[events.len() / 2].frames();
    events.sort_by_key(|event| event.frames().abs_diff(usual));
    events.truncate(wanted);
    Ok(events)
}
