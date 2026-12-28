//! Packages a project's game into a folder that runs on another Windows PC,
//! without Rust, a C++ runtime or a calyx-rust checkout. See
//! `docs/design/project/standalone-player.md` for what the folder holds.
//!
//! [`package_project`] blocks for the length of a release build, so callers
//! run it on the background executor.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use calyx_engine::assets::texture::Texture;
use calyx_engine::assets::{engine_assets_directory, pack_assets, Asset, AssetSelection};
use calyx_engine::render::RenderContext;
use calyx_engine::scene::Scene;
use calyx_project::package::{BuildKind, PackageManifest, ASSETS_FILE_NAME};
use calyx_project::{Project, PROJECT_FILE_NAME};
use uuid::Uuid;

mod icon;
mod player_build;

use player_build::{BuiltPlayer, STEAM_DLL};

/// The folder of a project that holds its packages unless another output
/// folder is given.
const PACKAGES_FOLDER: &str = "dist";

/// Why a package cannot be made while another one is. Two at once could
/// write the same folder.
pub(crate) const ALREADY_PACKAGING: &str = "A package is already being made.";

/// Where `project` is packaged unless another output folder is given:
/// `dist/<executable name>-release` or `-debug` in the project.
pub(crate) fn default_output(project: &Project, build: BuildKind) -> PathBuf {
    let kind = match build {
        BuildKind::Release => "release",
        BuildKind::Debug => "debug",
    };
    project
        .root_directory()
        .join(PACKAGES_FOLDER)
        .join(format!("{}-{kind}", project.executable_name()))
}

/// A finished package.
#[derive(Debug)]
pub(crate) struct Package {
    /// Its absolute path.
    pub(crate) folder: PathBuf,
    /// The names of the assets it does not hold because nothing uses them.
    pub(crate) left_out: Vec<String>,
}

/// Builds the player of the project in `project_directory` and packages it
/// into `output`, or into [`default_output`].
///
/// It reads the project as saved on disk. It replaces `output` only when that
/// is missing, empty or a package, and only once the new package is complete:
/// after an error the folder is as it was. Models are imported through
/// `render_context`, as [`pack_assets`] says.
pub(crate) fn package_project(
    render_context: &Arc<RenderContext>,
    project_directory: &Path,
    output: Option<&Path>,
    build: BuildKind,
) -> Result<Package, String> {
    if !cfg!(all(
        any(windows, target_os = "linux"),
        target_arch = "x86_64"
    )) {
        return Err("Packaging works only on 64-bit Windows and Linux.".to_owned());
    }
    package_with(
        render_context,
        project_directory,
        output,
        build,
        &engine_assets_directory(),
        player_build::build_player,
    )
}

/// [`package_project`] with the asset root `engine_assets` and the player
/// `build_player` returns when given the resource file of its icon.
fn package_with(
    render_context: &Arc<RenderContext>,
    project_directory: &Path,
    output: Option<&Path>,
    build: BuildKind,
    engine_assets: &Path,
    build_player: impl FnOnce(&Project, &[u8]) -> Result<BuiltPlayer, String>,
) -> Result<Package, String> {
    let project_directory = dunce::canonicalize(project_directory)
        .map_err(|error| failed("open the project", project_directory, error))?;
    let project = Project::load(project_directory).map_err(|error| error.to_string())?;
    let output = match output {
        Some(output) => std::path::absolute(output)
            .map_err(|error| failed("resolve the output folder", output, error))?,
        None => default_output(&project, build),
    };
    check_outside_assets(&output, &project.assets_directory())?;
    check_replaceable(&output)?;
    let paths = PackagedPaths::of(&project)?;
    let icon = icon::icon_resource(&project)?;

    let player = build_player(&project, &icon)?;

    let parent = output
        .parent()
        .ok_or_else(|| format!("'{}' cannot be an output folder.", output.display()))?;
    fs::create_dir_all(parent).map_err(|error| failed("create", parent, error))?;
    if parent == project.root_directory().join(PACKAGES_FOLDER) {
        ignore_in_git(parent)?;
    }
    let staging = beside(&output, "partial");
    fs::create_dir(&staging).map_err(|error| failed("create", &staging, error))?;
    let result = assemble(&staging, &project, &paths, build, &player)
        .and_then(|()| {
            let assets = staging.join(ASSETS_FILE_NAME);
            pack_assets(
                &project.assets_directory(),
                engine_assets,
                &assets,
                &paths.selection(&project),
                project.max_sky_width(),
                render_context.clone(),
            )
            .map_err(|error| format!("Failed to pack the assets: {error}"))
        })
        .and_then(|left_out| swap_in(&staging, &output).map(|()| left_out));
    if result.is_err() {
        // This run created the folder, so nothing else can be in it.
        let _ = fs::remove_dir_all(&staging);
    }
    let left_out = result?;
    if !left_out.is_empty() {
        log::info!(
            "Left {} unused assets out of the package:\n{}",
            left_out.len(),
            left_out.join("\n")
        );
    }
    Ok(Package {
        folder: output,
        left_out,
    })
}

