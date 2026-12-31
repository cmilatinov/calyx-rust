//! One GPU job at a time on this PC, started once enough GPU memory is free.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use amd::AmdGpu;

mod amd;

/// Reads how much GPU memory is free and who uses the GPU.
pub trait GpuProbe {
    fn free_mib(&self) -> Result<u64, String>;

    /// How much GPU memory there is, free or not.
    fn total_mib(&self) -> Result<u64, String>;

    /// The names of the programs using the GPU. Windows does not report how
    /// much memory each one uses.
    fn programs(&self) -> Result<Vec<String>, String>;
}

/// The GPU as every `calyx_gen` process shares it.
pub struct Gpu {
    pub probe: Box<dyn GpuProbe>,
    /// The file whose lock allows a GPU job.
    pub lock_file: PathBuf,
    /// How long to wait before looking again.
    pub poll: Duration,
}

impl Gpu {
    /// This PC's GPU: the AMD or NVIDIA one with the most memory on Linux, and the
    /// NVIDIA one on Windows. Its lock file does not depend on the Calyx Tools
    /// folder, so processes that use different folders still take turns.
    pub fn of_this_pc() -> Self {
        let amd = AmdGpu::with_most_memory(Path::new("/sys/class/drm"))
            .filter(|amd| amd.has_at_least(first_mib("--query-gpu=memory.total").ok()));
        Self {
            probe: match amd {
                Some(amd) => Box::new(amd),
                None => Box::new(NvidiaSmi),
            },
            lock_file: lock_file("gpu"),
            poll: POLL,
        }
    }

    /// Waits until no other `calyx_gen` runs a GPU job, and then until
    /// `needs_mib` of GPU memory is free. Says on `out` what it waits for. Fails at once
    /// on a GPU that never has so much.
    pub fn reserve(&self, needs_mib: u64, out: &mut dyn Write) -> Result<GpuLock, String> {
        let total = self.probe.total_mib()?;
        if total < needs_mib {
            return Err(format!(
                "this needs {needs_mib} MiB of GPU memory, and the GPU has {total} MiB"
            ));
        }
        let lock = take_turn(&self.lock_file, self.poll, out)?;
        let mut waited = false;
        loop {
            let free = self.probe.free_mib()?;
            if free >= needs_mib {
                if waited {
                    let _ = writeln!(out, "{free} MiB of GPU memory is free, going on");
                }
                return Ok(lock);
            }
            if !waited {
                let _ = writeln!(
                    out,
                    "Waiting for GPU memory: {needs_mib} MiB is needed and {free} MiB is free. \
                     Programs using the GPU: {}",
                    self.probe.programs()?.join(", ")
                );
                waited = true;
            }
            std::thread::sleep(self.poll);
        }
    }
}

/// How long to wait before looking again whether a lock is free.
pub const POLL: Duration = Duration::from_secs(2);

/// The file whose lock allows a job of this `kind`, for every `calyx_gen` on this
/// PC.
pub fn lock_file(kind: &str) -> PathBuf {
    let folder = if cfg!(windows) {
        PathBuf::from(r"C:\ProgramData\calyx_gen")
    } else {
        std::env::temp_dir()
    };
    folder.join(format!("calyx_gen-{kind}.lock"))
}

/// Waits until no other `calyx_gen` has `lock_file`. Says on `out` that it waits.
pub fn take_turn(lock_file: &Path, poll: Duration, out: &mut dyn Write) -> Result<GpuLock, String> {
    let failed = |err| format!("cannot lock {}: {err}", lock_file.display());
    if let Some(folder) = lock_file.parent() {
        std::fs::create_dir_all(folder).map_err(failed)?;
    }
    let mut waited = false;
    loop {
        if let Some(file) = try_lock(lock_file).map_err(failed)? {
            return Ok(GpuLock(file));
        }
        if !waited {
            let _ = writeln!(out, "Waiting for another calyx_gen to finish its job");
            waited = true;
        }
        std::thread::sleep(poll);
    }
}

