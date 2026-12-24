//! Building the project assembly: the cargo command, where its library
//! lands, and the queue that hands finished builds to the UI thread.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::SystemTime;

use super::shadow_copy::shadow_copy_assembly;

/// Builds the assembly of the project rooted at `root`, whose library crate
/// is `lib_name`, into `target_dir`, and shadow-copies the library it
/// produced.
///
/// Runs on a background worker; the UI thread loads the result.
pub(super) fn build_and_snapshot(
    root: &Path,
    lib_name: &str,
    target_dir: &Path,
) -> AssemblyBuildOutcome {
    let profile = assembly_profile();
    let args = cargo_build_args(profile, target_dir);
    let source = assembly_artifact_path(target_dir, profile, lib_name);
    match build_assembly(root, profile, &args, source) {
        AssemblyBuildOutcome::Built(source) => snapshot_built_assembly(source, lib_name),
        failed => failed,
    }
}

/// Result of one background assembly build, reported to the UI thread.
#[derive(Debug, PartialEq)]
pub(super) enum AssemblyBuildOutcome {
    /// The build succeeded; the path is a shadow copy of its library, taken
    /// before the worker is released so later builds cannot change it.
    Built(PathBuf),
    /// The build failed; the path is the previously built library, if any.
    Failed(PathBuf),
}

/// What the UI thread loads for a finished build.
#[derive(Debug, PartialEq)]
pub enum AssemblyLoad {
    /// A shadow copy taken by the build task, loaded as is.
    Snapshot(PathBuf),
    /// A previously built library, shadow-copied before loading.
    Source(PathBuf),
}

/// Hands finished background builds to the UI thread, one load per build.
pub(super) struct AssemblyBuildQueue {
    sender: Sender<AssemblyBuildOutcome>,
    receiver: Receiver<AssemblyBuildOutcome>,
}

impl AssemblyBuildQueue {
    pub(super) fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self { sender, receiver }
    }

    pub(super) fn reporter(&self) -> Sender<AssemblyBuildOutcome> {
        self.sender.clone()
    }

    /// Returns the library to load for the next finished build, if any.
    ///
    /// A failed build keeps the loaded assembly, and only falls back to the
    /// previous library when nothing is loaded yet and that library is not
    /// older than the editor.
    pub(super) fn next_load(&mut self, assembly_loaded: bool) -> Option<AssemblyLoad> {
        let outcome = self.receiver.try_recv().ok()?;
        match outcome {
            AssemblyBuildOutcome::Built(target) => Some(AssemblyLoad::Snapshot(target)),
            AssemblyBuildOutcome::Failed(source) if !assembly_loaded && source.exists() => {
                if predates_editor(&source) {
                    log::error!(
                        "Project assembly build failed and {} is older than the editor, so it \
                         may be built against another engine; leaving it unloaded",
                        source.display()
                    );
                    return None;
                }
                log::warn!(
                    "Loading existing project assembly after failed build: {}",
                    source.display()
                );
                Some(AssemblyLoad::Source(source))
            }
            AssemblyBuildOutcome::Failed(_) => None,
        }
    }
}

/// Shadow-copies a freshly built library so the UI thread loads exactly this
/// build, even if another build replaces the artifact before it is loaded.
pub(super) fn snapshot_built_assembly(source: PathBuf, project_name: &str) -> AssemblyBuildOutcome {
    match shadow_copy_assembly(&source, project_name) {
        Ok(target) => AssemblyBuildOutcome::Built(target),
        Err(err) => {
            log::error!(
                "Failed to prepare project assembly {}: {err}",
                source.display()
            );
            AssemblyBuildOutcome::Failed(source)
        }
    }
}

/// Runs cargo for the project assembly and reports where the library is.
pub(super) fn build_assembly(
    root: &Path,
    profile: &str,
    args: &[String],
    source: PathBuf,
) -> AssemblyBuildOutcome {
    log::info!(
        "Building project assemblies in {} with profile {}",
        root.display(),
        profile
    );
    let output = Command::new("cargo").current_dir(root).args(args).output();
    let command = format!("cargo {}", args.join(" "));
    match output {
        Ok(output) if output.status.success() => {
            log_command_output(
                command.as_str(),
                &output.stdout,
                &output.stderr,
                CommandOutputStatus::Success,
            );
            log::info!("Project assemblies built successfully");
            if !source.exists() {
                log::error!("Project assembly was not produced at {}", source.display());
                return AssemblyBuildOutcome::Failed(source);
            }
            if let Ok(editor) = std::env::current_exe() {
                mark_built_for(&source, &editor);
            }
            AssemblyBuildOutcome::Built(source)
        }
        Ok(output) => {
            log_command_output(
                command.as_str(),
                &output.stdout,
                &output.stderr,
                CommandOutputStatus::Failure,
            );
            log::error!(
                "Project assembly build failed with status {}",
                output.status
            );
            AssemblyBuildOutcome::Failed(source)
        }
        Err(err) => {
            log::error!("Failed to start project assembly build: {err}");
            AssemblyBuildOutcome::Failed(source)
        }
    }
}