fn failed(action: &str, path: &Path, error: impl std::fmt::Display) -> String {
    format!("Failed to {action} '{}': {error}", path.display())
}

/// A new path next to `output`, on the same drive, so a folder there can be
/// renamed to and from `output`.
fn beside(output: &Path, purpose: &str) -> PathBuf {
    let name = output.file_name().unwrap_or_default().to_string_lossy();
    output.with_file_name(format!("{name}.{purpose}-{}", Uuid::new_v4().simple()))
}

/// Keeps the default packages folder out of git, whatever the project's own
/// `.gitignore` says.
fn ignore_in_git(packages: &Path) -> Result<(), String> {
    let path = packages.join(".gitignore");
    if path.exists() {
        return Ok(());
    }
    fs::write(&path, "*\n").map_err(|error| failed("write", &path, error))
}

/// Refuses an output folder in the project's assets, which would become part
/// of the game.
fn check_outside_assets(output: &Path, assets: &Path) -> Result<(), String> {
    let inside = output
        .ancestors()
        .filter_map(|folder| dunce::canonicalize(folder).ok())
        .any(|folder| dunce::canonicalize(assets).is_ok_and(|assets| folder == assets));
    if inside {
        return Err(format!(
            "The output folder '{}' is inside the project's assets. Choose another one.",
            output.display()
        ));
    }
    Ok(())
}

/// What is at an output path that a package may replace.
enum Replaceable {
    Nothing,
    EmptyFolder,
    Package,
}

/// Refuses an output folder that holds anything but a package.
fn check_replaceable(output: &Path) -> Result<Replaceable, String> {
    if fs::symlink_metadata(output).is_err() {
        return Ok(Replaceable::Nothing);
    }
    let mut entries = fs::read_dir(output)
        .map_err(|error| failed("read the output folder", output, error))?
        .peekable();
    if entries.peek().is_none() {
        return Ok(Replaceable::EmptyFolder);
    }
    if PackageManifest::load(output).is_ok() {
        return Ok(Replaceable::Package);
    }
    Err(format!(
        "The output folder '{}' is not empty and is not a package, so it was left as it is. \
         Choose another folder.",
        output.display()
    ))
}

/// The project's settings that name files, as the packaged `project.toml`
/// holds them.
struct PackagedPaths {
    startup_scene: PathBuf,
    icon: Option<PackagedIcon>,
}

enum PackagedIcon {
    /// Packed with the project's assets, from this path below the root.
    Asset(PathBuf),
    /// Not among the project's textures, so copied to the package's root under
    /// this name.
    Copied { source: PathBuf, name: PathBuf },
}

impl PackagedIcon {
    fn setting(&self) -> PathBuf {
        match self {
            PackagedIcon::Asset(path) => path.clone(),
            PackagedIcon::Copied { name, .. } => name.clone(),
        }
    }
}

impl PackagedPaths {
    fn of(project: &Project) -> Result<Self, String> {
        let scene = project.startup_scene_path().ok_or(
            "The project has no startup scene. Set one in the editor's settings, or as \
             `startup_scene` in project.toml.",
        )?;
        if !scene.is_file() {
            return Err(format!(
                "The startup scene '{}' does not exist.",
                scene.display()
            ));
        }
        let startup_scene = packaged_asset_path::<Scene>(project, &scene).ok_or_else(|| {
            format!(
                "The startup scene '{}' is not a scene in the project's assets, so the package \
                 would not contain it. Move it into '{}'.",
                scene.display(),
                project.assets_directory().display()
            )
        })?;

        let icon = match &project.window().icon {
            None => None,
            Some(icon) => {
                let source = project.resolve_path(icon);
                if !source.is_file() {
                    return Err(format!(
                        "The window icon '{}' does not exist.",
                        source.display()
                    ));
                }
                Some(match packaged_asset_path::<Texture>(project, &source) {
                    Some(path) => PackagedIcon::Asset(path),
                    None => {
                        let extension = source.extension().unwrap_or_default();
                        let name = Path::new("icon").with_extension(extension);
                        PackagedIcon::Copied { source, name }
                    }
                })
            }
        };
        Ok(Self {
            startup_scene,
            icon,
        })
    }

