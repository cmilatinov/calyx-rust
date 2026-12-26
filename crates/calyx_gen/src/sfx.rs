//! The `sfx` command: sound effects and ambience, ready to play in a game.

use std::io::Write;
use std::num::NonZeroUsize;
use std::path::PathBuf;

use serde::Deserialize;

use crate::audio::Clip;
use crate::concept::one_line;
use crate::project::description;
use crate::recording::{write, Booth, Record};
use crate::sound_tool::{SoundRequest, SoundTool};

const SOUND: &str = "sound.wav";

/// The asset file of a sound.
#[derive(Clone, Debug, Deserialize)]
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
    #[serde(default = "first_seed")]
    pub seed: u32,
}

fn one() -> NonZeroUsize {
    NonZeroUsize::MIN
}

pub(crate) fn first_seed() -> u32 {
    1
}

impl SoundFile {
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
/// game can place them in a scene.
pub fn sfx(
    booth: &Booth<dyn SoundTool>,
    assets: &[PathBuf],
    out: &mut dyn Write,
) -> Result<(), String> {
    // A mistake in any file shows before the first sound takes its time.
    let assets = assets
        .iter()
        .map(|path| {
            let (name, asset) = booth.project.asset::<SoundFile>(path)?;
            let seconds = asset
                .generated_seconds(booth.tool.longest_seconds())
                .map_err(|err| format!("{}: {err}", path.display()))?;
            Ok((name, asset, seconds))
        })
        .collect::<Result<Vec<_>, String>>()?;
    for (name, asset, seconds) in &assets {
        let request = SoundRequest {
            prompt: one_line(&asset.description),
            seed: asset.seed.into(),
            seconds: *seconds,
        };
        let _ = write!(out, "{name}: ");
        let clips = generated(booth, &request, out)
            .and_then(|clip| finished(asset, clip))
            .map_err(|err| format!("{name}: {err}"))?;
        let record = Record {
            asset: name,
            description: &asset.description,
            tool: booth.tool.info(),
            request: &request,
            sounds: Vec::new(),
        };
        let file = |number: usize| format!("sound-{number}.wav");
        let clips = clips.into_iter().enumerate();
        let clips = clips.map(|(index, clip)| (file(index + 1), clip)).collect();
        write(booth.project, record, asset.looped, clips, out)?;
        // An earlier run may have made more.
        let folder = booth.project.output(name)?;
        for number in asset.variations.get() + 1.. {
            if std::fs::remove_file(folder.join(file(number))).is_err() {
                break;
            }
        }
    }
    Ok(())
}

/// The sound of `request` as the tool makes it.
fn generated(
    booth: &Booth<dyn SoundTool>,
    request: &SoundRequest,
    out: &mut dyn Write,
) -> Result<Clip, String> {
    let info = booth.tool.info();
    let stage = booth
        .stages
        .stage("sound", &(request, &info.arguments, info.versions()));
    let folder = booth.made(&stage, booth.tool.needs_mib(), out, |folder, lock| {
        booth.tool.generate(request, &folder.join(SOUND), lock)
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
