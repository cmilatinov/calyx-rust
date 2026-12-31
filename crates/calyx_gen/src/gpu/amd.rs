//! An AMD GPU on Linux, as the kernel's `amdgpu` driver describes it in files.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{each_once, GpuProbe};

const MIB: u64 = 1 << 20;

/// A program with less GPU memory is not worth naming. Every window has a little.
const NAMED_FROM_MIB: u64 = 64;

pub struct AmdGpu {
    /// The folder of the driver's files.
    device: PathBuf,
    /// The folder of the running programs.
    processes: PathBuf,
    total_mib: u64,
}

impl AmdGpu {
    /// The GPU with the most memory in `drm`, which is `/sys/class/drm`. The tools
    /// run on that one too, and not on the small one in a processor.
    pub fn with_most_memory(drm: &Path) -> Option<Self> {
        let (total, device) = std::fs::read_dir(drm)
            .ok()?
            .flatten()
            .map(|card| card.path().join("device"))
            .filter_map(|device| Some((read_bytes(&device, "total").ok()?, device)))
            .max()?;
        Some(Self {
            device,
            processes: PathBuf::from("/proc"),
            total_mib: total / MIB,
        })
    }

    /// Whether it has as much memory as the PC's NVIDIA GPU, if there is one. If not,
    /// it is the small one in the processor, and the tools run on the other.
    pub fn has_at_least(&self, nvidia_mib: Option<u64>) -> bool {
        nvidia_mib.is_none_or(|nvidia_mib| self.total_mib >= nvidia_mib)
    }
}

impl GpuProbe for AmdGpu {
    fn free_mib(&self) -> Result<u64, String> {
        let total = read_bytes(&self.device, "total")?;
        let used = read_bytes(&self.device, "used")?;
        Ok(total.saturating_sub(used) / MIB)
    }

    fn total_mib(&self) -> Result<u64, String> {
        Ok(self.total_mib)
    }

    fn programs(&self) -> Result<Vec<String>, String> {
        // Its folder is a link to one named after its address, like `0000:03:00.0`.
        let failed = |err| format!("cannot read {}: {err}", self.device.display());
        let device = self.device.canonicalize().map_err(failed)?;
        let address = device.file_name().unwrap_or_default().to_string_lossy();
        let processes = std::fs::read_dir(&self.processes)
            .map_err(|err| format!("cannot read {}: {err}", self.processes.display()))?;
        let names = processes
            .flatten()
            .filter(|process| vram_mib(&process.path(), &address) >= NAMED_FROM_MIB)
            .filter_map(|process| std::fs::read_to_string(process.path().join("comm")).ok())
            .map(|name| name.trim().to_string());
        Ok(each_once(names.collect()))
    }
}

/// `mem_info_vram_<what>` in the folder `device`.
fn read_bytes(device: &Path, what: &str) -> Result<u64, String> {
    let path = device.join(format!("mem_info_vram_{what}"));
    let text = std::fs::read_to_string(&path)
        .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    text.trim()
        .parse()
        .map_err(|_| format!("{} holds {text:?}", path.display()))
}

/// The GPU memory that the program in the folder `process` has on the GPU at
/// `address`. It is 0 for a program of another user, whose files are private.
fn vram_mib(process: &Path, address: &str) -> u64 {
    let Ok(files) = std::fs::read_dir(process.join("fdinfo")) else {
        return 0;
    };
    // A program may have one connection to the GPU open more than once.
    let mut connections = BTreeMap::new();
    for file in files.flatten() {
        let Ok(text) = std::fs::read_to_string(file.path()) else {
            continue;
        };
        let field = |name: &str| {
            text.lines().find_map(|line| {
                let (field, value) = line.split_once(':')?;
                (field == name).then(|| value.trim())
            })
        };
        if field("drm-pdev") != Some(address) {
            continue;
        }
        // Kernels before 6.13 have only the second.
        let vram = field("drm-resident-vram").or_else(|| field("drm-memory-vram"));
        let id = field("drm-client-id").unwrap_or_default().to_string();
        connections.insert(id, vram.map_or(0, bytes));
    }
    connections.values().sum::<u64>() / MIB
}

/// `text`, such as `12 KiB`, in bytes.
fn bytes(text: &str) -> u64 {
    let (number, unit) = text.split_once(' ').unwrap_or((text, ""));
    let unit = match unit {
        "KiB" => 1 << 10,
        "MiB" => MIB,
        _ => 1,
    };
    number.parse::<u64>().unwrap_or(0) * unit
}

#[cfg(all(test, unix))]
mod tests;