    /// What to pack: the assets these settings name and the `extra_assets` of
    /// `project`, with what they use.
    fn selection(&self, project: &Project) -> AssetSelection {
        let icon = match &self.icon {
            Some(PackagedIcon::Asset(path)) => Some(path),
            _ => None,
        };
        let settings = std::iter::once(&self.startup_scene).chain(icon);
        let names = settings.map(|path| {
            let path = path.strip_prefix("assets").unwrap_or(path);
            path.with_extension("").to_string_lossy().replace('\\', "/")
        });
        AssetSelection {
            used: names
                .chain(project.extra_assets().iter().cloned())
                .collect(),
            leave_out_project_assets: project.leave_out_unused_assets(),
        }
    }
}

/// `path` relative to the project's root, with forward slashes, when it is an
/// asset of type `A` in the project's assets, which are packed.
fn packaged_asset_path<A: Asset>(project: &Project, path: &Path) -> Option<PathBuf> {
    let extension = path.extension()?.to_str()?;
    if !A::file_extensions().contains(&extension) {
        return None;
    }
    let assets = dunce::canonicalize(project.assets_directory()).ok()?;
    let path = dunce::canonicalize(path).ok()?;
    let mut packaged = "assets".to_owned();
    for part in path.strip_prefix(assets).ok()? {
        packaged = format!("{packaged}/{}", part.to_str()?);
    }
    Some(PathBuf::from(packaged))
}

/// Fills the empty folder `staging` with the package, but for its assets.
fn assemble(
    staging: &Path,
    project: &Project,
    paths: &PackagedPaths,
    build: BuildKind,
    player: &BuiltPlayer,
) -> Result<(), String> {
    copy_file(
        &player.executable,
        &staging.join(format!("{}.exe", project.executable_name())),
    )?;
    if let Some(steam_dll) = &player.steam_dll {
        copy_file(steam_dll, &staging.join(STEAM_DLL))?;
    }
    if let Some(PackagedIcon::Copied { source, name }) = &paths.icon {
        copy_file(source, &staging.join(name))?;
    }

    let project_file = project.root_directory().join(PROJECT_FILE_NAME);
    let text =
        fs::read_to_string(&project_file).map_err(|error| failed("read", &project_file, error))?;
    let mut packaged = Project::from_manifest(staging, &text).map_err(|error| error.to_string())?;
    *packaged.startup_scene_mut() = Some(paths.startup_scene.clone());
    packaged.window_mut().icon = paths.icon.as_ref().map(PackagedIcon::setting);
    packaged.save().map_err(|error| error.to_string())?;

    PackageManifest { build }
        .save(staging)
        .map_err(|error| error.to_string())
}

fn copy_file(from: &Path, to: &Path) -> Result<(), String> {
    fs::copy(from, to)
        .map(drop)
        .map_err(|error| failed("copy", from, error))
}

/// Moves the finished package at `staging` to `output`, in place of what a
/// package may replace there. After an error `output` is as it was.
fn swap_in(staging: &Path, output: &Path) -> Result<(), String> {
    // Checked again, since the build took minutes.
    let replaced = check_replaceable(output)?;
    let in_the_way = |error| {
        format!(
            "Failed to replace '{}': {error}. Close the game if it runs from there.",
            output.display()
        )
    };
    let old = beside(output, "old");
    if !matches!(replaced, Replaceable::Nothing) {
        fs::rename(output, &old).map_err(in_the_way)?;
    }
    if let Err(error) = fs::rename(staging, output) {
        if !matches!(replaced, Replaceable::Nothing) {
            fs::rename(&old, output).map_err(|undo| {
                format!(
                    "Failed to move the new package to '{}': {error}. The previous one is now \
                     at '{}': {undo}",
                    output.display(),
                    old.display()
                )
            })?;
        }
        return Err(in_the_way(error));
    }
    let removed = match replaced {
        Replaceable::Nothing => Ok(()),
        Replaceable::EmptyFolder => fs::remove_dir(&old),
        Replaceable::Package => fs::remove_dir_all(&old),
    };
    if let Err(error) = removed {
        log::warn!(
            "The previous package is still at {}, since it could not be removed: {error}",
            old.display()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests;
