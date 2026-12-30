//! The `music` command: instrumental tracks that play without an end.

use std::io::Write;
use std::path::PathBuf;

use serde::Deserialize;

use crate::audio::Clip;
use crate::concept::one_line;
use crate::hash;
use crate::music_tool::{MusicRequest, MusicTool};
use crate::project::description;
use crate::recording::{write, Booth, Record};
use crate::sfx::first_seed;

const PLAN: &str = "plan.json";
const MUSIC: &str = "music.wav";

/// What is generated besides the loop, because music starts with an intro and
/// ends with an ending.
const ENDS_SECONDS: f32 = 20.0;

/// The asset file of a music track.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MusicFile {
    /// The style, mood and instruments in plain words.
    #[serde(deserialize_with = "description")]
    pub description: String,
    /// How long it plays until it starts again. It may be 15 % shorter or
    /// longer.
    pub seconds: f32,
    /// Beats per minute. The model chooses when it is left out.
    pub bpm: Option<u32>,
    /// Such as "D minor". The model chooses when it is left out.
    pub key: Option<String>,
    #[serde(default = "first_seed")]
    pub seed: u32,
}

/// Makes the music of every asset file in `assets`. Writes `music.wav` and
/// `record.json` to each asset's output folder.
pub fn music(
    booth: &Booth<dyn MusicTool>,
    assets: &[PathBuf],
    out: &mut dyn Write,
) -> Result<(), String> {
    // A mistake in any file shows before the first track takes its time.
    let assets = assets
        .iter()
        .map(|path| {
            let (name, asset) = booth.project.asset::<MusicFile>(path)?;
            if !(10.0..=300.0).contains(&asset.seconds) {
                let path = path.display();
                return Err(format!("{path}: seconds has to be from 10 to 300"));
            }
            Ok((name, asset))
        })
        .collect::<Result<Vec<_>, String>>()?;
    for (name, asset) in &assets {
        let request = MusicRequest {
            prompt: one_line(&asset.description),
            seed: asset.seed.into(),
            seconds: (Clip::seconds_for_loop(asset.seconds) + ENDS_SECONDS).ceil(),
            bpm: asset.bpm,
            key: asset.key.clone(),
        };
        let clip = track(booth, name, &request, out)?;
        if clip.is_clipped() {
            return Err(format!("{name} is distorted; try another seed"));
        }
        let clip = clip
            .best_loop(asset.seconds)
            .ok_or_else(|| format!("{name} has no steady part for a loop; try another seed"))?;
        let _ = writeln!(
            out,
            "The loop starts at {:.1} s, and what follows its end differs from its start by {:.2} \
             (0 is the same, 1 has nothing in common)",
            clip.start, clip.difference
        );
        let record = Record {
            asset: name,
            description: &asset.description,
            tool: booth.tool.info(),
            request: &request,
            units: None,
            sounds: Vec::new(),
            takes: Vec::new(),
        };
        let clips = vec![(MUSIC.to_string(), clip.clip)];
        write(booth.project, record, true, clips, out)?;
    }
    Ok(())
}

/// The whole track of `request`, from its stored plan.
fn track(
    booth: &Booth<dyn MusicTool>,
    name: &str,
    request: &MusicRequest,
    out: &mut dyn Write,
) -> Result<Clip, String> {
    let info = booth.tool.info();
    let needs_mib = booth.tool.needs_mib();
    let plan = booth
        .stages
        .stage("music-plan", &(request, &info.arguments, info.versions()));
    let _ = write!(out, "{name}, plan: ");
    let plan = booth.made(&plan, needs_mib, out, |folder, lock| {
        booth.tool.plan(request, &folder.join(PLAN), lock)
    })?;
    let plan = plan.join(PLAN);
    // The plan holds everything the request asks for.
    let sound = booth.stages.stage(
        "music",
        &(hash::of_file(&plan)?, &info.arguments, info.versions()),
    );
    let _ = write!(out, "{name}, sound: ");
    let folder = booth.made(&sound, needs_mib, out, |folder, lock| {
        booth.tool.play(&plan, &folder.join(MUSIC), lock)
    })?;
    Clip::read(&folder.join(MUSIC))
}
