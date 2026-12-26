//! Making a textured 3D object from an image.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::catalog::Catalog;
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

/// TRELLIS.2 in trellis.cpp's `trellis-cli`.
pub struct Trellis2 {
    root: PathBuf,
    info: ToolInfo,
}

impl Trellis2 {
    /// The free GPU memory one object needs. Windows counted at most 1851 MiB
    /// for `trellis-cli` making a lantern and 2951 MiB making a barrel, on an
    /// RTX 2070.
    const NEEDS_MIB: u64 = 3300;

    const MODEL: &str = "TRELLIS.2 for 512";

    /// Calyx cannot read WebP textures in a GLB.
    const ARGUMENTS: [&str; 7] = [
        "--res",
        "512",
        "--atlas",
        "2048",
        "--webp",
        "off",
        "--require-gpu",
    ];

    /// The tool as `catalog` pins it, once it is installed in `root`.
    pub fn installed(catalog: &Catalog, root: &Path) -> Result<Self, String> {
        Ok(Self {
            root: root.to_path_buf(),
            info: ToolInfo::installed(
                catalog,
                root,
                Self::MODEL,
                &["trellis.cpp", "BiRefNet", "DINOv3"],
                &Self::ARGUMENTS,
            )?,
        })
    }
}

impl ImageTo3d for Trellis2 {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn needs_mib(&self) -> u64 {
        Self::NEEDS_MIB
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
        // It also leaves 35 MB of files that nothing reads.
        let stem = output.file_stem().unwrap_or_default().to_string_lossy();
        for file in [format!("{stem}.ply"), format!("{stem}_base.png")] {
            let _ = std::fs::remove_file(output.with_file_name(file));
        }
        Ok(())
    }
}
