//! The project file, `project.toml`: its schema, loading and saving, and
//! project scaffolding. Every reader and writer of the file goes through
//! [`Project`]: the editor for its project metadata and inspector settings,
//! and the engine runtime for the player's startup scene and window.
//! [`package`] has the manifest of a packaged game.

pub mod package;

use std::error::Error;
use std::fs;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tinytemplate::TinyTemplate;
use uuid::Uuid;

/// File name of the project file at a project's root directory.
pub const PROJECT_FILE_NAME: &str = "project.toml";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    // Defaulted so a runtime can read a project file that only sets its
    // runtime settings.
    #[serde(default)]
    name: String,
    #[serde(default)]
    creation_date: String,
    /// The scene the standalone player starts in, relative to the project
    /// root or absolute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    startup_scene: Option<PathBuf>,
    /// The game's executable name, without an extension. Read it through
    /// [`Project::executable_name`], which has a default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    executable_name: Option<String>,
    /// The width in pixels of the largest sky a package holds. Read it through
    /// [`Project::max_sky_width`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_sky_width: Option<u32>,
    /// The game's Steam app ID. The player does not start Steam without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    steam_app_id: Option<u32>,
    /// Assets a package holds although nothing in it refers to them, by name.
    /// A name that ends in `/` is a folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    extra_assets: Vec<String>,
    /// Whether packaging leaves out the project's unused assets, as it always
    /// does the engine's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    leave_out_unused_assets: bool,
    /// Written with its defaults so new projects show the runtime settings.
    #[serde(default)]
    runtime: RuntimeSettings,
    #[serde(default, skip_serializing_if = "InspectorSettings::is_empty")]
    inspector: InspectorSettings,
    #[serde(skip)]
    root_directory: PathBuf,
}

/// Runtime defaults that belong to a project rather than a particular
/// player, under `[runtime]`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RuntimeSettings {
    pub window: WindowSettings,
    pub volume: VolumeSettings,
}

/// The volume each group of sounds starts at, in percent, under
/// `[runtime.volume]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VolumeSettings {
    /// Everything, on top of its group's volume.
    pub master: u8,
    pub music: u8,
    pub effects: u8,
    pub ui: u8,
}

impl Default for VolumeSettings {
    fn default() -> Self {
        Self {
            master: 100,
            music: 100,
            effects: 100,
            ui: 100,
        }
    }
}

/// The game's window, under `[runtime.window]`: its title, its size, in
/// logical points, and its icon.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowSettings {
    /// The window's title. Read it through [`Project::title`], which has a
    /// default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub width: u32,
    pub height: u32,
    /// An image file for the window's icon, relative to the project root. The
    /// player shows the Calyx icon when it is unset or cannot be loaded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<PathBuf>,
}

impl Default for WindowSettings {
    fn default() -> Self {
        Self {
            title: None,
            width: 1280,
            height: 720,
            icon: None,
        }
    }
}

impl WindowSettings {
    /// Returns `(width, height)` when neither dimension is zero.
    pub fn non_zero_size(&self) -> Option<(u32, u32)> {
        (self.width != 0 && self.height != 0).then_some((self.width, self.height))
    }

    /// Returns the window size, or the default size when a dimension is
    /// zero, since a window cannot open collapsed.
    pub fn size_or_default(&self) -> (u32, u32) {
        self.non_zero_size().unwrap_or_else(|| {
            let default = Self::default();
            (default.width, default.height)
        })
    }
}

/// The editor inspector's settings, under `[inspector]`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InspectorSettings {
    /// The components the game object inspector shows first, in order.
    /// `None` leaves the editor's defaults; a list, even an empty one,
    /// replaces them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<Vec<PinnedComponent>>,
}

impl InspectorSettings {
    fn is_empty(&self) -> bool {
        self.pinned.is_none()
    }
}

/// A component type pinned to the top of the inspector.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedComponent {
    /// The component's type UUID.
    pub uuid: Uuid,
    /// The component's display name, only there to make the file readable.
    pub name: String,
}

/// The parts of a project's `Cargo.toml` that name its library.
#[derive(Deserialize)]
struct CargoManifest {
    package: Option<CargoPackage>,
    lib: Option<CargoLib>,
}

#[derive(Deserialize)]
struct CargoPackage {
    name: String,
}

#[derive(Deserialize)]
struct CargoLib {
    name: Option<String>,
}

