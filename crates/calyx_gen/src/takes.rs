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

impl<Request> Made<Request> {
    fn clips(&self) -> Result<&[Clip], &str> {
        self.clips.as_deref().map_err(String::as_str)
    }
}

/// Refuses a choice that is none of the `takes`.
pub(crate) fn check_choice(chosen: Option<NonZeroU32>, takes: NonZeroU32) -> Result<(), String> {
    match chosen {
        Some(number) if number > takes => Err(format!(
            "there is no take {number}; set `takes` to at least {number}"
        )),
        _ => Ok(()),
    }
}

impl<Request: Serialize> Takes<'_, Request> {
    /// Writes every take, and the chosen one under the names that `files` gives its
    /// clips. Returns the listening page, which has all of them, also when the chosen one
    /// cannot be used and this is an error.
    pub fn write(
        self,
        project: &Project,
        files: impl Fn(Vec<Clip>) -> Vec<(String, Clip)>,
        out: &mut dyn Write,
    ) -> Result<PathBuf, String> {
        let name = self.name;
        let first = self
            .made
            .first()
            .ok_or_else(|| format!("{name}: there are no takes"))?;
        let chosen = self.chosen();
        let folder = project.output(name)?;
        remove_earlier(&folder, TAKE_FILE)?;
        // The game keeps what it plays until there is something in its place.
        if chosen.is_ok() {
            remove_earlier(&folder, SOUND_FILE)?;
        }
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
                chosen: chosen
                    .as_ref()
                    .is_ok_and(|(it, _)| it.number == take.number),
                sounds,
                problem,
            });
        }
        let record = Record {
            asset: name,
            description: self.description,
            tool: self.tool,
            request: chosen
                .as_ref()
                .map_or(&first.request, |(it, _)| &it.request),
            units: self.units,
            sounds: Vec::new(),
            takes,
        };
        let (clips, problem) = match &chosen {
            Ok((_, clips)) => (files(clips.to_vec()), None),
            Err(problem) => (Vec::new(), Some(problem)),
        };
        let page = write(project, record, self.looped, clips, out)?;
        problem.map_or(Ok(page), |problem| Err(problem.clone()))
    }

    /// The take that the game plays, with its clips.
    fn chosen(&self) -> Result<(&Made<Request>, &[Clip]), String> {
        let name = self.name;
        let Some(number) = self.chosen else {
            let usable = |take| Some((take, Made::clips(take).ok()?));
            return self.made.iter().find_map(usable).ok_or_else(|| {
                let mut problems = self.made.iter().filter_map(|take| take.clips().err());
                let problem = problems.next().unwrap_or_default();
                format!("{name}: no take can be used. {problem}")
            });
        };
        let take = self.made.iter().find(|take| take.number == number.get());
        let take = take.ok_or_else(|| {
            format!("{name}: take {number} is not made yet; add the asset to the queue")
        })?;
        let clips = take.clips();
        clips
            .map(|clips| (take, clips))
            .map_err(|problem| format!("{name}, take {number}: {problem}"))
    }
}

/// What the files of an asset's sounds and of its takes start with.
pub(crate) const SOUND_FILE: &str = "sound";
pub(crate) const TAKE_FILE: &str = "take";

/// `clips` with the names of their files.
pub(crate) fn named(start: &str, clips: Vec<Clip>) -> Vec<(String, Clip)> {
    let clips = clips.into_iter().enumerate();
    clips
        .map(|(index, clip)| (format!("{start}-{}.wav", index + 1), clip))
        .collect()
}

/// Removes the sounds of an earlier run, whose names begin with `start`, from the asset's
/// output `folder`. They may be more than the new ones.
pub(crate) fn remove_earlier(folder: &Path, start: &str) -> Result<(), String> {
    let failed = |err: std::io::Error| format!("cannot clean {}: {err}", folder.display());
    for entry in std::fs::read_dir(folder).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let name = name.strip_suffix(".wav");
        let numbers = name.and_then(|name| name.strip_prefix(start));
        let ours = |numbers: &str| {
            numbers.starts_with('-') && numbers.chars().all(|c| c == '-' || c.is_ascii_digit())
        };
        if numbers.is_some_and(ours) {
            std::fs::remove_file(entry.path()).map_err(failed)?;
        }
    }
    Ok(())
}
