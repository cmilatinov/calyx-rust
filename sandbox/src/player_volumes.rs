//! The volumes the player chose, in a file of their own that outlives the
//! game.
use std::path::{Path, PathBuf};

use calyx_engine::audio::Volumes;
use serde::{Deserialize, Serialize};

/// The file, in percent. Every volume must be there, so that a damaged file
/// does not mix the player's volumes with defaults that are not the project's.
#[derive(Serialize, Deserialize)]
struct SavedVolumes {
    master: u8,
    music: u8,
    effects: u8,
    ui: u8,
}

/// Where the volumes of whoever runs the game are, or `None` on a system
/// without a folder for settings.
pub(crate) fn volumes_file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("Tank Arena").join("volumes.toml"))
}

/// The volumes in `file`, or `None` when it is missing or damaged.
pub(crate) fn load(file: &Path) -> Option<Volumes> {
    let text = std::fs::read_to_string(file).ok()?;
    let saved = match toml::from_str::<SavedVolumes>(&text) {
        Ok(saved) => saved,
        Err(error) => {
            log::warn!("Ignoring the volumes in {}: {error}", file.display());
            return None;
        }
    };
    let factor = |percent: u8| f32::from(percent.min(100)) / 100.0;
    Some(Volumes {
        master: factor(saved.master),
        music: factor(saved.music),
        effects: factor(saved.effects),
        ui: factor(saved.ui),
    })
}

pub(crate) fn save(file: &Path, volumes: Volumes) {
    let percent = |factor: f32| (factor * 100.0).round() as u8;
    let saved = SavedVolumes {
        master: percent(volumes.master),
        music: percent(volumes.music),
        effects: percent(volumes.effects),
        ui: percent(volumes.ui),
    };
    let write = || -> Result<(), Box<dyn std::error::Error>> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        Ok(std::fs::write(file, toml::to_string(&saved)?)?)
    };
    if let Err(error) = write() {
        log::warn!("Cannot save the volumes to {}: {error}", file.display());
    }
}

#[cfg(test)]
pub(crate) mod tests;
