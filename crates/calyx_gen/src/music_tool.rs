//! Making music from words.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};

use crate::catalog::Catalog;
use crate::gpu::GpuLock;
use crate::image::ToolInfo;
use crate::server::Server;

/// A generator of music. It works in two steps, because a language model that
/// plans the music may not repeat itself. The plan is stored, and the same plan
/// gives the same music.
pub trait MusicTool {
    fn info(&self) -> &ToolInfo;

    /// The free GPU memory to wait for before either step.
    fn needs_mib(&self) -> u64;

    /// Writes the plan of `request` to the file `output`. A program it starts
    /// on the GPU has to share `lock`.
    fn plan(&self, request: &MusicRequest, output: &Path, lock: &GpuLock) -> Result<(), String>;

    /// Writes the music of the file `plan` to `output`, as a WAV file.
    fn play(&self, plan: &Path, output: &Path, lock: &GpuLock) -> Result<(), String>;
}

/// Music without a singer.
#[derive(Clone, Debug, Serialize)]
pub struct MusicRequest {
    pub prompt: String,
    pub seed: u64,
    pub seconds: f32,
    /// Beats per minute. The model chooses when there is none.
    pub bpm: Option<u32>,
    /// Such as "D minor". The model chooses when there is none.
    pub key: Option<String>,
}

/// ACE-Step 1.5 in acestep.cpp's `ace-server`.
pub struct AceStep {
    root: PathBuf,
    info: ToolInfo,
}

impl AceStep {
    const NEEDS_MIB: u64 = 4300;

    const MODEL: &str = "ACE-Step 1.5";

    /// Turns the result into sound in small pieces, because a GPU with 8 GB
    /// runs out of memory otherwise.
    const ARGUMENTS: [&str; 4] = ["--vae-chunk", "512", "--vae-overlap", "32"];

    /// The tool as `catalog` pins it, once it is installed in `root`.
    pub fn installed(catalog: &Catalog, root: &Path) -> Result<Self, String> {
        Ok(Self {
            root: root.to_path_buf(),
            info: ToolInfo::installed(
                catalog,
                root,
                Self::MODEL,
                &["acestep.cpp"],
                &Self::ARGUMENTS,
            )?,
        })
    }

    /// Runs the job `path` on a server of its own and returns its result.
    fn run(&self, path: &str, body: &str, log: &Path, lock: &GpuLock) -> Result<Vec<u8>, String> {
        let mut command = Command::new(self.root.join("tools/acestep/ace-server"));
        command
            .arg("--models")
            .arg(self.root.join("models/ace-step"))
            .args(&self.info.arguments);
        let mut server = Server::start("ace-server", command, log, lock)?;
        let mut answer = |path: &str, body: Option<&str>, field: &str| {
            let bytes = server.request(path, body)?;
            serde_json::from_slice::<Value>(&bytes)
                .ok()
                .and_then(|answer| answer[field].as_str().map(String::from))
                .ok_or_else(|| server.explain(&format!("gave no {field} at {path}")))
        };
        let job = format!("/job?id={}", answer(path, Some(body), "id")?);
        loop {
            match answer(&job, None, "status")?.as_str() {
                "running" => std::thread::sleep(Duration::from_millis(500)),
                "done" => return server.request(&format!("{job}&result=1"), None),
                other => return Err(server.explain(&format!("says {path} is {other}"))),
            }
        }
    }
}

impl MusicTool for AceStep {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn needs_mib(&self) -> u64 {
        Self::NEEDS_MIB
    }

    fn plan(&self, request: &MusicRequest, output: &Path, lock: &GpuLock) -> Result<(), String> {
        let body = json!({
            "caption": request.prompt,
            "lyrics": "[Instrumental]",
            "duration": request.seconds,
            "bpm": request.bpm.unwrap_or(0),
            "keyscale": request.key.as_deref().unwrap_or(""),
            "seed": request.seed,
            "lm_seed": request.seed,
            "output_format": "wav16",
            // Its default cuts off the loudest samples.
            "peak_clip": 0,
        });
        let log = output.with_extension("log");
        let plans = self.run("/lm", &body.to_string(), &log, lock)?;
        std::fs::write(output, plans)
            .map_err(|err| format!("cannot write {}: {err}", output.display()))
    }

    fn play(&self, plan: &Path, output: &Path, lock: &GpuLock) -> Result<(), String> {
        let body = std::fs::read_to_string(plan)
            .map_err(|err| format!("cannot read {}: {err}", plan.display()))?;
        let answer = self.run("/synth", &body, &output.with_extension("log"), lock)?;
        // The answer has the WAV file and then the model's own numbers. A WAV
        // file says how long it is.
        let start = answer
            .windows(4)
            .position(|bytes| bytes == b"RIFF")
            .ok_or("ace-server gave no sound")?;
        let sound = &answer[start..];
        let size = sound
            .get(4..8)
            .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let sound = sound
            .get(..size as usize + 8)
            .ok_or("ace-server gave half a sound")?;
        std::fs::write(output, sound)
            .map_err(|err| format!("cannot write {}: {err}", output.display()))
    }
}
