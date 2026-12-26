//! Runs a command with a fake image tool that paints a picture, in a project
//! and a tools folder of its own.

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

    fn programs(&self) -> Result<Vec<String>, String> {
        Ok(Vec::new())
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
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("painted {name}"));
    let _ = std::fs::remove_dir_all(&root);
    let game = root.join("game");
    std::fs::create_dir_all(game.join("asset_sources")).unwrap();
    std::fs::write(game.join("project.toml"), "").unwrap();
    let asset = game.join("asset_sources/made.toml");
    std::fs::write(&asset, text).unwrap();
    let painter = Painter {
        info: ToolInfo {
            model: "painter".into(),
            license: "MIT".into(),
            arguments: Vec::new(),
            parts: Vec::new(),
        },
        paint,
        requests: RefCell::default(),
    };
    let studio = Studio {
        project: &Project::open(&game)?,
        tool: &painter,
        gpu: &Gpu {
            probe: Box::new(FreeGpu),
            lock_file: root.join("gpu.lock"),
            poll: Duration::from_millis(1),
        },
        stages: &Stages::new(&root.join("tools")),
    };
    command(&studio, &[asset], &mut Vec::new())?;
    Ok((
        game.join("assets/calyx_gen/made"),
        painter.requests.into_inner(),
    ))
}

pub fn record(folder: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(folder.join("record.json")).unwrap()).unwrap()
}