/// The crate name of the library `cargo_manifest`, the text of a
/// `Cargo.toml`, builds: its `[lib]` name, or else its package name, with
/// hyphens turned into underscores as Cargo does. Falls back to
/// `project_name` when the manifest is missing or names neither.
fn lib_target_name(cargo_manifest: Option<&str>, project_name: &str) -> String {
    let manifest = cargo_manifest.and_then(|text| toml::from_str::<CargoManifest>(text).ok());
    let name = manifest.and_then(|manifest| {
        manifest
            .lib
            .and_then(|lib| lib.name)
            .or_else(|| manifest.package.map(|package| package.name))
    });
    name.as_deref().unwrap_or(project_name).replace('-', "_")
}

/// Characters Windows forbids in a file name, besides control characters.
const FORBIDDEN_IN_FILE_NAMES: &str = "<>:\"/\\|?*";

fn forbidden_in_file_names(c: char) -> bool {
    c.is_control() || FORBIDDEN_IN_FILE_NAMES.contains(c)
}

/// `name` as the name of an executable without its extension: without the
/// characters Windows forbids, trailing dots and spaces, which Windows drops,
/// or a typed `.exe`. `None` when nothing is left.
fn clean_executable_name(name: &str) -> Option<String> {
    let name = name.replace(forbidden_in_file_names, "");
    let trim = |name: &str| name.trim_start().trim_end_matches([' ', '.']).to_owned();
    let mut name = trim(&name);
    while let Some(stem) = name.len().checked_sub(4).and_then(|end| {
        let extension = name.get(end..)?;
        extension.eq_ignore_ascii_case(".exe").then(|| &name[..end])
    }) {
        name = trim(stem);
    }
    (!name.is_empty()).then_some(name)
}

/// `title` in Pascal case: its words joined, each starting with a capital
/// and otherwise as written. Spaces, hyphens, underscores and the characters
/// Windows forbids in file names separate words.
fn pascal_case(title: &str) -> String {
    title
        .split(|c: char| c.is_whitespace() || c == '-' || c == '_' || forbidden_in_file_names(c))
        .flat_map(|word| {
            let mut chars = word.chars();
            let first = chars.next().into_iter().flat_map(char::to_uppercase);
            first.chain(chars)
        })
        .collect()
}

/// `text` without surrounding spaces, or `None` when nothing is left.
fn non_blank(text: &str) -> Option<&str> {
    let text = text.trim();
    (!text.is_empty()).then_some(text)
}

#[derive(Debug, Serialize)]
struct TemplateContext {
    project_name: String,
    /// The library's crate name, as Rust code names it.
    crate_name: String,
}

/// The player binary's source, which only calls the engine's player.
const PLAYER_TEMPLATE: &str = include_str!("../assets/game.template");

/// The files of a new project that come from a template, relative to its
/// root.
const TEMPLATES: [(&str, &str); 3] = [
    ("Cargo.toml", include_str!("../assets/cargo.template")),
    ("assets/lib.rs", include_str!("../assets/lib.template")),
    ("src/game.rs", PLAYER_TEMPLATE),
];

/// The files a new project copies from this repository, so it builds the
/// engine with the same toolchain and flags.
const BUILD_FILES: [(&str, &str); 2] = [
    (
        "rust-toolchain.toml",
        include_str!("../../../rust-toolchain.toml"),
    ),
    (
        ".cargo/config.toml",
        include_str!("../../../.cargo/config.toml"),
    ),
];

impl Project {
    /// Creates a project named `name`, which must be a valid Cargo package
    /// name, in its own folder under `folder` or the working directory. It
    /// builds a project assembly and a player binary.
    pub fn generate(name: String, folder: Option<String>) -> Self {
        // Check first that the templates parse so the function fails before creating any folders
        let mut tt = TinyTemplate::new();
        for (file, template) in TEMPLATES {
            tt.add_template(file, template)
                .expect("Unable to parse a project template.");
        }

        let base_directory = match folder {
            Some(curr_folder) => Path::new(&curr_folder).to_path_buf(),
            None => Path::new(".").to_path_buf(),
        };

        // Create folders if they're missing
        let project_directory = base_directory.join(&name);
        for folder in ["assets", "src", ".cargo"] {
            fs::create_dir_all(project_directory.join(folder))
                .expect("Unable to create a project directory.");
        }

        let project = Project {
            name,
            creation_date: Utc::now().to_rfc3339(),
            startup_scene: None,
            executable_name: None,
            max_sky_width: None,
            steam_app_id: None,
            extra_assets: Vec::new(),
            leave_out_unused_assets: false,
            runtime: RuntimeSettings::default(),
            inspector: InspectorSettings::default(),
            root_directory: project_directory,
        };

        let toml_string = toml::to_string(&project).expect("Failed to serialize to TOML");
        let toml_path = project.root_directory.join(PROJECT_FILE_NAME);
        let mut file = File::create(toml_path).expect("Failed to create TOML file");

        file.write_all(toml_string.as_bytes())
            .expect("Failed to write to TOML file");

        let context = TemplateContext {
            project_name: project.name.clone(),
            crate_name: project.name.replace('-', "_"),
        };
        for (file, _) in TEMPLATES {
            let content = tt
                .render(file, &context)
                .expect("Unable to apply a project template.");
            fs::write(project.root_directory.join(file), content)
                .expect("Unable to write a project file.");
        }
        for (file, content) in BUILD_FILES {
            fs::write(project.root_directory.join(file), content)
                .expect("Unable to write a project file.");
        }

        project
    }