/// The right to run a GPU job, or one of another kind that takes turns. The
/// operating system ends it when the last
/// process holding it ends.
pub struct GpuLock(File);

impl GpuLock {
    /// Runs the GPU program `command` to its end, holding the lock too. An
    /// error has the last lines `name` printed.
    pub fn run(&self, mut command: Command, name: &str) -> Result<(), String> {
        self.share_with(&mut command)?;
        let result = command
            .output()
            .map_err(|err| format!("cannot run {name}: {err}"))?;
        if result.status.success() {
            return Ok(());
        }
        let log = [result.stdout, result.stderr].concat();
        let log = String::from_utf8_lossy(&log);
        let lines: Vec<&str> = log.lines().collect();
        Err(format!(
            "{name} failed with {}\n{}",
            result.status,
            lines[lines.len().saturating_sub(20)..].join("\n")
        ))
    }

    /// Makes the program `command` starts hold the lock too, as its standard
    /// input. If `calyx_gen` is killed, the program it started keeps running,
    /// and no other GPU job starts until it ends.
    pub fn share_with(&self, command: &mut Command) -> Result<(), String> {
        let file = self
            .0
            .try_clone()
            .map_err(|err| format!("cannot share the GPU lock: {err}"))?;
        command.stdin(Stdio::from(file));
        Ok(())
    }
}

/// Opens `path` so that nobody else can, or `None` while somebody else has
/// it open. A lock from `File::try_lock` would not do on Windows: it ends
/// with the process that took it, though a program it started has the file too.
#[cfg(windows)]
fn try_lock(path: &Path) -> std::io::Result<Option<File>> {
    use std::os::windows::fs::OpenOptionsExt;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let opened = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(path);
    match opened {
        Ok(file) => Ok(Some(file)),
        Err(err) if err.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => Ok(None),
        Err(err) => Err(err),
    }
}

#[cfg(not(windows))]
fn try_lock(path: &Path) -> std::io::Result<Option<File>> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(err)) => Err(err),
    }
}

/// Asks the NVIDIA driver's `nvidia-smi`.
struct NvidiaSmi;

impl GpuProbe for NvidiaSmi {
    fn free_mib(&self) -> Result<u64, String> {
        first_mib("--query-gpu=memory.free")
    }

    fn total_mib(&self) -> Result<u64, String> {
        first_mib("--query-gpu=memory.total")
    }

    fn programs(&self) -> Result<Vec<String>, String> {
        Ok(program_names(&nvidia_smi(
            "--query-compute-apps=process_name",
        )?))
    }
}

/// The memory that `nvidia-smi` gives for `query`.
fn first_mib(query: &str) -> Result<u64, String> {
    let text = nvidia_smi(query)?;
    // One line per GPU. The tools run on the first.
    let first = text.lines().next().unwrap_or_default().trim();
    first
        .parse()
        .map_err(|_| format!("nvidia-smi gave {first:?} for {query}"))
}

fn nvidia_smi(query: &str) -> Result<String, String> {
    let output = Command::new("nvidia-smi")
        .args([query, "--format=csv,noheader,nounits"])
        .output()
        .map_err(|err| format!("cannot run nvidia-smi: {err}"))?;
    if !output.status.success() {
        return Err(format!("nvidia-smi failed with {}", output.status));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The names in `nvidia-smi`'s list of program paths, each once. It gives a
/// text in brackets for a program it may not look at.
fn program_names(paths: &str) -> Vec<String> {
    let names = paths
        .lines()
        .map(str::trim)
        .filter(|path| !path.is_empty() && !path.starts_with('['))
        .map(|path| path.rsplit(['\\', '/']).next().unwrap_or(path).to_string());
    each_once(names.collect())
}

/// `names` in alphabetical order, each once.
fn each_once(mut names: Vec<String>) -> Vec<String> {
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

#[cfg(test)]
mod tests;
