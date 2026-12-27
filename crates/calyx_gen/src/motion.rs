//! Making the motions of people from words.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;

use crate::catalog::Catalog;
use crate::gpu::GpuLock;
use crate::image::ToolInfo;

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

    /// The tool as `catalog` pins it, once it is installed in `root`.
    pub fn installed(catalog: &Catalog, root: &Path) -> Result<Self, String> {
        let arguments = [Self::STEPS];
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
        let prompt = folder.join("prompt.txt");
        std::fs::write(&prompt, &request.prompt)
            .map_err(|err| format!("cannot write {}: {err}", prompt.display()))?;
        let models = self.root.join("models/kimodo");
        // Its default, every logical processor, takes more than twice as long.
        let threads = std::thread::available_parallelism().map_or(4, |all| all.get().div_ceil(2));
        let mut command = Command::new(self.root.join("tools/kimodo/bin/kmd-generate.exe"));
        command
            .arg(models.join("kimodo-soma-rp-v1.1-f32.gguf"))
            .arg(models.join("Llama-3-Kimodo-Q4_K_M.gguf"))
            .arg(&prompt)
            .args([&request.frames.to_string(), Self::STEPS])
            .arg(request.seed.to_string())
            .arg(folder)
            .env("KIMODO_BACKEND", "cpu")
            .env("KIMODO_THREADS", threads.to_string());
        lock.run(command, "kmd-generate")
    }
}