enum CommandOutputStatus {
    Success,
    Failure,
}

fn log_command_output(command: &str, stdout: &[u8], stderr: &[u8], status: CommandOutputStatus) {
    for line in String::from_utf8_lossy(stdout).lines() {
        log::trace!("{command} stdout: {line}");
    }
    for line in String::from_utf8_lossy(stderr).lines() {
        match status {
            CommandOutputStatus::Success => log::info!("{command} output: {line}"),
            CommandOutputStatus::Failure => log::warn!("{command} stderr: {line}"),
        }
    }
}

pub(super) fn assembly_profile() -> &'static str {
    env!("CALYX_EDITOR_PROFILE")
}

/// Arguments of the `cargo` command that builds the project assembly.
pub fn cargo_build_args(profile: &str, target_dir: &Path) -> Vec<String> {
    let mut args = vec![
        "build".to_string(),
        "--lib".to_string(),
        "--target-dir".to_string(),
        target_dir.display().to_string(),
    ];
    if profile == "dev" {
        // The workspace manifest sets this for the editor's build, but a
        // project outside the workspace is its own root and ignores it.
        // Without it Cargo builds the project's build scripts and proc macros
        // with less debug info than the editor's, which gives the assembly
        // another engine build.
        args.push("--config".to_string());
        args.push("profile.dev.build-override.debug=true".to_string());
    } else {
        args.push("--profile".to_string());
        args.push(profile.to_string());
    }
    args
}

pub(super) fn assembly_build_target_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .map(|path| assembly_build_target_dir_from_exe(&path))
        .unwrap_or_else(|| PathBuf::from("target"))
}

fn assembly_build_target_dir_from_exe(executable: &Path) -> PathBuf {
    let Some(mut profile_dir) = executable.parent() else {
        return PathBuf::from("target");
    };
    if profile_dir.file_name().is_some_and(|name| name == "deps") {
        profile_dir = profile_dir.parent().unwrap_or(profile_dir);
    } else if profile_dir.file_name().is_some_and(|name| name == "out") {
        // Cargo's newer layout is <profile>/build/<package>/<hash>/out.
        if let Some(build_dir) = profile_dir
            .ancestors()
            .nth(3)
            .filter(|path| path.file_name().is_some_and(|name| name == "build"))
        {
            profile_dir = build_dir.parent().unwrap_or(profile_dir);
        }
    }
    profile_dir
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("target"))
}

/// Where Cargo writes the library of the crate `lib_name`, built with
/// `profile`, under `target_dir`.
///
/// Cargo names the file after the crate, not the project: a project named
/// `lobster-tank` builds `lobster_tank.dll`, so pass
/// [`calyx_project::Project::assembly_lib_name`].
pub(super) fn assembly_artifact_path(target_dir: &Path, profile: &str, lib_name: &str) -> PathBuf {
    target_dir
        .join(assembly_target_dir(profile))
        .join(calyx_engine::utils::lib_file_name(lib_name))
}

/// Whether `assembly` was built before `editor`, as told by their modification
/// times; `false` when either time is unknown.
///
/// The assembly links its own copy of the engine and shares engine types with
/// the editor, so an assembly built against an older engine than the editor's
/// can disagree with it on type layouts and trait vtables, which `TypeId`s do
/// not reveal. Cargo relinks the editor whenever the engine changes, so an
/// assembly older than the editor may predate the editor's engine and must be
/// rebuilt before it is loaded.
fn predates(assembly: &Path, editor: &Path) -> bool {
    let modified = |path: &Path| {
        std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
    };
    match (modified(assembly), modified(editor)) {
        (Some(assembly), Some(editor)) => assembly < editor,
        _ => false,
    }
}

/// Whether `assembly` [`predates`] the running editor executable.
pub(super) fn predates_editor(assembly: &Path) -> bool {
    std::env::current_exe().is_ok_and(|editor| predates(assembly, &editor))
}

/// Records that a successful build checked `assembly` against `editor`'s
/// engine, by moving its modification time to now when it [`predates`] the
/// editor.
///
/// After an editor-only change Cargo finds the assembly fresh and leaves it
/// untouched, older than the relinked editor, so without this every startup
/// would reject the same compatible assembly and build it again.
fn mark_built_for(assembly: &Path, editor: &Path) {
    if !predates(assembly, editor) {
        return;
    }
    let touched = std::fs::File::options()
        .write(true)
        .open(assembly)
        .and_then(|file| file.set_modified(SystemTime::now()));
    if let Err(err) = touched {
        log::warn!(
            "Could not mark project assembly {} as built for this editor: {err}",
            assembly.display()
        );
    }
}

fn assembly_target_dir(profile: &str) -> &str {
    match profile {
        "dev" | "test" => "debug",
        "release" | "bench" => "release",
        profile => profile,
    }
}

#[cfg(test)]
mod tests;