    /// Reads the project file of the project rooted at `root_directory`.
    pub fn load(root_directory: impl Into<PathBuf>) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let root_directory = root_directory.into();
        let path = root_directory.join(PROJECT_FILE_NAME);
        let manifest = fs::read_to_string(&path).map_err(|error| {
            format!("Failed to read project file '{}': {error}", path.display())
        })?;
        Self::from_manifest(root_directory, &manifest)
    }

    /// Parses `manifest`, the text of a project file, as the project rooted
    /// at `root_directory`.
    pub fn from_manifest(
        root_directory: impl Into<PathBuf>,
        manifest: &str,
    ) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let mut project: Project = toml::from_str(manifest)
            .map_err(|error| format!("Failed to parse project file: {error}"))?;
        project.root_directory = root_directory.into();
        Ok(project)
    }

    /// Writes the project back to its `project.toml`.
    pub fn save(&self) -> Result<(), Box<dyn Error + Send + Sync>> {
        let toml_string = toml::to_string(self)
            .map_err(|e| format!("Failed to serialize project file 'project.toml': {e}"))?;
        fs::write(self.root_directory.join(PROJECT_FILE_NAME), toml_string)
            .map_err(|e| format!("Failed to write project file 'project.toml': {e}"))?;
        Ok(())
    }

    /// Writes the project's inspector settings into its `project.toml`,
    /// keeping every other setting the file holds now, edits made outside
    /// the editor included.
    pub fn save_inspector(&self) -> Result<(), Box<dyn Error + Send + Sync>> {
        let mut on_disk = Self::load(self.root_directory.clone())?;
        on_disk.inspector = self.inspector.clone();
        on_disk.save()
    }

    /// Takes the title, executable name, icon, window size, startup scene,
    /// maximum sky width, volumes and packaged assets from `edited` and writes
    /// them into the project's `project.toml`, keeping every other setting as
    /// [`Self::save_inspector`] does. A blank title and executable name are saved
    /// as unset, the executable name without `.exe` or characters Windows
    /// forbids, and the extra assets without blank ones.
    pub fn save_settings(&mut self, edited: &Project) -> Result<(), Box<dyn Error + Send + Sync>> {
        let mut on_disk = Self::load(self.root_directory.clone())?;
        on_disk.startup_scene = edited.startup_scene.clone();
        on_disk.executable_name = edited
            .executable_name
            .as_deref()
            .and_then(clean_executable_name);
        on_disk.max_sky_width = edited.max_sky_width();
        on_disk.runtime.window = edited.runtime.window.clone();
        on_disk.runtime.volume = edited.runtime.volume;
        let title = on_disk.runtime.window.title.take();
        on_disk.runtime.window.title = title.as_deref().and_then(non_blank).map(Into::into);
        let extra_assets = edited.extra_assets.iter();
        on_disk.extra_assets = extra_assets
            .filter_map(|name| non_blank(name).map(Into::into))
            .collect();
        on_disk.leave_out_unused_assets = edited.leave_out_unused_assets;
        on_disk.save()?;

        self.startup_scene = on_disk.startup_scene;
        self.executable_name = on_disk.executable_name;
        self.max_sky_width = on_disk.max_sky_width;
        self.runtime = on_disk.runtime;
        self.extra_assets = on_disk.extra_assets;
        self.leave_out_unused_assets = on_disk.leave_out_unused_assets;
        Ok(())
    }

    pub fn is_valid(&self) -> bool {
        self.root_directory.exists()
            && self.assets_directory().exists()
            && self.root_directory.join(PROJECT_FILE_NAME).exists()
            && self.root_directory.join("Cargo.toml").exists()
            && self.assets_directory().join("lib.rs").exists()
    }
}

impl Project {
    pub fn name(&self) -> &String {
        &self.name
    }

