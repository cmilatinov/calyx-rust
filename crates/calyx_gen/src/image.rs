//! Making images from words.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Serialize;

use crate::catalog::Catalog;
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
#[derive(Clone, Debug, Serialize)]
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
        let license = catalog.installed(root, model)?.license.clone();
        let parts = [model]
            .iter()
            .chain(parts)
            .map(|name| {
                let tool = catalog.installed(root, name)?;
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
            license,
            arguments: arguments.iter().map(|text| text.to_string()).collect(),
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

#[derive(Clone, Debug, Serialize)]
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
    /// An image the model sees beside the prompt.
    pub reference: Option<Reference>,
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
    /// The free GPU memory a 1024 x 1024 image needs. On an RTX 2070 the
    /// prototype's two images added 3534 and 3468 MiB to what other programs
    /// used (issue #986).
    const NEEDS_MIB: u64 = 3600;

    /// The same with a reference image, which added 4428 MiB in one run.
    const NEEDS_MIB_WITH_REFERENCE: u64 = 4500;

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
        let tools = [
            "stable-diffusion.cpp",
            "CUDA runtime for stable-diffusion.cpp",
            Self::MODEL,
            "Qwen3 4B text encoder",
            "FLUX.2 VAE",
        ]
        .into_iter()
        .map(|name| catalog.installed(root, name))
        .collect::<Result<Vec<_>, _>>()?;
        let license = tools
            .iter()
            .find(|tool| tool.name == Self::MODEL)
            .map(|tool| tool.license.clone())
            .unwrap_or_default();
        Ok(Self {
            root: root.to_path_buf(),
            info: ToolInfo {
                model: Self::MODEL.to_string(),
                license,
                arguments: Self::ARGUMENTS.map(String::from).to_vec(),
                parts: tools
                    .into_iter()
                    .map(|tool| Part {
                        name: tool.name.clone(),
                        version: tool.version.clone(),
                        license: tool.license.clone(),
                        sha256: tool.files.iter().map(|file| file.sha256.clone()).collect(),
                    })
                    .collect(),
            },
        })
    }
}

impl ImageTool for Flux2Klein {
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
            .arg(output)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(reference) = &request.reference {
            command.arg("-r").arg(&reference.path);
        }
        lock.share_with(&mut command)?;
        let result = command
            .output()
            .map_err(|err| format!("cannot run sd-cli: {err}"))?;
        if !result.status.success() {
            let log = [result.stdout, result.stderr].concat();
            let log = String::from_utf8_lossy(&log);
            let lines: Vec<&str> = log.lines().collect();
            return Err(format!(
                "sd-cli failed with {}\n{}",
                result.status,
                lines[lines.len().saturating_sub(20)..].join("\n")
            ));
        }
        Ok(())
    }
}
