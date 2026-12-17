//! Shadow copies of the project assembly: each load is of a fresh copy in
//! its own folder, with the libraries it needs beside it, so a rebuild can
//! replace the built library while a copy is loaded.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn shadow_copy_assembly(source: &Path, project_name: &str) -> std::io::Result<PathBuf> {
    let mut target_dir = std::env::current_exe()?;
    target_dir.pop();
    target_dir.push("project_assemblies");
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    target_dir.push(shadow_copy_folder_name(
        project_name,
        std::process::id(),
        timestamp,
    ));
    std::fs::create_dir_all(&target_dir)?;

    copy_runtime_dependencies(source, &target_dir)?;
    copy_rust_runtime_dependencies(&target_dir)?;
    let target = target_dir.join(
        source
            .file_name()
            .unwrap_or_else(|| std::ffi::OsStr::new("assembly")),
    );
    std::fs::copy(source, &target)?;
    Ok(target)
}

/// How long a shadow copy made by another editor process is kept.
///
/// Another editor may have queued a copy it has not loaded yet, which no file
/// lock protects. It loads queued copies within frames, so a copy this old is
/// no longer pending.
const FOREIGN_SHADOW_COPY_GRACE_MS: u128 = 60 * 60 * 1000;

/// The folder [`shadow_copy_assembly`] copies one load into.
fn shadow_copy_folder_name(project_name: &str, process_id: u32, timestamp: u128) -> String {
    format!("{project_name}_p{process_id}_{timestamp}")
}

/// The process and time a shadow-copy folder was made by, read from its name.
#[derive(Debug, PartialEq)]
struct ShadowCopyFolder {
    /// The editor process that made the copy, absent for folders named before
    /// the process id was recorded.
    process_id: Option<u32>,
    /// Milliseconds since the Unix epoch.
    timestamp: u128,
}

impl ShadowCopyFolder {
    fn parse(folder: &Path) -> Option<Self> {
        let name = folder.file_name()?.to_str()?;
        let (rest, timestamp) = name.rsplit_once('_')?;
        if rest.is_empty() {
            return None;
        }
        let timestamp = parse_digits(timestamp)?;
        let process_id = rest.rsplit_once('_').and_then(|(project, process)| {
            let process_id = parse_digits(process.strip_prefix('p')?)?;
            if project.is_empty() {
                return None;
            }
            u32::try_from(process_id).ok()
        });
        Some(Self {
            process_id,
            timestamp,
        })
    }

    /// Whether this copy is unused once `current`, made by `process_id`, is
    /// loaded.
    ///
    /// Only one assembly is loaded per process, so this process's own older
    /// copies are unused. Another process's copy may still be queued for
    /// loading there, so it goes only after [`FOREIGN_SHADOW_COPY_GRACE_MS`].
    fn is_stale(&self, current: &Self, process_id: u32) -> bool {
        if self.timestamp >= current.timestamp {
            return false;
        }
        self.process_id == Some(process_id)
            || current.timestamp - self.timestamp >= FOREIGN_SHADOW_COPY_GRACE_MS
    }
}

fn parse_digits(value: &str) -> Option<u128> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

/// Removes the stale shadow copies next to the one `target` was loaded from.
pub(super) fn remove_stale_shadow_copies_of(target: &Path) {
    if let Some(current) = target.parent() {
        remove_stale_shadow_copies(current, std::process::id());
    }
}

/// Removes every shadow-copy folder next to `current` that
/// [`ShadowCopyFolder::is_stale`] finds unused.
///
/// Newer copies belong to builds not loaded yet and are kept, as is anything
/// that is not a shadow-copy folder. A copy that cannot be removed, such as one
/// another editor still has loaded, is left for a later load.
fn remove_stale_shadow_copies(current: &Path, process_id: u32) {
    let (Some(root), Some(current_copy)) = (current.parent(), ShadowCopyFolder::parse(current))
    else {
        return;
    };
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(err) => {
            log::warn!(
                "Failed to list project assembly copies in {}: {err}",
                root.display()
            );
            return;
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_stale = path.is_dir()
            && ShadowCopyFolder::parse(&path)
                .is_some_and(|copy| copy.is_stale(&current_copy, process_id));
        if !is_stale {
            continue;
        }
        match std::fs::remove_dir_all(&path) {
            Ok(()) => log::trace!("Removed stale project assembly copy {}", path.display()),
            Err(err) => log::debug!(
                "Could not remove stale project assembly copy {}: {err}",
                path.display()
            ),
        }
    }
}

fn copy_runtime_dependencies(source: &Path, target_dir: &Path) -> std::io::Result<()> {
    let Some(source_dir) = source.parent() else {
        return Ok(());
    };
    let source_file_name = source.file_name();
    for entry in std::fs::read_dir(source_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.file_name() == source_file_name || !is_runtime_library(&path) {
            continue;
        }
        if let Some(file_name) = path.file_name() {
            std::fs::copy(&path, target_dir.join(file_name))?;
        }
    }
    Ok(())
}

fn copy_rust_runtime_dependencies(target_dir: &Path) -> std::io::Result<()> {
    for runtime_dir in rust_runtime_dirs()? {
        if !runtime_dir.exists() {
            continue;
        }
        for entry in std::fs::read_dir(runtime_dir)? {
            let entry = entry?;
            let path = entry.path();
            if !is_rust_runtime_library(&path) {
                continue;
            }
            if let Some(file_name) = path.file_name() {
                std::fs::copy(&path, target_dir.join(file_name))?;
            }
        }
    }
    Ok(())
}

fn rust_runtime_dirs() -> std::io::Result<Vec<PathBuf>> {
    let sysroot = rustc_print("sysroot")?;
    let target_libdir = rustc_print("target-libdir")?;
    Ok(vec![sysroot.join("bin"), target_libdir])
}

fn rustc_print(value: &str) -> std::io::Result<PathBuf> {
    let output = Command::new("rustc").args(["--print", value]).output()?;
    if !output.status.success() {
        return Err(std::io::Error::other(format!(
            "rustc --print {value} failed with status {}",
            output.status
        )));
    }
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok(PathBuf::from(path))
}

pub(super) fn is_runtime_library(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(runtime_library_extension()))
}

fn is_rust_runtime_library(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    is_runtime_library(path) && (name.starts_with("std-") || name.starts_with("libstd-"))
}

fn runtime_library_extension() -> &'static str {
    #[cfg(windows)]
    return "dll";
    #[cfg(unix)]
    return "so";
}

#[cfg(test)]
mod tests;