    pub fn creation_date(&self) -> &String {
        &self.creation_date
    }

    pub fn root_directory(&self) -> &PathBuf {
        &self.root_directory
    }

    /// The crate name of the project assembly, which names the library file
    /// Cargo writes: the `[lib]` name in the project's `Cargo.toml`, or else
    /// its package name, with hyphens turned into underscores. A project
    /// named `lobster-tank` builds `lobster_tank.dll`.
    pub fn assembly_lib_name(&self) -> String {
        let manifest = fs::read_to_string(self.root_directory.join("Cargo.toml")).ok();
        lib_target_name(manifest.as_deref(), &self.name)
    }

    /// The source of a player binary for this project, as [`Self::generate`]
    /// writes it.
    pub fn player_source(&self) -> String {
        let mut tt = TinyTemplate::new();
        let context = TemplateContext {
            project_name: self.name.clone(),
            crate_name: self.assembly_lib_name(),
        };
        tt.add_template("player", PLAYER_TEMPLATE)
            .and_then(|()| tt.render("player", &context))
            .expect("Unable to apply a project template.")
    }

    pub fn assets_directory(&self) -> PathBuf {
        self.root_directory.join("assets")
    }

    /// The title of the game's window: the configured one, or else the
    /// project's name.
    pub fn title(&self) -> &str {
        let title = self.runtime.window.title.as_deref();
        title.and_then(non_blank).unwrap_or(&self.name)
    }

    /// The name of the game's executable, without an extension: the
    /// configured one, or else the title in Pascal case. "My Game" gives
    /// `MyGame`. A title with no usable character gives `Game`.
    pub fn executable_name(&self) -> String {
        self.executable_name
            .as_deref()
            .and_then(clean_executable_name)
            .or_else(|| clean_executable_name(&pascal_case(self.title())))
            .unwrap_or_else(|| "Game".into())
    }

    /// The configured executable name, which [`Self::save_settings`] cleans.
    pub fn executable_name_mut(&mut self) -> &mut Option<String> {
        &mut self.executable_name
    }

    /// The game's Steam app ID, when it has one.
    pub fn steam_app_id(&self) -> Option<u32> {
        self.steam_app_id
    }

    /// The names of the assets a package holds although nothing in it refers
    /// to them, such as those code loads by name. A name that ends in `/` is a
    /// folder.
    pub fn extra_assets(&self) -> &[String] {
        &self.extra_assets
    }

    pub fn extra_assets_mut(&mut self) -> &mut Vec<String> {
        &mut self.extra_assets
    }

    /// Whether packaging leaves out the project's unused assets, as it always
    /// does the engine's.
    pub fn leave_out_unused_assets(&self) -> bool {
        self.leave_out_unused_assets
    }

    pub fn leave_out_unused_assets_mut(&mut self) -> &mut bool {
        &mut self.leave_out_unused_assets
    }

    /// The configured startup scene, relative to the project root or
    /// absolute.
    pub fn startup_scene_mut(&mut self) -> &mut Option<PathBuf> {
        &mut self.startup_scene
    }

    /// Returns the configured startup scene as an absolute path, resolving a
    /// relative entry against the project root.
    pub fn startup_scene_path(&self) -> Option<PathBuf> {
        self.startup_scene
            .as_ref()
            .map(|scene| self.resolve_path(scene))
    }

    /// Returns `path` as an absolute path, resolving a relative one against
    /// the project root.
    pub fn resolve_path(&self, path: impl AsRef<Path>) -> PathBuf {
        let path = path.as_ref();
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.root_directory.join(path)
        }
    }

    pub fn runtime(&self) -> &RuntimeSettings {
        &self.runtime
    }

    pub fn window(&self) -> &WindowSettings {
        &self.runtime.window
    }

    pub fn volume_mut(&mut self) -> &mut VolumeSettings {
        &mut self.runtime.volume
    }

    pub fn window_mut(&mut self) -> &mut WindowSettings {
        &mut self.runtime.window
    }

    /// The width in pixels above which packaging scales a sky down to it. It is
    /// `None`, no limit, when unset or zero.
    pub fn max_sky_width(&self) -> Option<u32> {
        self.max_sky_width.filter(|width| *width != 0)
    }

    pub fn max_sky_width_mut(&mut self) -> &mut Option<u32> {
        &mut self.max_sky_width
    }

    pub fn inspector(&self) -> &InspectorSettings {
        &self.inspector
    }

    pub fn inspector_mut(&mut self) -> &mut InspectorSettings {
        &mut self.inspector
    }
}

#[cfg(test)]
mod tests;
