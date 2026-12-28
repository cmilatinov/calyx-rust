//! Making the motions of people from words.

use std::env::consts::EXE_SUFFIX;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::catalog::Catalog;
use crate::gpu::{self, GpuLock, POLL};
use crate::image::ToolInfo;
use crate::stage::Stages;

/// The files of a motion: the place of its hips and the turns of its 30 bones in every frame,
/// as `person.py` reads them.
pub const MOTION: [&str; 2] = ["root_positions.f32", "local_rotations_xyzw.f32"];

/// A generator of human motions.
pub trait MotionTool {
    fn info(&self) -> &ToolInfo;

    /// Writes [`MOTION`] of `request` to `folder`. A program it starts has to
    /// share `lock`.
    fn generate(
        &self,
        request: &MotionRequest,
        folder: &Path,
        lock: &GpuLock,
    ) -> Result<(), String>;
}

#[derive(Clone, Debug, Serialize)]
pub struct MotionRequest {
    pub prompt: String,
    pub seed: u32,
    /// At 30 in a second.
    pub frames: u32,
    /// What they do after that, one after the other.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub then: Vec<Act>,
}

/// A sentence, and how long it lasts.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Act {
    pub says: String,
    pub frames: u32,
}

/// Reads [`MOTION`]. The scripts that need it import it from beside them.
const READER: &str = include_str!("recorded.py");

/// Puts what a script needs to read a motion into `folder`.
pub(crate) fn write_reader(folder: &Path) -> Result<(), String> {
    let path = folder.join("recorded.py");
    std::fs::write(&path, READER).map_err(|err| format!("cannot write {}: {err}", path.display()))
}

/// What it takes to have a motion made.
pub struct Recorder<'a> {
    pub tool: &'a dyn MotionTool,
    /// The file whose lock allows to make a motion. It is not that of the GPU, whose
    /// owner may wait for memory for hours.
    pub lock_file: PathBuf,
    pub stages: &'a Stages,
}

impl Recorder<'_> {
    /// The folder of the motion of `request`, made now unless an earlier run made it.
    pub fn record(&self, request: &MotionRequest, out: &mut dyn Write) -> Result<PathBuf, String> {
        let info = self.tool.info();
        let stage = self
            .stages
            .stage("motion", &(request, &info.arguments, info.versions()));
        if let Some(folder) = stage.finished() {
            let _ = writeln!(out, "generated before");
            return Ok(folder);
        }
        let _ = writeln!(out, "generating it with {}", info.model);
        let lock = gpu::take_turn(&self.lock_file, POLL, out)?;
        // Another process may have made it while this one waited.
        if let Some(folder) = stage.finished() {
            return Ok(folder);
        }
        stage.run(|folder| {
            self.tool.generate(request, folder, &lock)?;
            if MOTION.iter().all(|file| folder.join(file).is_file()) {
                Ok(())
            } else {
                Err(format!("{} wrote no motion", info.model))
            }
        })
    }
}

/// NVIDIA's Kimodo in kimodo.cpp's `kmd-generate`. It runs on the processor, so that
/// it does not matter who uses the GPU.
pub struct Kimodo {
    root: PathBuf,
    info: ToolInfo,
}

impl Kimodo {
    const MODEL: &str = "Kimodo SOMA RP v1.1";
    const PARTS: [&str; 2] = ["kimodo.cpp", "Llama 3 text encoder for Kimodo"];
    /// With 10 steps people glide.
    const STEPS: &str = "50";
    /// How many frames one sentence takes to turn into the next.
    const BLEND: &str = "10";

    /// The tool as `catalog` pins it, once it is installed in `root`.
    pub fn installed(catalog: &Catalog, root: &Path) -> Result<Self, String> {
        let arguments = [Self::STEPS, Self::BLEND];
        Ok(Self {
            info: ToolInfo::installed(catalog, root, Self::MODEL, &Self::PARTS, &arguments)?,
            root: root.to_path_buf(),
        })
    }
}

impl MotionTool for Kimodo {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn generate(
        &self,
        request: &MotionRequest,
        folder: &Path,
        lock: &GpuLock,
    ) -> Result<(), String> {
        let write = |name: &str, says: &str| {
            let path = folder.join(name);
            std::fs::write(&path, says)
                .map(|()| path.clone())
                .map_err(|err| format!("cannot write {}: {err}", path.display()))
        };
        let prompt = write("prompt.txt", &request.prompt)?;
        let models = self.root.join("models/kimodo");
        // Its default, every logical processor, takes more than twice as long.
        let threads = std::thread::available_parallelism().map_or(4, |all| all.get().div_ceil(2));
        let program = format!("tools/kimodo/bin/kmd-generate{EXE_SUFFIX}");
        let mut command = Command::new(self.root.join(program));
        command
            .arg(models.join("kimodo-soma-rp-v1.1-f32.gguf"))
            .arg(models.join("Llama-3-Kimodo-Q4_K_M.gguf"))
            .env("KIMODO_BACKEND", "cpu")
            .env("KIMODO_THREADS", threads.to_string());
        let (frames, seed) = (request.frames.to_string(), request.seed.to_string());
        if request.then.is_empty() {
            command.arg(&prompt).args([&frames, Self::STEPS, &seed]);
            command.arg(folder);
        } else {
            command.args(["--sequence", Self::BLEND, Self::STEPS, &seed]);
            command.arg(folder).arg(frames).arg(&prompt);
            for (number, act) in request.then.iter().enumerate() {
                let prompt = write(&format!("prompt{}.txt", number + 2), &act.says)?;
                command.arg(act.frames.to_string()).arg(prompt);
            }
        }
        lock.run(command, "kmd-generate")
    }
}
