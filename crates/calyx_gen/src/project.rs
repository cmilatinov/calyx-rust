//! The game `calyx_gen` writes to, and its asset files.
//!
//! ```text
//! <project>/asset_sources/<asset>.toml     what the developer wrote, tracked by git
//! <project>/assets/calyx_gen/<asset>/      what was made from it, ignored by git
//! ```

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use serde::de::{DeserializeOwned, Error};
use serde::{Deserialize, Deserializer};

/// The generated files' folder in a project's assets. `calyx_model_gen`
/// writes to and cleans `generated`, so it is not that one.
const OUTPUT: &str = "assets/calyx_gen";

pub struct Project {
    folder: PathBuf,
}

/// One asset file: what to make.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetFile {
    /// The object in plain words, as it would follow "a single", such as
    /// "wooden supply crate with rope handles".
    #[serde(deserialize_with = "description")]
    pub description: String,
    /// The seed of the first image. Each further one adds 1.
    #[serde(default = "one")]
    pub seed: u32,
    /// How many concept images to make.
    #[serde(default = "one_image")]
    pub images: NonZeroU32,
}

/// Reads a description, which has to say something.
pub fn description<'de, D: Deserializer<'de>>(value: D) -> Result<String, D::Error> {
    let text = String::deserialize(value)?;
    if text.trim().is_empty() {
        return Err(D::Error::custom("the description is empty"));
    }
    Ok(text)
}

fn one() -> u32 {
    1
}

fn one_image() -> NonZeroU32 {
    NonZeroU32::MIN
}

impl Project {
    /// The project in `folder`, which has a `project.toml`.
    pub fn open(folder: &Path) -> Result<Self, String> {
        if !folder.join("project.toml").is_file() {
            return Err(format!("{} has no project.toml", folder.display()));
        }
        Ok(Self {
            folder: folder.to_path_buf(),
        })
    }

    /// Reads the asset file at `path`, whose fields are those of `T`. The
    /// asset's name is its path in the project's `asset_sources` folder without
    /// extension, such as `props/crate`.
    pub fn asset<T: DeserializeOwned>(&self, path: &Path) -> Result<(String, T), String> {
        let sources = self.folder.join("asset_sources");
        let full = |path: &Path| {
            std::fs::canonicalize(path)
                .map_err(|err| format!("cannot open {}: {err}", path.display()))
        };
        let name = full(path)?
            .strip_prefix(full(&sources)?)
            .map_err(|_| format!("{} is not in {}", path.display(), sources.display()))?
            .with_extension("")
            .iter()
            .map(|part| part.to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let text = std::fs::read_to_string(path)
            .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        let asset = toml::from_str(&text).map_err(|err| format!("{}: {err}", path.display()))?;
        Ok((name, asset))
    }

    /// The folder for the files made for the asset called `name`, created
    /// and ignored by git.
    pub fn output(&self, name: &str) -> Result<PathBuf, String> {
        let root = self.folder.join(OUTPUT);
        let folder = root.join(name);
        std::fs::create_dir_all(&folder)
            .map_err(|err| format!("cannot create {}: {err}", folder.display()))?;
        let ignore = root.join(".gitignore");
        std::fs::write(&ignore, "# Written by calyx_gen.\n*\n")
            .map_err(|err| format!("cannot write {}: {err}", ignore.display()))?;
        Ok(folder)
    }
}
