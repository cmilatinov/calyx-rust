//! Running a Python script in headless Blender on a job file.
//!
//! Each tool embeds its own script, which has to be Python to drive
//! Blender's API, and writes it next to the job before the run.

use std::path::Path;
use std::process::Command;

/// Where Blender 4.0 installs on Windows; the tools' default `--blender`.
pub const DEFAULT_BLENDER: &str = r"C:\Program Files\Blender Foundation\Blender 4.0\blender.exe";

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
    std::fs::create_dir_all(work)
        .map_err(|err| format!("cannot create {}: {err}", work.display()))?;
    let script_path = work.join(script.file_name);
    std::fs::write(&script_path, script.source)
        .map_err(|err| format!("cannot write {}: {err}", script_path.display()))?;
    let job_path = work.join("job.json");
    std::fs::write(&job_path, job)
        .map_err(|err| format!("cannot write {}: {err}", job_path.display()))?;
    let output = Command::new(blender)
        .args(["--background", "--factory-startup", "--python"])
        .arg(&script_path)
        .arg("--")
        .arg(absolute(&job_path))
        .output()
        .map_err(|err| format!("cannot run Blender at {}: {err}", blender.display()))?;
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
