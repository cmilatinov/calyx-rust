//! What the editor remembers from one time to the next, such as whether the game is muted
//! and where its window was, by name in a file of the editor's per-user folder.

use std::io::ErrorKind;
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{Map, Value};

mod window_place;

pub(crate) use self::window_place::WindowPlace;

const FILE_NAME: &str = "options.json";

/// Whether the user turned vertical sync off for the editor's window. The window is
/// opened with it, so a change counts from the next start.
pub(crate) const VSYNC_OFF_OPTION: &str = "vertical sync off";

/// The file with the options.
///
/// Several editors can be open on it. An editor writes only the options that it changed
/// itself, into the file as it is by then. Two editors that write in the same instant can
/// still lose a change of one of them, as nothing locks the file.
pub(crate) struct OptionsFile {
    /// `None` when the system has no folder for it.
    path: Option<PathBuf>,
    /// The options as this editor last read or wrote them.
    last: Map<String, Value>,
}

impl OptionsFile {
    /// The file in `folder`.
    pub(crate) fn open(folder: Option<PathBuf>) -> Self {
        let mut file = Self {
            path: folder.map(|folder| folder.join(FILE_NAME)),
            last: Map::new(),
        };
        file.last = file.contents().unwrap_or_else(|error| {
            log::warn!("Could not read the editor's options: {error}");
            Map::new()
        });
        file
    }

    /// The option `name`. One that the file does not have yet can be in eframe's `storage`,
    /// where the editor kept the options before.
    pub(crate) fn read<T: Default + Serialize + DeserializeOwned>(
        &mut self,
        name: &str,
        storage: Option<&dyn eframe::Storage>,
    ) -> T {
        let stored = self.last.get(name).cloned();
        let stored = stored.and_then(|value| serde_json::from_value(value).ok());
        let value = stored
            .or_else(|| eframe::get_value(storage?, name))
            .unwrap_or_default();
        self.last.insert(name.to_owned(), to_value(&value));
        value
    }

    /// Writes the option `name` if this editor changed it since the last time. A file that
    /// cannot be read stays as it is, and the next call tries again.
    pub(crate) fn store<T: Serialize>(&mut self, name: &str, value: &T) {
        let value = to_value(value);
        let Some(path) = &self.path else {
            return;
        };
        if self.last.get(name) == Some(&value) {
            return;
        }
        let written = self.contents().and_then(|mut options| {
            options.insert(name.to_owned(), value.clone());
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            std::fs::write(path, serde_json::to_string_pretty(&options)?)
        });
        match written {
            Ok(()) => {
                self.last.insert(name.to_owned(), value);
            }
            Err(error) => log::warn!("Could not save the option \"{name}\": {error}"),
        }
    }

    /// The option `name` as the file has it now, also when another editor wrote it.
    fn current<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        let options = self.contents().ok()?;
        serde_json::from_value(options.get(name)?.clone()).ok()
    }

    /// The options that the file has now.
    fn contents(&self) -> std::io::Result<Map<String, Value>> {
        let Some(path) = &self.path else {
            return Ok(Map::new());
        };
        match std::fs::read_to_string(path) {
            Ok(text) if text.is_empty() => Ok(Map::new()),
            Ok(text) => Ok(serde_json::from_str(&text)?),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Map::new()),
            Err(error) => Err(error),
        }
    }
}

fn to_value(value: &impl Serialize) -> Value {
    serde_json::to_value(value).unwrap_or_default()
}

#[cfg(test)]
mod tests;
