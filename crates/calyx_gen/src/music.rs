//! The `music` command: instrumental tracks that play without an end. The queue finishes
//! its takes here too.

use std::io::Write;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::audio::{Clip, Loop};
use crate::concept::one_line;
use crate::hash;
use crate::image::ToolInfo;
use crate::music_tool::{MusicRequest, MusicTool};
use crate::project::{description, Project};
use crate::recording::{write, Booth, Record};
use crate::sfx::{first_seed, four};
use crate::stage::{Stage, Stages};
use crate::takes::{check_choice, remove_earlier, Made, Takes, TAKE_FILE};

const PLAN: &str = "plan.json";
pub(crate) const MUSIC: &str = "music.wav";

/// What is generated besides the loop, because music starts with an intro and
/// ends with an ending.
const ENDS_SECONDS: f32 = 20.0;

/// The asset file of a music track.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MusicFile {
    /// The style, mood and instruments in plain words.
    #[serde(deserialize_with = "description")]
    pub description: String,
    /// How long it plays until it starts again. It may be 15 % shorter or
    /// longer.
    pub seconds: f32,
    /// Beats per minute. The model of this PC chooses when it is left out, and the
    /// queue needs it.
    pub bpm: Option<u32>,
    /// Such as "D minor", and otherwise like `bpm`.
    pub key: Option<String>,
    /// The seed of the first take. Each other one has the next.
    #[serde(default = "first_seed")]
    pub seed: u32,
    /// How many the queue makes to choose from.
    #[serde(default = "four")]
    pub takes: NonZeroU32,
    /// The number of the chosen one. The first that can be used when left out.
    pub take: Option<NonZeroU32>,
}

impl MusicFile {
    /// What to ask a tool for, for the take with `number`.
    pub(crate) fn request(&self, number: u32) -> Result<MusicRequest, String> {
        check_choice(self.take, self.takes)?;
        if !(10.0..=300.0).contains(&self.seconds) {
            return Err("seconds has to be from 10 to 300".to_string());
        }
        Ok(MusicRequest {
            prompt: one_line(&self.description),
            seed: u64::from(self.seed) + u64::from(number) - 1,
            seconds: (Clip::seconds_for_loop(self.seconds) + ENDS_SECONDS).ceil(),
            bpm: self.bpm,
            key: self.key.clone(),
        })
    }

    /// The same for the queue, whose model does not choose the tempo or the key.
    pub(crate) fn full_request(&self, number: u32) -> Result<MusicRequest, String> {
        if self.bpm.is_none() || self.key.is_none() {
            return Err("music from Colab needs `bpm` and `key`".to_string());
        }
        self.request(number)
    }
}

/// Makes the music of every asset file in `assets`. Writes `music.wav` and
/// `record.json` to each asset's output folder. Takes that the queue made with `colab`
/// are used before the tool of this PC makes one.
pub fn music(
    booth: &Booth<dyn MusicTool>,
    colab: &ToolInfo,
    assets: &[PathBuf],
    out: &mut dyn Write,
) -> Result<(), String> {
    // A mistake in any file shows before the first track takes its time.
    let assets = assets
        .iter()
        .map(|path| {
            let (name, asset) = booth.project.asset::<MusicFile>(path)?;
            let number = asset.take.unwrap_or(NonZeroU32::MIN).get();
            let request = asset
                .request(number)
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
        let clip = track(booth, tool, name, request, out)?;
        let clip = finished(asset, &clip).map_err(|err| format!("{name}: {err}"))?;
        let _ = writeln!(
            out,
            "The loop starts at {:.1} s, and what follows its end differs from its start by {:.2} \
             (0 is the same, 1 has nothing in common)",
            clip.start, clip.difference
        );
        let record = Record {
            asset: name,
            description: &asset.description,
            tool: tool.info(),
            request,
            units: None,
            sounds: Vec::new(),
            takes: Vec::new(),
        };
        let clips = vec![(MUSIC.to_string(), clip.clip)];
        remove_earlier(&booth.project.output(name)?, TAKE_FILE)?;
        write(booth.project, record, true, clips, out)?;
    }
    Ok(())
}

/// The part of the generated `clip` that repeats best.
fn finished(asset: &MusicFile, clip: &Clip) -> Result<Loop, String> {
    if clip.is_clipped() {
        return Err("the music is distorted; try another seed".to_string());
    }
    clip.best_loop(asset.seconds)
        .ok_or_else(|| "the music has no steady part for a loop; try another seed".to_string())
}

/// The stage that keeps the track that `colab` makes for `request`, as [`MUSIC`].
pub(crate) fn music_stage(stages: &Stages, colab: &ToolInfo, request: &MusicRequest) -> Stage {
    stages.stage("music", &(request, &colab.arguments, colab.versions()))
}

/// The takes of `asset` that the queue made with `colab`, by their numbers.
pub(crate) fn stored_takes(
    stages: &Stages,
    colab: &ToolInfo,
    asset: &MusicFile,
) -> Result<Vec<(u32, MusicRequest, PathBuf)>, String> {
    let mut takes = Vec::new();
    for number in 1..=asset.takes.get() {
        let request = asset.request(number)?;
        if let Some(folder) = music_stage(stages, colab, &request).finished() {
            takes.push((number, request, folder.join(MUSIC)));
        }
    }
    Ok(takes)
}

/// Finishes the `takes` of the asset called `name`, makes the chosen one its music and
/// returns the listening page, which has all of them.
pub(crate) fn write_takes(
    project: &Project,
    name: &str,
    asset: &MusicFile,
    tool: &ToolInfo,
    units: Option<f64>,
    takes: Vec<(u32, MusicRequest, PathBuf)>,
    out: &mut dyn Write,
) -> Result<PathBuf, String> {
    let clips = |music: &Path| {
        let track = Clip::read(music)?;
        Ok(vec![finished(asset, &track)?.clip])
    };
    let takes = takes.into_iter().map(|(number, request, music)| Made {
        number,
        seed: request.seed,
        clips: clips(&music),
        request,
    });
    let takes = Takes {
        name,
        description: &asset.description,
        tool,
        units,
        looped: true,
        chosen: asset.take,
        made: takes.collect(),
    };
    let file = |clips: Vec<Clip>| clips.into_iter().map(|clip| (MUSIC.to_string(), clip));
    takes.write(project, |clips| file(clips).collect(), out)
}

/// The whole track of `request`, from its stored plan.
fn track(
    booth: &Booth<dyn MusicTool>,
    tool: &dyn MusicTool,
    name: &str,
    request: &MusicRequest,
    out: &mut dyn Write,
) -> Result<Clip, String> {
    let info = tool.info();
    let needs_mib = tool.needs_mib();
    let plan = booth
        .stages
        .stage("music-plan", &(request, &info.arguments, info.versions()));
    let _ = write!(out, "{name}, plan: ");
    let plan = booth.made(&plan, needs_mib, out, |folder, lock| {
        tool.plan(request, &folder.join(PLAN), lock)
    })?;
    let plan = plan.join(PLAN);
    // The plan holds everything the request asks for.
    let sound = booth.stages.stage(
        "music",
        &(hash::of_file(&plan)?, &info.arguments, info.versions()),
    );
    let _ = write!(out, "{name}, sound: ");
    let folder = booth.made(&sound, needs_mib, out, |folder, lock| {
        tool.play(&plan, &folder.join(MUSIC), lock)
    })?;
    Clip::read(&folder.join(MUSIC))
}
