//! What `sfx` and `music` share: running a tool once, and writing finished
//! sounds with their record.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::audio::{decibels, factor, Clip, Seam};
use crate::concept::write_record;
use crate::gpu::{Gpu, GpuLock};
use crate::image::ToolInfo;
use crate::listen;
use crate::project::Project;
use crate::stage::{Stage, Stages};

/// The loudness every sound gets, so that a game sets volumes for what a sound
/// means and not for how it was generated. Quiet enough for most short hits to
/// reach it below [`PEAK_DB`].
const LOUDNESS_LUFS: f32 = -20.0;

/// The highest peak. The rest is left for waves that rise above the samples
/// when they are played at another rate.
const PEAK_DB: f32 = -1.0;

/// What `sfx` and `music` work with.
pub struct Booth<'a, Tool: ?Sized> {
    pub project: &'a Project,
    pub tool: &'a Tool,
    pub gpu: &'a Gpu,
    pub stages: &'a Stages,
}

impl<Tool: ?Sized> Booth<'_, Tool> {
    /// The folder of `stage`, whose files `make` writes on the GPU unless an
    /// earlier run did.
    pub fn made(
        &self,
        stage: &Stage,
        needs_mib: u64,
        out: &mut dyn Write,
        make: impl FnOnce(&Path, &GpuLock) -> Result<(), String>,
    ) -> Result<PathBuf, String> {
        if let Some(folder) = stage.finished() {
            let _ = writeln!(out, "made before");
            return Ok(folder);
        }
        let _ = writeln!(out, "making it");
        let lock = self.gpu.reserve(needs_mib, out)?;
        // Another process may have made it while this one waited.
        match stage.finished() {
            Some(folder) => Ok(folder),
            None => stage.run(|folder| make(folder, &lock)),
        }
    }
}

/// An asset's `record.json`: where it came from, and what the listening page
/// says about it.
#[derive(Serialize)]
pub struct Record<'a, Request> {
    pub asset: &'a str,
    pub description: &'a str,
    #[serde(flatten)]
    pub tool: &'a ToolInfo,
    pub request: &'a Request,
    pub sounds: Vec<Measured>,
}

/// A finished sound, as measured.
#[derive(Debug, Deserialize, Serialize)]
pub struct Measured {
    pub file: String,
    pub length_seconds: f32,
    /// Of the whole for a loop, and of the loudest 0.4 s for another sound.
    pub loudness_lufs: f32,
    pub peak_db: f32,
    /// Where it starts again, when it is a loop.
    pub seam: Option<Seam>,
}

/// Brings the `clips` of one asset to the same loudness, writes each to its
/// file with the `record`, and brings the listening page up to date.
pub fn write<Request: Serialize>(
    project: &Project,
    mut record: Record<Request>,
    looped: bool,
    clips: Vec<(String, Clip)>,
    out: &mut dyn Write,
) -> Result<(), String> {
    let loudness = |clip: &Clip| match looped {
        true => clip.loudness(),
        false => clip.loudest_moment(),
    };
    // All are as loud as the one with the highest peaks can be.
    let reached = clips.iter().fold(LOUDNESS_LUFS, |reached, (_, clip)| {
        reached.min(loudness(clip) + PEAK_DB - decibels(clip.peak()))
    });
    let asset = record.asset;
    if reached < LOUDNESS_LUFS - 0.1 {
        let _ = writeln!(
            out,
            "{asset} is {:.1} dB quieter than other sounds, because its peaks are high",
            LOUDNESS_LUFS - reached
        );
    }
    let folder = project.output(asset)?;
    for (file, mut clip) in clips {
        clip.amplify(factor(reached - loudness(&clip)));
        clip.write(&folder.join(&file))?;
        record.sounds.push(Measured {
            file,
            length_seconds: clip.seconds(),
            loudness_lufs: loudness(&clip),
            peak_db: decibels(clip.peak()),
            seam: looped.then(|| clip.seam()),
        });
    }
    write_record(&folder, &record)?;
    let page = listen::write_page(&project.output("")?)?;
    let _ = writeln!(out, "Listen to {asset} in {}", page.display());
    Ok(())
}
