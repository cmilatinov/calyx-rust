//! The game `calyx_gen` writes to, and its asset files.
//!
//! ```text
//! <project>/asset_sources/<asset>.toml     what the developer wrote, tracked by git
//! <project>/assets/calyx_gen/<asset>/      what was made from it, ignored by git
//! ```

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use serde::de::{DeserializeOwned, Error};
use serde::{Deserialize, Deserializer, Serialize};

use crate::body::BodySettings;
use crate::character::CharacterSettings;
use crate::clip::ClipSettings;
use crate::person::PersonSettings;

/// The generated files' folder in a project's assets. `calyx_model_gen`
/// writes to and cleans `generated`, so it is not that one.
const OUTPUT: &str = "assets/calyx_gen";

/// What the names of the assets in it start with.
pub const ASSET_PREFIX: &str = "calyx_gen";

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
    /// What draws the concept images.
    #[serde(default)]
    pub painter: Painter,
    /// The developer's own concept image, a PNG or JPEG file whose path starts
    /// at the asset file. No image is generated then.
    pub image: Option<PathBuf>,
    /// How `model` makes a prop of it.
    pub model: Option<ModelSettings>,
    /// The person whose body is made from the concept image. The description is then the
    /// person, such as "sturdy old farmer in blue overalls".
    pub body: Option<BodySettings>,
    /// How `person` makes a person of it. The description is then only for
    /// the reader.
    pub person: Option<PersonSettings>,
    /// The clips that `character` joins. The description is then only for the reader.
    pub character: Option<CharacterSettings>,
    /// How `motion` makes a clip. The description is then only for the reader.
    pub motion: Option<ClipSettings>,
}

/// The `[model]` table of an asset file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelSettings {
    /// The longest side in meters.
    pub size: f64,
    /// The most triangles of the detailed level.
    #[serde(default = "three_thousand")]
    pub triangles: u32,
    /// Width and height of each texture, in pixels. When left out, the vibe's
    /// texture density decides, or 1024 without a vibe.
    pub texture: Option<u32>,
    /// How many levels of detail to make. Each has half the triangles of the
    /// one before.
    #[serde(default = "one_image")]
    pub lods: NonZeroU32,
    #[serde(default)]
    pub collider: Collider,
    /// The number of the concept image to use.
    #[serde(default = "one_image")]
    pub concept: NonZeroU32,
    /// The seed of the 3D generator. A broken prop is made again with the next.
    #[serde(default = "one")]
    pub seed: u32,
    #[serde(default)]
    pub generator: Generator,
    /// Degrees to lean the generated object back.
    #[serde(default)]
    pub tilt: f64,
}

/// What draws the concept images.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Painter {
    #[default]
    Flux2,
    Flux3,
}

/// What makes the 3D object.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Generator {
    #[default]
    Trellis2,
    Pixal3d,
}

/// The collider of a prop's prefab.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Collider {
    /// The convex hull of the mesh.
    #[default]
    Hull,
    /// A box as large as the mesh.
    Box,
}

fn three_thousand() -> u32 {
    3000
}

impl AssetFile {
    /// Where the developer's own concept image is, if there is one. `path` is
    /// the asset file.
    pub fn supplied(&self, path: &Path) -> Option<PathBuf> {
        let image = self.image.as_ref()?;
        Some(path.parent().unwrap_or(path).join(image))
    }

    /// The `[body]` table, once its values make sense. `path` is the asset file, for the
    /// error.
    pub fn body_settings(&self, path: &Path) -> Result<&BodySettings, String> {
        let settings = self
            .body
            .as_ref()
            .ok_or("it needs a [body] table with the height in meters")
            .and_then(|settings| settings.check().map(|()| settings));
        settings.map_err(|err| format!("{}: {err}", path.display()))
    }

    /// The `[model]` table, once its values make sense. `path` is the asset
    /// file, for the error.
    pub fn model_settings(&self, path: &Path) -> Result<&ModelSettings, String> {
        let settings = self
            .model
            .as_ref()
            .ok_or("it needs a [model] table with the size in meters")
            .and_then(|settings| settings.check().map(|()| settings));
        settings.map_err(|err| format!("{}: {err}", path.display()))
    }
}

impl ModelSettings {
    fn check(&self) -> Result<(), &'static str> {
        if !(self.size.is_finite() && self.size > 0.0) {
            return Err("size has to be more than 0 meters");
        }
        let good = |size: u32| size.is_power_of_two() && (64..=4096).contains(&size);
        if !self.texture.is_none_or(good) {
            return Err("texture has to be 64, 128, 256, 512, 1024, 2048 or 4096");
        }
        if !(-90.0..=90.0).contains(&self.tilt) {
            return Err("tilt has to be from -90 to 90 degrees");
        }
        // Fewer cannot follow a shape.
        if self.triangles.checked_shr(self.lods.get() - 1).unwrap_or(0) < 50 {
            return Err("the last level has less than 50 triangles");
        }
        Ok(())
    }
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
        // Blender and other tools run in folders of their own.
        let folder = std::path::absolute(folder)
            .map_err(|err| format!("cannot open {}: {err}", folder.display()))?;
        Ok(Self { folder })
    }

    /// The game's folder.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The folder of the asset files.
    pub fn sources(&self) -> PathBuf {
        self.folder.join("asset_sources")
    }

    /// The name of the asset whose file is at `path`: its path in
    /// [`Self::sources`] without extension, such as `props/crate`.
    pub fn name_of(&self, path: &Path) -> Result<String, String> {
        let sources = self.sources();
        let full = |path: &Path| {
            std::fs::canonicalize(path)
                .map_err(|err| format!("cannot open {}: {err}", path.display()))
        };
        Ok(full(path)?
            .strip_prefix(full(&sources)?)
            .map_err(|_| format!("{} is not in {}", path.display(), sources.display()))?
            .with_extension("")
            .iter()
            .map(|part| part.to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"))
    }

    /// Reads the asset file at `path`, whose fields are those of `T`, and gives
    /// its name too.
    pub fn asset<T: DeserializeOwned>(&self, path: &Path) -> Result<(String, T), String> {
        let name = self.name_of(path)?;
        let text = std::fs::read_to_string(path)
            .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        let asset = toml::from_str(&text).map_err(|err| format!("{}: {err}", path.display()))?;
        Ok((name, asset))
    }

    /// The folder of the files made for the asset called `name`, which may not
    /// exist yet.
    pub fn made(&self, name: &str) -> PathBuf {
        self.folder.join(OUTPUT).join(name)
    }

    /// The folder for the files made for the asset called `name`, created
    /// and ignored by git.
    pub fn output(&self, name: &str) -> Result<PathBuf, String> {
        let root = self.folder.join(OUTPUT);
        let folder = self.made(name);
        std::fs::create_dir_all(&folder)
            .map_err(|err| format!("cannot create {}: {err}", folder.display()))?;
        let ignore = root.join(".gitignore");
        std::fs::write(&ignore, "# Written by calyx_gen.\n*\n")
            .map_err(|err| format!("cannot write {}: {err}", ignore.display()))?;
        Ok(folder)
    }
}
