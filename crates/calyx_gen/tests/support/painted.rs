//! Runs a command with a fake image tool that paints a picture, in a project
//! and a tools folder of its own.

// Not every test file needs all of it.
#![allow(dead_code)]

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use calyx_gen::concept::Studio;
use calyx_gen::gpu::{Gpu, GpuLock, GpuProbe};
use calyx_gen::image::{ImageRequest, ImageTool, ToolInfo};
use calyx_gen::project::Project;
use calyx_gen::stage::Stages;
use image::{Rgb, RgbImage};

/// The picture that `paint` gives for each pixel, and the requests for it.
struct Painter<'a> {
    info: ToolInfo,
    paint: &'a dyn Fn(u32, u32) -> [u8; 3],
    requests: RefCell<Vec<ImageRequest>>,
}

impl ImageTool for Painter<'_> {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn needs_mib(&self, _: &ImageRequest) -> u64 {
        0
    }

    fn generate(&self, request: &ImageRequest, output: &Path, _: &GpuLock) -> Result<(), String> {
        if let Some(reference) = &request.reference {
            assert!(reference.path.is_file());
        }
        self.requests.borrow_mut().push(request.clone());
        RgbImage::from_fn(request.width, request.height, |x, y| {
            Rgb((self.paint)(x, y))
        })
        .save(output)
        .map_err(|err| err.to_string())
    }
}

struct FreeGpu;

impl GpuProbe for FreeGpu {
    fn free_mib(&self) -> Result<u64, String> {
        Ok(8000)
    }

    fn total_mib(&self) -> Result<u64, String> {
        Ok(8192)
    }

    fn programs(&self) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
}

/// A project and a tools folder of its own.
pub struct Game {
    pub root: PathBuf,
    /// What the image tool says about itself.
    pub tool: ToolInfo,
}

impl Game {
    pub fn new(name: &str) -> Self {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("painted {name}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("game/asset_sources")).unwrap();
        std::fs::write(root.join("game/project.toml"), "").unwrap();
        let tool = ToolInfo {
            model: "painter".into(),
            license: "MIT".into(),
            arguments: Vec::new(),
            parts: Vec::new(),
        };
        Self { root, tool }
    }

    pub fn sources(&self) -> PathBuf {
        self.root.join("game/asset_sources")
    }

    /// Writes the asset file `name`.
    pub fn asset(&self, name: &str, text: &str) -> PathBuf {
        let path = self.sources().join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    pub fn output(&self, name: &str) -> PathBuf {
        self.root.join("game/assets/calyx_gen").join(name)
    }

    pub fn project(&self) -> Project {
        Project::open(&self.root.join("game")).unwrap()
    }

    pub fn gpu(&self) -> Gpu {
        Gpu {
            probe: Box::new(FreeGpu),
            lock_file: self.root.join("gpu.lock"),
            poll: Duration::from_millis(1),
        }
    }

    /// Runs `command` on `assets`. Gives the requests that reached the image
    /// tool, whose images have the color `paint` at each pixel.
    pub fn run(
        &self,
        command: impl Fn(&Studio, &[PathBuf], &mut dyn std::io::Write) -> Result<(), String>,
        assets: &[PathBuf],
        paint: &dyn Fn(u32, u32) -> [u8; 3],
    ) -> Result<Vec<ImageRequest>, String> {
        let painter = Painter {
            info: self.tool.clone(),
            paint,
            requests: RefCell::default(),
        };
        let studio = Studio {
            project: &self.project(),
            tool: &painter,
            flux3: Err("FLUX.3 is not installed".into()),
            gpu: &self.gpu(),
            stages: &Stages::new(&self.root.join("tools")),
        };
        command(&studio, assets, &mut Vec::new())?;
        Ok(painter.requests.into_inner())
    }
}

type Command = fn(&Studio, &[PathBuf], &mut dyn std::io::Write) -> Result<(), String>;

/// Runs `command` on an asset file with `text`. Gives the asset's output
/// folder and the requests that reached the image tool.
pub fn run(
    command: Command,
    name: &str,
    text: &str,
    paint: &dyn Fn(u32, u32) -> [u8; 3],
) -> Result<(PathBuf, Vec<ImageRequest>), String> {
    let game = Game::new(name);
    let asset = game.asset("made.toml", text);
    let requests = game.run(command, &[asset], paint)?;
    Ok((game.output("made"), requests))
}

pub fn record(folder: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(folder.join("record.json")).unwrap()).unwrap()
}
