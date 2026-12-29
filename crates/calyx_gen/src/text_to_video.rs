//! Making videos of a person from words, for the motion in them.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;

use crate::catalog::{Catalog, CUDA_RUNTIME};
use crate::gpu::{Gpu, GpuLock};
use crate::image::ToolInfo;
use crate::stage::Stages;

/// A generator of videos of one person.
pub trait TextToVideo {
    fn info(&self) -> &ToolInfo;

    /// The free GPU memory to wait for.
    fn needs_mib(&self) -> u64;

    /// Writes [`FOOTAGE`] of `request`, which lasts [`LONGEST`] frames, to `folder`. A
    /// program it starts has to share `lock`.
    fn generate(
        &self,
        request: &FootageRequest,
        folder: &Path,
        lock: &GpuLock,
    ) -> Result<(), String>;
}

/// The video in the folder of its stage.
pub const FOOTAGE: &str = "video.avi";

/// How many frames every generated video has, at 30 in a second. A longer one needs more
/// GPU memory.
pub const LONGEST: u32 = 90;

#[derive(Clone, Debug, Serialize)]
pub struct FootageRequest {
    /// What the person does.
    pub prompt: String,
    pub seed: u32,
}

/// What it takes to have a video made.
pub struct Filmer<'a> {
    pub tool: &'a dyn TextToVideo,
    pub gpu: &'a Gpu,
    pub stages: &'a Stages,
}

impl Filmer<'_> {
    /// The video of `request`, made now unless an earlier run made it.
    pub fn film(&self, request: &FootageRequest, out: &mut dyn Write) -> Result<PathBuf, String> {
        let info = self.tool.info();
        let decides = (request, &info.arguments, info.versions());
        let stage = self.stages.stage("video", &decides);
        if let Some(folder) = stage.finished() {
            let _ = writeln!(out, "video generated before");
            return Ok(folder.join(FOOTAGE));
        }
        let _ = writeln!(out, "generating a video with {}", info.model);
        let lock = self.gpu.reserve(self.tool.needs_mib(), out)?;
        // Another process may have made it while this one waited.
        let folder = match stage.finished() {
            Some(folder) => folder,
            None => stage.run(|folder| {
                self.tool.generate(request, folder, &lock)?;
                if folder.join(FOOTAGE).is_file() {
                    Ok(())
                } else {
                    Err(format!("{} wrote no video", info.model))
                }
            })?,
        };
        Ok(folder.join(FOOTAGE))
    }
}

/// Wan 2.2 14B in stable-diffusion.cpp's `sd-cli`.
pub struct Wan {
    root: PathBuf,
    info: ToolInfo,
}

impl Wan {
    /// Nine videos added up to 5907 MiB to what other programs used, on an RTX 2070.
    const NEEDS_MIB: u64 = 6000;

    const MODEL: &str = "Wan 2.2 14B";
    const PARTS: [&str; 5] = [
        "stable-diffusion.cpp",
        CUDA_RUNTIME,
        "Wan 2.2 Lightning",
        "UMT5-XXL text encoder",
        "Wan 2.1 VAE",
    ];

    /// What the prompt says around the move, so that GEM-X sees the whole body. The first
    /// trials without it had cut off feet and people too small to see.
    const BEFORE: &str = "Full-body video of one athletic man in a fitted dark blue t-shirt, \
        grey leggings and bare feet, in a bright empty gym with a plain light wall. He fills \
        most of the height of the picture, and his head, hands and feet are always visible. ";
    const AFTER: &str = " The camera stands still on a tripod at waist height. Even bright \
        light, one continuous shot, crisp frames, no motion blur, real speed.\
        <lora:lightning_250928_low:1><lora:|high_noise|lightning_250928_high:1>";

    /// The Lightning files need only four steps and no negative prompt. 49 frames at 16 in
    /// a second last a bit longer than [`LONGEST`]. The weights stay in RAM and the video
    /// is decoded in tiles, for a GPU with 8 GB.
    const ARGUMENTS: [&str; 24] = [
        "-W",
        "480",
        "-H",
        "640",
        "--video-frames",
        "49",
        "--fps",
        "16",
        "--steps",
        "2",
        "--high-noise-steps",
        "2",
        "--cfg-scale",
        "1.0",
        "--flow-shift",
        "5.0",
        "--sampling-method",
        "euler",
        "--diffusion-fa",
        "--offload-to-cpu",
        "--vae-tiling",
        "--temporal-tiling",
        "-M",
        "vid_gen",
    ];

    /// The tool as `catalog` pins it, once it is installed in `root`.
    pub fn installed(catalog: &Catalog, root: &Path) -> Result<Self, String> {
        let arguments: Vec<_> = [Self::BEFORE, Self::AFTER]
            .into_iter()
            .chain(Self::ARGUMENTS)
            .collect();
        Ok(Self {
            info: ToolInfo::installed(catalog, root, Self::MODEL, &Self::PARTS, &arguments)?,
            root: root.to_path_buf(),
        })
    }
}

impl TextToVideo for Wan {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn needs_mib(&self) -> u64 {
        Self::NEEDS_MIB
    }

    fn generate(
        &self,
        request: &FootageRequest,
        folder: &Path,
        lock: &GpuLock,
    ) -> Result<(), String> {
        let models = self.root.join("models/wan2.2");
        let prompt = [Self::BEFORE, &request.prompt, Self::AFTER].concat();
        let mut command = Command::new(self.root.join("tools/sd/sd-cli"));
        command
            .arg("--diffusion-model")
            .arg(models.join("Wan2.2-T2V-A14B-LowNoise-Q4_K_S.gguf"))
            .arg("--high-noise-diffusion-model")
            .arg(models.join("Wan2.2-T2V-A14B-HighNoise-Q4_K_S.gguf"))
            .arg("--vae")
            .arg(models.join("Wan2.1_VAE.safetensors"))
            .arg("--t5xxl")
            .arg(models.join("umt5-xxl-encoder-Q5_K_M.gguf"))
            .arg("--lora-model-dir")
            .arg(&models)
            .args(Self::ARGUMENTS)
            .args(["-p", &prompt])
            .args(["-s", &request.seed.to_string()])
            .arg("-o")
            .arg(folder.join(FOOTAGE));
        lock.run(command, "sd-cli")
    }
}
