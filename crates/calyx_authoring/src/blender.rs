//! Running a Python script in headless Blender on a job file.
//!
//! Each tool embeds its own script, which has to be Python to drive
//! Blender's API, and writes it next to the job before the run.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Where Blender installs on Windows, in a folder per version.
const INSTALL_DIR: &str = r"C:\Program Files\Blender Foundation";

/// The Blender a tool runs: `chosen`, its `--blender`, or the newest one
/// installed. Outside Windows that is the newest one unpacked in `tools/blender`
/// of the Calyx Tools folder `tools`, or else the one on the `PATH`.
pub fn find(chosen: Option<PathBuf>, tools: &Path) -> Result<PathBuf, String> {
    match chosen {
        Some(path) if path.is_file() => Ok(path),
        Some(path) => Err(format!("Blender not found at {}", path.display())),
        None if cfg!(windows) => newest_in(Path::new(INSTALL_DIR))
            .ok_or_else(|| format!("no Blender found in {INSTALL_DIR}; pass --blender")),
        None => {
            let unpacked = tools.join("tools/blender");
            newest_in(&unpacked).or_else(on_path).ok_or_else(|| {
                format!(
                    "no Blender found in {} or on the PATH; pass --blender",
                    unpacked.display()
                )
            })
        }
    }
}

/// The `blender` that a shell would run.
fn on_path() -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder| folder.join("blender"))
        .find(|path| path.is_file())
}

/// The Blender with the highest version in `dir`. Windows installs each into a
/// folder like `Blender 5.3`, and the archive for Linux holds one like
/// `blender-5.3.1-linux-x64`.
fn newest_in(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            let (version, program) = match name.strip_prefix("Blender ") {
                Some(version) => (version, "blender.exe"),
                None => (name.strip_prefix("blender-")?.split('-').next()?, "blender"),
            };
            let version: Option<Vec<u32>> =
                version.split('.').map(|part| part.parse().ok()).collect();
            Some((version?, entry.path().join(program)))
        })
        .filter(|(_, path)| path.is_file())
        .max()
        .map(|(_, path)| path)
}

/// A script Blender runs, and the prefix of the line it prints for each
/// item of the job it finishes.
pub struct Script {
    pub file_name: &'static str,
    pub source: &'static str,
    pub done: &'static str,
}

/// `path` made absolute, as the job file and Blender's arguments take it.
pub fn absolute(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .display()
        .to_string()
}

/// Runs `script` in `blender` on the job text `job`, using `work` for the
/// script and job file, and fails unless Blender exits cleanly having
/// finished all `items` of the job.
pub fn run(
    blender: &Path,
    work: &Path,
    script: &Script,
    job: &str,
    items: usize,
) -> Result<(), String> {
    run_with(Command::new(blender), work, script, job, items)
}

/// Like [`run`], with Blender as `blender` starts it, such as with another
/// environment.
pub fn run_with(
    mut blender: Command,
    work: &Path,
    script: &Script,
    job: &str,
    items: usize,
) -> Result<(), String> {
    std::fs::create_dir_all(work)
        .map_err(|err| format!("cannot create {}: {err}", work.display()))?;
    let script_path = work.join(script.file_name);
    std::fs::write(&script_path, script.source)
        .map_err(|err| format!("cannot write {}: {err}", script_path.display()))?;
    let job_path = work.join("job.json");
    std::fs::write(&job_path, job)
        .map_err(|err| format!("cannot write {}: {err}", job_path.display()))?;
    let output = blender
        .args(["--background", "--factory-startup", "--python"])
        .arg(&script_path)
        .arg("--")
        .arg(absolute(&job_path))
        .output()
        .map_err(|err| format!("cannot run Blender at {:?}: {err}", blender.get_program()))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let done = stdout
        .lines()
        .filter(|line| line.starts_with(script.done))
        .count();
    if !output.status.success() || done != items {
        return Err(format!(
            "Blender finished {done} of {items} jobs\n{}{}",
            tail(&stdout),
            tail(&String::from_utf8_lossy(&output.stderr))
        ));
    }
    Ok(())
}

/// About the last 4000 bytes of `text`, cut at a character boundary.
fn tail(text: &str) -> &str {
    let start = text.len().saturating_sub(4000);
    let start = (start..text.len())
        .find(|i| text.is_char_boundary(*i))
        .unwrap_or(text.len());
    &text[start..]
}

#[cfg(test)]
mod tests;
