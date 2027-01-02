//! Making images from words.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::catalog::{Catalog, Tool, CUDA_RUNTIME};
use crate::gpu::GpuLock;

/// A generator of images.
pub trait ImageTool {
    fn info(&self) -> &ToolInfo;

    /// The free GPU memory to wait for before making `request`.
    fn needs_mib(&self, request: &ImageRequest) -> u64;

    /// Writes the PNG image of `request` to `output`. A program it starts on
    /// the GPU has to share `lock`.
    fn generate(&self, request: &ImageRequest, output: &Path, lock: &GpuLock)
        -> Result<(), String>;
}

/// What an asset's record says about the tool that made it.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ToolInfo {
    pub model: String,
    /// The license of the model.
    pub license: String,
    /// The settings that are the same for every image.
    pub arguments: Vec<String>,
    /// Every program and model file that affects the result.
    pub parts: Vec<Part>,
}

impl ToolInfo {
    /// `model` with `arguments`, and the `parts` it runs with, as `catalog`
    /// pins them, once they are installed in `root`.
    pub fn installed(
        catalog: &Catalog,
        root: &Path,
        model: &str,
        parts: &[&str],
        arguments: &[&str],
    ) -> Result<Self, String> {
        let arguments: Vec<_> = arguments.iter().map(|text| text.to_string()).collect();
        Self::of(
            |name| catalog.installed(root, name),
            model,
            parts,
            &arguments,
        )
    }

    /// The same for a model that runs on a rented machine.
    pub fn on_colab(
        catalog: &Catalog,
        model: &str,
        parts: &[&str],
        arguments: &[String],
    ) -> Result<Self, String> {
        Self::of(|name| catalog.on_colab(name), model, parts, arguments)
    }

    pub(crate) fn of<'a>(
        find: impl Fn(&str) -> Result<&'a Tool, String>,
        model: &str,
        parts: &[&str],
        arguments: &[String],
    ) -> Result<Self, String> {
        let parts = [model]
            .iter()
            .chain(parts)
            .map(|name| {
                let tool = find(name)?;
                Ok(Part {
                    name: tool.name.clone(),
                    version: tool.version.clone(),
                    license: tool.license.clone(),
                    sha256: tool.files.iter().map(|file| file.sha256.clone()).collect(),
                })
            })
            .collect::<Result<_, String>>()?;
        Ok(Self {
            model: model.to_string(),
            license: find(model)?.license.clone(),
            arguments: arguments.to_vec(),
            parts,
        })
    }

    /// The files of every part, which decide what the tool makes.
    pub fn versions(&self) -> Vec<(&str, &[String])> {
        self.parts
            .iter()
            .map(|part| (part.name.as_str(), part.sha256.as_slice()))
            .collect()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Part {
    pub name: String,
    pub version: String,
    pub license: String,
    pub sha256: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ImageRequest {
    pub prompt: String,
    pub seed: u64,
    pub width: u32,
    pub height: u32,
    /// The edges that continue on the opposite side.
    #[serde(skip_serializing_if = "Wrap::is_none")]
    pub wrap: Wrap,
    /// An image the model sees beside the prompt.
    pub reference: Option<Reference>,
}

/// Which edges of an image meet without a seam.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Wrap {
    #[default]
    None,
    /// The left edge meets the right one, as in a panorama.
    LeftRight,
    /// And the top edge meets the bottom one, as in a tile.
    All,
}

impl Wrap {
    /// The records and stored stages leave it out, so that images stored
    /// before there was a choice are still found.
    fn is_none(&self) -> bool {
        *self == Self::None
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Reference {
    /// Where it is. Not part of what identifies it.
    #[serde(skip)]
    pub path: PathBuf,
    pub sha256: String,
}

/// FLUX.2 klein 4B in stable-diffusion.cpp's `sd-cli`.
pub struct Flux2Klein {
    root: PathBuf,
    info: ToolInfo,
}

impl Flux2Klein {
    /// The free GPU memory a 1024 x 1024 image needs. On an RTX 2070 most
    /// images added 3500 to 3900 MiB to what other programs used (issues #986
    /// and #991).
    const NEEDS_MIB: u64 = 3900;

    /// The same with a reference image, which added 4428 MiB in one run.
    const NEEDS_MIB_WITH_REFERENCE: u64 = 4500;

    /// What a 2048 x 1024 image with a reference needs. Eight runs added up to
    /// 5362 MiB.
    const NEEDS_MIB_PANORAMA: u64 = 5400;

    const MODEL: &str = "FLUX.2 klein 4B";

    /// The weights stay in RAM and the image is decoded in tiles, so that a
    /// GPU with 8 GB can be shared with other programs.
    const ARGUMENTS: [&str; 8] = [
        "--cfg-scale",
        "1.0",
        "--sampling-method",
        "euler",
        "--steps",
        "4",
        "--offload-to-cpu",
        "--vae-tiling",
    ];

    /// The tool as `catalog` pins it, once it is installed in `root`.
    pub fn installed(catalog: &Catalog, root: &Path) -> Result<Self, String> {
        let info = Self::pinned(catalog)?;
        for part in &info.parts {
            catalog.installed(root, &part.name)?;
        }
        Ok(Self {
            root: root.to_path_buf(),
            info,
        })
    }

    /// What its images are stored under, whether it is installed or not.
    pub fn pinned(catalog: &Catalog) -> Result<ToolInfo, String> {
        let mut parts = vec!["stable-diffusion.cpp"];
        if cfg!(windows) {
            parts.push(CUDA_RUNTIME);
        }
        parts.extend(["Qwen3 4B text encoder", "FLUX.2 VAE"]);
        let arguments = Self::ARGUMENTS.map(str::to_string);
        ToolInfo::of(|name| catalog.tool(name), Self::MODEL, &parts, &arguments)
    }
}

impl ImageTool for Flux2Klein {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn needs_mib(&self, request: &ImageRequest) -> u64 {
        match request.reference {
            _ if request.width > 1024 => Self::NEEDS_MIB_PANORAMA,
            Some(_) => Self::NEEDS_MIB_WITH_REFERENCE,
            None => Self::NEEDS_MIB,
        }
    }

    fn generate(
        &self,
        request: &ImageRequest,
        output: &Path,
        lock: &GpuLock,
    ) -> Result<(), String> {
        let models = self.root.join("models/flux2-klein");
        let mut command = Command::new(self.root.join("tools/sd/sd-cli"));
        command
            .arg("--diffusion-model")
            .arg(models.join("flux-2-klein-4b-Q4_0.gguf"))
            .arg("--llm")
            .arg(models.join("Qwen3-4B-Q4_K_M.gguf"))
            .arg("--vae")
            .arg(models.join("flux2-vae.safetensors"))
            .args(&self.info.arguments)
            .args(["-p", &request.prompt])
            .args(["-s", &request.seed.to_string()])
            .args(["-W", &request.width.to_string()])
            .args(["-H", &request.height.to_string()])
            .arg("-o")
            .arg(output);
        if let Some(reference) = &request.reference {
            command.arg("-r").arg(&reference.path);
        }
        match request.wrap {
            Wrap::None => {}
            Wrap::LeftRight => {
                command.arg("--circularx");
            }
            Wrap::All => {
                command.arg("--circular");
            }
        }
        lock.run(command, "sd-cli")
    }
}
