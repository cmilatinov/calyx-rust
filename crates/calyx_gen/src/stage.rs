//! Finished stages, kept in the Calyx Tools folder so that a later run does
//! not repeat minutes of GPU work.
//!
//! A stage's result is a folder named by the hash of everything that decides
//! it: `stages/<stage>/<hash>/`.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::hash;

pub struct Stages {
    root: PathBuf,
}

/// One stage with its settings, inputs and tool version.
pub struct Stage {
    folder: PathBuf,
    decides: String,
}

impl Stages {
    pub fn new(tools_root: &Path) -> Self {
        Self {
            root: tools_root.join("stages"),
        }
    }

    /// The stage called `name` whose result is decided by `decides`.
    pub fn stage(&self, name: &str, decides: &impl Serialize) -> Stage {
        let decides = serde_json::to_string_pretty(decides).expect("stage settings serialize");
        Stage {
            folder: self
                .root
                .join(name)
                .join(hash::of_bytes(decides.as_bytes())),
            decides,
        }
    }
}

impl Stage {
    /// The folder of its result, when it finished before.
    pub fn finished(&self) -> Option<PathBuf> {
        self.folder.is_dir().then(|| self.folder.clone())
    }

    /// Runs `make` on a folder to fill, and keeps the folder when it
    /// succeeds. A run that fails or is killed leaves no result. Two processes
    /// must not run one stage at the same time, which the GPU lock ensures.
    pub fn run(&self, make: impl FnOnce(&Path) -> Result<(), String>) -> Result<PathBuf, String> {
        let partial = self.folder.with_extension("partial");
        let failed = |err| format!("cannot write {}: {err}", partial.display());
        if partial.exists() {
            std::fs::remove_dir_all(&partial).map_err(failed)?;
        }
        std::fs::create_dir_all(&partial).map_err(failed)?;
        std::fs::write(partial.join("settings.json"), &self.decides).map_err(failed)?;
        make(&partial)?;
        std::fs::rename(&partial, &self.folder).map_err(failed)?;
        Ok(self.folder.clone())
    }
}
