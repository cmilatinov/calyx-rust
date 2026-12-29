//! Making sound effects from words.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;

use crate::catalog::Catalog;
use crate::gpu::GpuLock;
use crate::image::ToolInfo;
use crate::server::Server;

/// A generator of sound effects.
pub trait SoundTool {
    fn info(&self) -> &ToolInfo;

    /// The free GPU memory to wait for before making a sound.
    fn needs_mib(&self) -> u64;

    /// The longest sound it makes.
    fn longest_seconds(&self) -> f32;

    /// Writes the sound of `request` to `output`, as a WAV file. A program it
    /// starts on the GPU has to share `lock`.
    fn generate(&self, request: &SoundRequest, output: &Path, lock: &GpuLock)
        -> Result<(), String>;
}

#[derive(Clone, Debug, Serialize)]
pub struct SoundRequest {
    pub prompt: String,
    pub seed: u64,
    pub seconds: f32,
}

/// MOSS-SoundEffect v2.0 in openmoss's `moss-tts-server`.
pub struct MossSoundEffect {
    root: PathBuf,
    info: ToolInfo,
}

impl MossSoundEffect {
    const NEEDS_MIB: u64 = 5000;

    const MODEL: &str = "MOSS-SoundEffect v2.0";

    /// The 4 GB of the text encoder stay in RAM.
    const ARGUMENTS: [&str; 3] = ["--n-gpu-layers", "0", "--no-webui"];

    /// The tool as `catalog` pins it, once it is installed in `root`.
    pub fn installed(catalog: &Catalog, root: &Path) -> Result<Self, String> {
        Ok(Self {
            root: root.to_path_buf(),
            info: ToolInfo::installed(catalog, root, Self::MODEL, &["openmoss"], &Self::ARGUMENTS)?,
        })
    }
}

impl SoundTool for MossSoundEffect {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn needs_mib(&self) -> u64 {
        Self::NEEDS_MIB
    }

    fn longest_seconds(&self) -> f32 {
        30.0
    }

    fn generate(
        &self,
        request: &SoundRequest,
        output: &Path,
        lock: &GpuLock,
    ) -> Result<(), String> {
        let mut command = Command::new(self.root.join("tools/moss/moss-tts-server"));
        command
            .arg("--model")
            .arg(
                self.root
                    .join("models/moss-soundeffect/moss-soundeffect-2.0.gguf"),
            )
            .args(&self.info.arguments)
            // It would choose the GPU with the most free memory, which can be the one in
            // the processor, because that counts the RAM. It then fails to start.
            .args(["--main-gpu", "0"])
            // The text encoder then does not use the GPU for longer prompts
            // either, for which it would keep 0.9 GB.
            .env("GGML_OP_OFFLOAD_MIN_BATCH", i32::MAX.to_string());
        let log = output.with_extension("log");
        let mut server = Server::start("moss-tts-server", command, &log, lock)?;
        let body = serde_json::to_string(request).expect("requests serialize");
        let sound = server.request("/sfx", Some(&body))?;
        std::fs::write(output, sound)
            .map_err(|err| format!("cannot write {}: {err}", output.display()))
    }
}
