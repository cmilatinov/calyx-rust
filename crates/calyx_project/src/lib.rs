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

#[derive(Debug, Serialize, Deserialize)]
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
}

/// The game's window, under `[runtime.window]`: its size, in logical
/// points, and its icon.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowSettings {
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

#[derive(Debug, Serialize)]
struct TemplateContext {
    project_name: String,
    /// The library's crate name, as Rust code names it.
    crate_name: String,
}

/// The files of a new project that come from a template, relative to its
/// root.
const TEMPLATES: [(&str, &str); 3] = [
    ("Cargo.toml", include_str!("../assets/cargo.template")),
    ("assets/lib.rs", include_str!("../assets/lib.template")),
    ("src/game.rs", include_str!("../assets/game.template")),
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

    pub fn assets_directory(&self) -> PathBuf {
        self.root_directory.join("assets")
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

    pub fn inspector(&self) -> &InspectorSettings {
        &self.inspector
    }

    pub fn inspector_mut(&mut self) -> &mut InspectorSettings {
        &mut self.inspector
    }
}

#[cfg(test)]
mod tests;
