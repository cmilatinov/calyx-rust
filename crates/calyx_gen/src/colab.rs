//! A machine with a large GPU on Google Colab, which `calyx_gen` rents while its
//! queue runs.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// The version of Google's Colab tool this was tested with.
const TOOL_VERSION: &str = "0.8.1";

/// The name of the queue's machine, which tells it from other sessions of the
/// developer.
const SESSION: &str = "calyx-gen-queue";

/// How long a script may print nothing before it counts as stuck, in seconds.
const SILENCE: &str = "900";

/// What the tool prints when only its connection to the machine ended.
const LOST: &str = "Connection was lost";

/// A machine that runs jobs. It is off until [`Self::start`].
pub trait Machine {
    /// Rents the machine. `None` when none is free now.
    fn start(&self) -> Result<Option<String>, String>;

    /// Whether the machine runs, also one that an earlier process started.
    fn is_running(&self) -> Result<bool, String>;

    /// Runs `job` to its end.
    fn run(&self, job: &Job) -> Result<(), String>;

    /// How fast the developer's sessions use units now, and how many they are.
    fn units(&self) -> Result<Units, String>;

    /// Gives the machine back. No other session is touched.
    fn stop(&self) -> Result<(), String>;
}

/// A Python script and its files.
pub struct Job {
    /// It may start twice, when the connection drops.
    pub script: String,
    /// Files of this PC and their paths on the machine.
    pub inputs: Vec<(PathBuf, String)>,
    /// Paths on the machine and where the files go on this PC.
    pub outputs: Vec<(String, PathBuf)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Units {
    /// Colab lowers the balance only once a machine stopped, so it does not say what
    /// one job used.
    pub per_hour: f64,
    pub sessions: u32,
}

/// Google Colab through its command-line tool.
pub struct Colab {
    /// The kinds of GPU to ask for, the best first.
    pub gpus: &'static [&'static str],
}

impl Colab {
    /// The tool, once it is installed in the version this was tested with.
    pub fn installed(gpus: &'static [&'static str]) -> Result<Self, String> {
        let how = format!(
            "run `uv tool install google-colab-cli=={TOOL_VERSION}`, then `colab usage` to sign in"
        );
        let found = colab(&["version"]).map_err(|err| format!("{err}; {how}"))?;
        if !found.contains(TOOL_VERSION) {
            return Err(format!(
                "Google's Colab tool has another version than {TOOL_VERSION}; {how}"
            ));
        }
        Ok(Self { gpus })
    }
}

impl Machine for Colab {
    fn start(&self) -> Result<Option<String>, String> {
        // Without this, a missing sign-in would look like a busy Colab.
        self.units()?;
        for gpu in self.gpus {
            let mut new = vec!["new", "-s", SESSION, "--gpu", gpu];
            // The parts of a model that do not fit on this GPU wait in the machine's memory.
            if *gpu == "T4" {
                new.push("--high-mem");
            }
            let refused = colab(&new).err();
            // It may exist although the answer was lost on the way.
            if self.is_running()? {
                return Ok(Some(gpu.to_string()));
            }
            let busy = ["Allocation refused", "Backend re", "timed out"];
            if let Some(err) = refused {
                if !busy.iter().any(|text| err.contains(text)) {
                    return Err(err);
                }
            }
        }
        Ok(None)
    }

    fn is_running(&self) -> Result<bool, String> {
        let name = format!("[{SESSION}]");
        let sessions = colab(&["sessions"])?;
        Ok(sessions.lines().any(|line| line.starts_with(&name)))
    }

    fn run(&self, job: &Job) -> Result<(), String> {
        let script = temporary("job.py");
        std::fs::write(&script, &job.script)
            .map_err(|err| format!("cannot write {}: {err}", script.display()))?;
        let result = (|| {
            for (local, remote) in &job.inputs {
                colab(&["upload", "-s", SESSION, &text(local), remote])?;
            }
            let script = text(&script);
            let exec = ["exec", "-s", SESSION, "--timeout", SILENCE, "-f", &script];
            match colab(&exec) {
                // The machine often still runs then, and only this tool lost it.
                Err(err) if err.contains(LOST) => colab(&exec)?,
                result => result?,
            };
            for (remote, local) in &job.outputs {
                colab(&["download", "-s", SESSION, remote, &text(local)])?;
            }
            Ok(())
        })();
        let _ = std::fs::remove_file(&script);
        result
    }

    fn units(&self) -> Result<Units, String> {
        parse_units(&colab(&["usage"])?)
    }

    fn stop(&self) -> Result<(), String> {
        colab(&["stop", "-s", SESSION]).map(drop)
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// The path of a temporary file that no other `calyx_gen` uses.
fn temporary(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("calyx_gen-{}-{name}", std::process::id()))
}

fn parse_units(said: &str) -> Result<Units, String> {
    let number = |label: &str| {
        let rest = said
            .lines()
            .find_map(|line| line.trim().strip_prefix(label))?;
        rest.split_whitespace()
            .next()?
            .trim_end_matches("/hr")
            .replace(',', "")
            .parse::<f64>()
            .ok()
    };
    match (number("Usage rate:"), number("Active assignments:")) {
        (Some(per_hour), Some(sessions)) => Ok(Units {
            per_hour,
            sessions: sessions as u32,
        }),
        _ => Err(format!("cannot read the Colab units in: {said}")),
    }
}

/// What `colab` printed. An error has the last lines.
fn colab(arguments: &[&str]) -> Result<String, String> {
    let mut command = Command::new("colab");
    command.args(arguments);
    let (finished, said) =
        watch(command).map_err(|err| format!("cannot run Google's Colab tool: {err}"))?;
    if finished {
        return Ok(said);
    }
    let lines: Vec<&str> = said.lines().collect();
    Err(format!(
        "`colab {}` failed\n{}",
        arguments[0],
        lines[lines.len().saturating_sub(20)..].join("\n")
    ))
}

/// Runs `command` and returns whether it succeeded and what it printed. The tool
/// hangs after it says that it lost the connection, so it is ended then.
fn watch(mut command: Command) -> std::io::Result<(bool, String)> {
    // A pipe would fill up while nobody reads it.
    let path = temporary("output.txt");
    let output = File::create(&path)?;
    let mut child = command
        // Its text has characters that a Windows code page lacks.
        .env("PYTHONUTF8", "1")
        // It tries for minutes to get one kind of GPU, while another may be free.
        .env("COLAB_CLI_ASSIGN_RETRIES", "1")
        .stdin(std::process::Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output)
        .spawn()?;
    let result = loop {
        let ended = child.try_wait()?;
        let said = String::from_utf8_lossy(&std::fs::read(&path)?).into_owned();
        if let Some(status) = ended {
            break (status.success(), said);
        }
        if said.contains(LOST) {
            // It fails when the tool ended by itself just now.
            let _ = child.kill();
            child.wait()?;
            break (false, said);
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let _ = std::fs::remove_file(&path);
    Ok(result)
}

#[cfg(test)]
mod tests;
