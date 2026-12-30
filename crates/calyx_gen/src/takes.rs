//! Several sounds or tracks from the same words, of which the developer chooses one.

use std::io::Write;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::audio::Clip;
use crate::image::ToolInfo;
use crate::project::Project;
use crate::recording::{write, write_clips, Record, Take};

/// All takes of one asset.
pub(crate) struct Takes<'a, Request> {
    pub name: &'a str,
    pub description: &'a str,
    pub tool: &'a ToolInfo,
    pub units: Option<f64>,
    pub looped: bool,
    /// The number of the chosen one. The first that can be used when there is none.
    pub chosen: Option<NonZeroU32>,
    pub made: Vec<Made<Request>>,
}

/// One take, or why it cannot be used.
pub(crate) struct Made<Request> {
    pub number: u32,
    pub seed: u64,
    pub request: Request,
    pub clips: Result<Vec<Clip>, String>,
}

impl<Request: Serialize> Takes<'_, Request> {
    /// Writes every take, and the chosen one under the names that `files` gives its
    /// clips. Returns the listening page, which has all of them.
    pub fn write(
        self,
        project: &Project,
        files: impl Fn(Vec<Clip>) -> Vec<(String, Clip)>,
        out: &mut dyn Write,
    ) -> Result<PathBuf, String> {
        let name = self.name;
        let chosen = self.made.iter().find(|take| match self.chosen {
            Some(number) => take.number == number.get(),
            None => take.clips.is_ok(),
        });
        let chosen = match (chosen, self.chosen) {
            (Some(take), _) => take,
            (None, Some(number)) => {
                return Err(format!(
                    "{name}: there is no take {number}; set `takes` to at least {number} and add \
                     it to the queue"
                ))
            }
            (None, None) => {
                let mut problems = self
                    .made
                    .iter()
                    .filter_map(|take| take.clips.as_ref().err());
                let problem = problems.next().map(String::as_str).unwrap_or_default();
                return Err(format!("{name}: no take can be used. {problem}"));
            }
        };
        let clips = chosen
            .clips
            .clone()
            .map_err(|err| format!("{name}, take {}: {err}", chosen.number))?;
        let folder = project.output(name)?;
        remove_earlier(&folder)?;
        let mut takes = Vec::new();
        for take in &self.made {
            let (sounds, problem) = match &take.clips {
                Ok(clips) => {
                    let clips = named(&format!("{TAKE_FILE}-{}", take.number), clips.clone());
                    let what = format!("{name}, take {},", take.number);
                    let sounds = write_clips(&folder, &what, self.looped, clips, out)?;
                    (sounds, None)
                }
                Err(problem) => (Vec::new(), Some(problem.clone())),
            };
            takes.push(Take {
                take: take.number,
                seed: take.seed,
                chosen: take.number == chosen.number,
                sounds,
                problem,
            });
        }
        let record = Record {
            asset: name,
            description: self.description,
            tool: self.tool,
            request: &chosen.request,
            units: self.units,
            sounds: Vec::new(),
            takes,
        };
        write(project, record, self.looped, files(clips), out)
    }
}

/// What the files of an asset's sounds and of its takes start with.
pub(crate) const SOUND_FILE: &str = "sound";
const TAKE_FILE: &str = "take";

/// `clips` with the names of their files.
pub(crate) fn named(start: &str, clips: Vec<Clip>) -> Vec<(String, Clip)> {
    let clips = clips.into_iter().enumerate();
    clips
        .map(|(index, clip)| (format!("{start}-{}.wav", index + 1), clip))
        .collect()
}

/// Removes the sounds of an earlier run from the asset's output `folder`, which may be
/// more than the new ones.
pub(crate) fn remove_earlier(folder: &Path) -> Result<(), String> {
    let failed = |err: std::io::Error| format!("cannot clean {}: {err}", folder.display());
    for entry in std::fs::read_dir(folder).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let numbers = name.strip_suffix(".wav").and_then(|name| {
            let sound = name.strip_prefix(SOUND_FILE);
            sound.or_else(|| name.strip_prefix(TAKE_FILE))
        });
        let ours = |numbers: &str| {
            numbers.starts_with('-') && numbers.chars().all(|c| c == '-' || c.is_ascii_digit())
        };
        if numbers.is_some_and(ours) {
            std::fs::remove_file(entry.path()).map_err(failed)?;
        }
    }
    Ok(())
}
