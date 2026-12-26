//! A headless editor of `calyx_gen`'s own, driven through `calyx_ctl`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::gpu::{Gpu, GpuLock};
use crate::project::Project;

/// The free GPU memory an editor with a small scene needs.
const NEEDS_MIB: u64 = 1500;

/// How long a project's game code may take to build.
const BUILD_TIME: Duration = Duration::from_secs(1800);

/// How long an editor may take to close.
const CLOSE_TIME: Duration = Duration::from_secs(20);

/// Runs `calyx_ctl` for the headless editors of one project.
pub trait Ctl {
    /// Runs it with these arguments and gives the data of its answer.
    fn run(&self, arguments: &[&str]) -> Result<Value, String>;

    /// Whether the process `pid` runs.
    fn is_running(&self, pid: u64) -> bool;

    /// Ends the process `pid`.
    fn kill(&self, pid: u64);
}

/// An editor that only this process uses. It closes when this is dropped, also
/// after an error. It holds the GPU lock, so no GPU job runs beside it.
pub struct Editor<'a> {
    ctl: &'a dyn Ctl,
    port: String,
    pid: u64,
    /// A copy of the file the editor is found by, which tells it apart from
    /// other editors when `calyx_gen` was killed and left it open.
    ours: PathBuf,
    _lock: GpuLock,
}

impl<'a> Editor<'a> {
    /// Starts an editor, unless a headless one runs on the project already:
    /// somebody else started that, and a second one would take over the file it
    /// is found by.
    pub fn start(
        ctl: &'a dyn Ctl,
        project: &Project,
        gpu: &Gpu,
        out: &mut dyn Write,
    ) -> Result<Self, String> {
        let mut lock = gpu.reserve(NEEDS_MIB, out)?;
        let folder = project.folder().join(".calyx");
        let ours = folder.join("calyx_gen-editor.json");
        let open = |started: &Value, lock| {
            let number = |key: &str| {
                started[key]
                    .as_u64()
                    .ok_or_else(|| format!("calyx_ctl launch gave no {key}: {started}"))
            };
            Ok::<_, String>(Self {
                ctl,
                port: number("port")?.to_string(),
                pid: number("pid")?,
                ours: ours.clone(),
                _lock: lock,
            })
        };
        let read = |path: &Path| -> Option<Value> {
            serde_json::from_slice(&std::fs::read(path).ok()?).ok()
        };
        let running = ctl.run(&["ping"]).is_ok();
        let left = read(&ours).filter(|ours| {
            running && read(&folder.join("remote-headless.json")).as_ref() == Some(ours)
        });
        if let Some(left) = left {
            let _ = writeln!(out, "closing the editor that a killed calyx_gen left open");
            drop(open(&left, lock)?);
            lock = gpu.reserve(NEEDS_MIB, out)?;
        } else if running {
            return Err(
                "a headless editor that calyx_gen did not start is open on this project. Wait \
                 until whoever started it is done, or close it with `calyx_ctl --headless shutdown`"
                    .into(),
            );
        }
        let _ = writeln!(out, "starting a headless editor");
        let started = ctl.run(&["launch", "--release"])?;
        let editor = open(&started, lock)?;
        std::fs::write(&ours, started.to_string())
            .map_err(|err| format!("cannot write {}: {err}", ours.display()))?;
        let deadline = Instant::now() + BUILD_TIME;
        while editor.run(&["info"])?["assemblies_loaded"] != true {
            if Instant::now() > deadline {
                return Err("the editor did not load the project's game code; see logs/".into());
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        Ok(editor)
    }

    /// Runs `calyx_ctl` with these arguments on this editor, whichever others
    /// are open.
    pub fn run(&self, arguments: &[&str]) -> Result<Value, String> {
        self.ctl
            .run(&[&["--port", self.port.as_str()], arguments].concat())
    }
}

impl Drop for Editor<'_> {
    fn drop(&mut self) {
        let _ = self.run(&["shutdown"]);
        let deadline = Instant::now() + CLOSE_TIME;
        while self.ctl.is_running(self.pid) {
            if Instant::now() > deadline {
                self.ctl.kill(self.pid);
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = std::fs::remove_file(&self.ours);
    }
}

/// `calyx_ctl` of this checkout.
pub struct CalyxCtl {
    program: PathBuf,
    repository: PathBuf,
    project: PathBuf,
}

impl CalyxCtl {
    /// Builds `calyx_ctl` and the editor, which takes minutes the first time, so
    /// it happens before an editor takes the GPU from other jobs.
    pub fn build(project: &Path, out: &mut dyn Write) -> Result<Self, String> {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let failed = |what: &str, err: String| format!("cannot {what}: {err}");
        let mut program = None;
        for package in ["calyx_editor", "calyx_ctl"] {
            let _ = writeln!(out, "building {package}");
            let build = Command::new("cargo")
                .current_dir(&repository)
                .args([
                    "build",
                    "--release",
                    "--message-format",
                    "json",
                    "-p",
                    package,
                ])
                .stderr(std::process::Stdio::inherit())
                .output()
                .map_err(|err| failed("run cargo", err.to_string()))?;
            if !build.status.success() {
                return Err(failed(
                    &format!("build {package}"),
                    build.status.to_string(),
                ));
            }
            program = String::from_utf8_lossy(&build.stdout)
                .lines()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .filter_map(|message| message["executable"].as_str().map(PathBuf::from))
                .next_back();
        }
        Ok(Self {
            program: program.ok_or("cargo did not say where calyx_ctl is")?,
            repository,
            project: std::path::absolute(project)
                .map_err(|err| failed("find the project", err.to_string()))?,
        })
    }
}

impl Ctl for CalyxCtl {
    fn run(&self, arguments: &[&str]) -> Result<Value, String> {
        let output = Command::new(&self.program)
            .current_dir(&self.repository)
            .arg("--project")
            .arg(&self.project)
            .arg("--headless")
            .args(arguments)
            .output()
            .map_err(|err| format!("cannot run {}: {err}", self.program.display()))?;
        let printed = String::from_utf8_lossy(&output.stdout);
        if !output.status.success() {
            return Err(format!(
                "calyx_ctl {} failed: {}{}",
                arguments.join(" "),
                printed,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        let mut answer: Value = serde_json::from_str(&printed).map_err(|err| {
            format!(
                "calyx_ctl {} printed {printed:?}: {err}",
                arguments.join(" ")
            )
        })?;
        // `launch` answers itself, and an editor puts its answer in `data`.
        Ok(match answer.get_mut("data") {
            Some(data) => data.take(),
            None => answer,
        })
    }

    fn is_running(&self, pid: u64) -> bool {
        // It lists the header or a note when there is no such process.
        let filter = format!("PID eq {pid}");
        let listed = if cfg!(windows) {
            Command::new("tasklist")
                .args(["/NH", "/FO", "CSV", "/FI", &filter])
                .output()
        } else {
            Command::new("ps")
                .args(["-o", "pid=", "-p", &pid.to_string()])
                .output()
        };
        listed.is_ok_and(|list| String::from_utf8_lossy(&list.stdout).contains(&pid.to_string()))
    }

    fn kill(&self, pid: u64) {
        let pid = pid.to_string();
        let _ = if cfg!(windows) {
            Command::new("taskkill")
                .args(["/PID", &pid, "/T", "/F"])
                .output()
        } else {
            Command::new("kill").args(["-9", &pid]).output()
        };
    }
}
