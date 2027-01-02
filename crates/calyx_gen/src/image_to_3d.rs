//! Making a textured 3D object from an image.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::catalog::Catalog;
use crate::glb::Glb;
use crate::gpu::GpuLock;
use crate::image::ToolInfo;

/// A generator of 3D objects.
pub trait ImageTo3d {
    fn info(&self) -> &ToolInfo;

    /// The free GPU memory to wait for.
    fn needs_mib(&self) -> u64;

    /// Writes the object in `image` to `output`, a GLB with PNG textures. A
    /// program it starts on the GPU has to share `lock`.
    fn generate(
        &self,
        image: &Path,
        seed: u32,
        output: &Path,
        lock: &GpuLock,
    ) -> Result<(), String>;
}

/// A model in trellis.cpp's `trellis-cli`.
pub struct TrellisCli {
    root: PathBuf,
    info: ToolInfo,
    needs_mib: u64,
    /// Whether its objects lie on their backs.
    lies: bool,
}

/// Calyx cannot read WebP textures in a GLB.
const OUTPUT: [&str; 5] = ["--atlas", "2048", "--webp", "off", "--require-gpu"];

const TRELLIS2: &str = "TRELLIS.2 for 512";

impl TrellisCli {
    /// TRELLIS.2 as `catalog` pins it, once it is installed in `root`.
    pub fn trellis2(catalog: &Catalog, root: &Path) -> Result<Self, String> {
        Ok(Self {
            root: root.to_path_buf(),
            info: ToolInfo::installed(
                catalog,
                root,
                TRELLIS2,
                &["trellis.cpp", "BiRefNet", "DINOv3"],
                &[&["--res", "512"], &OUTPUT[..]].concat(),
            )?,
            // Windows counted at most 1851 MiB for a lantern and 2951 MiB for a
            // barrel, on an RTX 2070. Linux counted 5477 MiB for a farmhouse, on an
            // RX 9070 XT.
            needs_mib: if cfg!(windows) { 3300 } else { 5600 },
            lies: false,
        })
    }

    /// Pixal3D, which follows the picture more closely and takes three times as long. It
    /// builds what the camera sees, so an object seen from above leans forward.
    pub fn pixal3d(catalog: &Catalog, root: &Path) -> Result<Self, String> {
        // Concept images have hardly any perspective. With the 49 degrees of a photo,
        // which trellis-cli assumes, objects came out distorted.
        let camera = ["--model", "pixal3d", "--res", "1024", "--fov", "15"];
        Ok(Self {
            root: root.to_path_buf(),
            info: ToolInfo::installed(
                catalog,
                root,
                "Pixal3D",
                // It has the decoders of TRELLIS.2.
                &["NAF", "trellis.cpp", TRELLIS2, "BiRefNet", "DINOv3"],
                &[&camera, &OUTPUT[..]].concat(),
            )?,
            // Linux counted at most 8408 MiB for a person, on an RX 9070 XT.
            needs_mib: 8800,
            // A mistake of trellis-cli v0.8.1, which v0.9.1 does not make any more.
            lies: true,
        })
    }
}

impl ImageTo3d for TrellisCli {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn needs_mib(&self) -> u64 {
        self.needs_mib
    }

    fn generate(
        &self,
        image: &Path,
        seed: u32,
        output: &Path,
        lock: &GpuLock,
    ) -> Result<(), String> {
        let mut command = Command::new(self.root.join("tools/trellis/trellis-cli"));
        command
            .arg(image)
            .arg(output)
            .arg("--models")
            .arg(self.root.join("models/trellis2-q8"))
            .args(&self.info.arguments)
            .args(["--seed", &seed.to_string()]);
        lock.run(command, "trellis-cli")?;
        if self.lies {
            let failed = |err: String| format!("cannot stand up {}: {err}", output.display());
            let file = std::fs::read(output).map_err(|err| failed(err.to_string()))?;
            let mut object = Glb::read(&file).map_err(failed)?;
            object.stand_up().map_err(failed)?;
            std::fs::write(output, object.write()).map_err(|err| failed(err.to_string()))?;
        }
        // It also leaves 35 MB of files that nothing reads.
        let stem = output.file_stem().unwrap_or_default().to_string_lossy();
        for file in [format!("{stem}.ply"), format!("{stem}_base.png")] {
            let _ = std::fs::remove_file(output.with_file_name(file));
        }
        Ok(())
    }
}
