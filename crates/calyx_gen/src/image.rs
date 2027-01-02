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

    const STEPS: &str = "4";

    /// The tool as `catalog` pins it, once it is installed in `root`.
    pub fn installed(catalog: &Catalog, root: &Path) -> Result<Self, String> {
        Ok(Self {
            root: root.to_path_buf(),
            info: installed(catalog, root, Self::pinned(catalog)?)?,
        })
    }

    /// What its images are stored under, whether it is installed or not.
    pub fn pinned(catalog: &Catalog) -> Result<ToolInfo, String> {
        pinned(catalog, Self::MODEL, "Qwen3 4B text encoder", Self::STEPS)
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
        let weights = Weights {
            diffusion: "flux2-klein/flux-2-klein-4b-Q4_0.gguf",
            encoder: "flux2-klein/Qwen3-4B-Q4_K_M.gguf",
        };
        sd_cli(&self.root, &weights, &self.info, request, output, lock)
    }
}

/// FLUX.3 Image klein in the same program. It keeps to the words more closely and
/// takes two to three times as long.
pub struct Flux3Klein {
    root: PathBuf,
    info: ToolInfo,
}

impl Flux3Klein {
    /// The free GPU memory a 1024 x 1024 image needs. Linux counted at most 3807 MiB
    /// on an RX 9070 XT.
    const NEEDS_MIB: u64 = 4000;

    /// The same with a reference image, which added at most 5033 MiB there.
    const NEEDS_MIB_WITH_REFERENCE: u64 = 5200;

    /// The tool as `catalog` pins it, once it is installed in `root`.
    pub fn installed(catalog: &Catalog, root: &Path) -> Result<Self, String> {
        let encoder = "Qwen3-VL 4B text encoder";
        let info = pinned(catalog, "FLUX.3 Image klein", encoder, "16")?;
        Ok(Self {
            root: root.to_path_buf(),
            info: installed(catalog, root, info)?,
        })
    }
}

impl ImageTool for Flux3Klein {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn needs_mib(&self, request: &ImageRequest) -> u64 {
        match request.reference {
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
        let weights = Weights {
            diffusion: "flux3-klein/flux3-image-klein-Q4_K.gguf",
            encoder: "flux3-klein/Qwen3-VL-4B-Instruct-Q4_K_M.gguf",
        };
        sd_cli(&self.root, &weights, &self.info, request, output, lock)
    }
}

/// `info`, once all of it is installed in `root`.
fn installed(catalog: &Catalog, root: &Path, info: ToolInfo) -> Result<ToolInfo, String> {
    for part in &info.parts {
        catalog.installed(root, &part.name)?;
    }
    Ok(info)
}

/// What the images of `model` in `sd-cli` are stored under.
fn pinned(catalog: &Catalog, model: &str, encoder: &str, steps: &str) -> Result<ToolInfo, String> {
    let mut parts = vec!["stable-diffusion.cpp"];
    if cfg!(windows) {
        parts.push(CUDA_RUNTIME);
    }
    parts.extend([encoder, "FLUX.2 VAE"]);
    // The weights stay in RAM and the image is decoded in tiles, so that a
    // GPU with 8 GB can be shared with other programs.
    let arguments = [
        "--cfg-scale",
        "1.0",
        "--sampling-method",
        "euler",
        "--steps",
        steps,
        "--offload-to-cpu",
        "--vae-tiling",
    ];
    let arguments = arguments.map(str::to_string);
    ToolInfo::of(|name| catalog.tool(name), model, &parts, &arguments)
}

/// The files of a model in `models` of the tools folder. Both FLUX models have the same VAE.
struct Weights {
    diffusion: &'static str,
    encoder: &'static str,
}

/// Runs `sd-cli` of the tools folder `root` for `request`.
fn sd_cli(
    root: &Path,
    weights: &Weights,
    info: &ToolInfo,
    request: &ImageRequest,
    output: &Path,
    lock: &GpuLock,
) -> Result<(), String> {
    let models = root.join("models");
    let mut command = Command::new(root.join("tools/sd/sd-cli"));
    command
        .arg("--diffusion-model")
        .arg(models.join(weights.diffusion))
        .arg("--llm")
        .arg(models.join(weights.encoder))
        .arg("--vae")
        .arg(models.join("flux2-klein/flux2-vae.safetensors"))
        .args(&info.arguments)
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
