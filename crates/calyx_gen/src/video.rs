//! Making the motions of people from a video of them.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;

use crate::catalog::Catalog;
use crate::gpu::{Gpu, GpuLock};
use crate::hash;
use crate::image::ToolInfo;
use crate::motion::MOTION;
use crate::stage::{Stage, Stages};

/// A program that sees how a person in a video moves.
pub trait VideoTool {
    fn info(&self) -> &ToolInfo;

    /// The free GPU memory to wait for.
    fn needs_mib(&self) -> u64;

    /// How many frames `video` has at 30 in a second.
    fn frames_in(&self, video: &Path) -> Result<u32, String>;

    /// Writes [`MOTION`] of `request` to `folder`. A program it starts has to
    /// share `lock`.
    fn generate(&self, request: &VideoRequest, folder: &Path, lock: &GpuLock)
        -> Result<(), String>;
}

#[derive(Clone, Debug, Serialize)]
pub struct VideoRequest {
    /// Where the video is. Not part of what identifies it.
    #[serde(skip)]
    pub path: PathBuf,
    pub sha256: String,
    /// At 30 in a second, from the start of the video.
    pub frames: u32,
}

impl VideoRequest {
    pub fn new(path: PathBuf, frames: u32) -> Result<Self, String> {
        Ok(Self {
            sha256: hash::of_file(&path)?,
            path,
            frames,
        })
    }
}

/// What it takes to turn a video into a motion.
pub struct Watcher<'a> {
    pub tool: &'a dyn VideoTool,
    pub gpu: &'a Gpu,
    pub stages: &'a Stages,
}

impl Watcher<'_> {
    fn stage(&self, request: &VideoRequest) -> Stage {
        let info = self.tool.info();
        let decides = (request, &info.arguments, info.versions());
        self.stages.stage("video-motion", &decides)
    }

    /// Whether the video is long enough, which shows before anything waits for the GPU.
    pub fn check(&self, request: &VideoRequest) -> Result<(), String> {
        if self.stage(request).finished().is_some() {
            return Ok(());
        }
        let has = self.tool.frames_in(&request.path)?;
        if has < request.frames {
            return Err(format!(
                "{} has only {has} frames at 30 in a second, but frames is {}",
                request.path.display(),
                request.frames
            ));
        }
        Ok(())
    }

    /// The folder of the motion of `request`, made now unless an earlier run made it.
    pub fn watch(&self, request: &VideoRequest, out: &mut dyn Write) -> Result<PathBuf, String> {
        let info = self.tool.info();
        let stage = self.stage(request);
        if let Some(folder) = stage.finished() {
            let _ = writeln!(out, "generated before");
            return Ok(folder);
        }
        let _ = writeln!(out, "generating it with {}", info.model);
        let lock = self.gpu.reserve(self.tool.needs_mib(), out)?;
        // Another process may have made it while this one waited.
        if let Some(folder) = stage.finished() {
            return Ok(folder);
        }
        stage.run(|folder| {
            self.tool.generate(request, folder, &lock)?;
            if MOTION.iter().all(|file| folder.join(file).is_file()) {
                Ok(())
            } else {
                Err(format!("{} wrote no motion", info.model))
            }
        })
    }
}

/// The bones of a motion, in the order of `RECORDED` in `recorded.py`.
const BONES: [&str; 30] = [
    "Hips",
    "Spine1",
    "Spine2",
    "Chest",
    "Neck1",
    "Neck2",
    "Head",
    "Jaw",
    "LeftEye",
    "RightEye",
    "LeftShoulder",
    "LeftArm",
    "LeftForeArm",
    "LeftHand",
    "LeftHandThumbEnd",
    "LeftHandMiddleEnd",
    "RightShoulder",
    "RightArm",
    "RightForeArm",
    "RightHand",
    "RightHandThumbEnd",
    "RightHandMiddleEnd",
    "LeftLeg",
    "LeftShin",
    "LeftFoot",
    "LeftToeBase",
    "RightLeg",
    "RightShin",
    "RightFoot",
    "RightToeBase",
];

/// The ends of the hands. They hang on finger bones in SOMA and on the hand in a motion, so
/// the turns of one mean nothing for the other.
fn is_hand_end(bone: &str) -> bool {
    bone.ends_with("ThumbEnd") || bone.ends_with("MiddleEnd")
}

/// The turns of a motion's [`BONES`] as x, y, z, w, from those of `joints`: an axis times an
/// angle for each joint of each frame. Both skeletons have the same T-pose and axes.
fn turns_of_bones(joints: &[String], turns: &[f32]) -> Result<Vec<f32>, String> {
    let sources = BONES
        .iter()
        .map(|bone| {
            if is_hand_end(bone) {
                return Ok(None);
            }
            let at = joints.iter().position(|joint| joint == bone);
            at.map(Some)
                .ok_or_else(|| format!("the motion of the video has no {bone}"))
        })
        .collect::<Result<Vec<_>, String>>()?;
    if joints.is_empty() || !turns.len().is_multiple_of(joints.len() * 3) {
        return Err("the motion of the video has another number of joints".to_string());
    }
    let mut found = Vec::new();
    for frame in turns.chunks_exact(joints.len() * 3) {
        for source in &sources {
            found.extend(match source {
                Some(joint) => quaternion(&frame[joint * 3..joint * 3 + 3]),
                None => [0.0, 0.0, 0.0, 1.0],
            });
        }
    }
    Ok(found)
}

fn quaternion(turn: &[f32]) -> [f32; 4] {
    let angle = turn.iter().map(|n| n * n).sum::<f32>().sqrt();
    let scale = if angle > 1e-6 {
        (angle / 2.0).sin() / angle
    } else {
        0.5
    };
    let [x, y, z] = [turn[0], turn[1], turn[2]].map(|n| n * scale);
    [x, y, z, (angle / 2.0).cos()]
}

/// Writes [`MOTION`] from what `gemx.py` left in `folder`.
fn convert(folder: &Path) -> Result<(), String> {
    let read = |name: &str| {
        let path = folder.join(name);
        std::fs::read(&path).map_err(|err| format!("cannot read {}: {err}", path.display()))
    };
    let joints: Vec<String> = serde_json::from_slice(&read("soma_joints.json")?)
        .map_err(|err| format!("soma_joints.json: {err}"))?;
    let turns: Vec<f32> = read("soma_turns.f32")?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect();
    let turns: Vec<u8> = turns_of_bones(&joints, &turns)?
        .iter()
        .flat_map(|n| n.to_le_bytes())
        .collect();
    // SOMA's place is that of its hips already.
    for (name, bytes) in MOTION.iter().zip([read("soma_hips.f32")?, turns]) {
        let path = folder.join(name);
        std::fs::write(&path, bytes)
            .map_err(|err| format!("cannot write {}: {err}", path.display()))?;
    }
    Ok(())
}

/// NVIDIA's GEM-X, which runs in a Python of its own.
pub struct GemX {
    root: PathBuf,
    info: ToolInfo,
}

impl GemX {
    /// The free GPU memory it needs, whatever the length.
    const NEEDS_MIB: u64 = 4300;

    const MODEL: &str = "GEM-X body motion";
    const PARTS: [&str; 4] = [
        "GEM-X",
        "PyTorch for GEM-X",
        "SOMA body for GEM-X",
        "YOLOX person detector for GEM-X",
    ];
    /// What decides a motion beside the files. The last one changes with `gemx.py` and
    /// [`turns_of_bones`].
    const ARGUMENTS: [&str; 3] = ["static camera", "postprocess", "converter 1"];

    const SCRIPT: &str = include_str!("gemx.py");

    /// The tool as `catalog` pins it, once it is installed in `root`.
    pub fn installed(catalog: &Catalog, root: &Path) -> Result<Self, String> {
        Ok(Self {
            info: ToolInfo::installed(catalog, root, Self::MODEL, &Self::PARTS, &Self::ARGUMENTS)?,
            root: root.to_path_buf(),
        })
    }

    fn folder(&self) -> PathBuf {
        self.root.join("tools/gem-x")
    }

    /// Its Python, which looks at no settings and packages of the user.
    fn python(&self) -> Command {
        let mut command = Command::new(self.folder().join("env/Scripts/python.exe"));
        command.arg("-I");
        command
    }
}

impl VideoTool for GemX {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn needs_mib(&self) -> u64 {
        Self::NEEDS_MIB
    }

    fn frames_in(&self, video: &Path) -> Result<u32, String> {
        let output = self
            .python()
            .args(["-c", Self::SCRIPT, "length"])
            .arg(video)
            .output()
            .map_err(|err| format!("cannot run Python: {err}"))?;
        let said = String::from_utf8_lossy(&output.stdout);
        said.trim().parse().map_err(|_| {
            let failed = String::from_utf8_lossy(&output.stderr);
            failed.lines().last().unwrap_or("no length").to_string()
        })
    }

    fn generate(
        &self,
        request: &VideoRequest,
        folder: &Path,
        lock: &GpuLock,
    ) -> Result<(), String> {
        let write = |name: &str, text: &str| {
            let path = folder.join(name);
            std::fs::write(&path, text)
                .map(|()| path.clone())
                .map_err(|err| format!("cannot write {}: {err}", path.display()))
        };
        let job = serde_json::json!({
            "video": request.path,
            "frames": request.frames,
            "tool": self.folder(),
            "models": self.root.join("models/gem-x"),
            "folder": folder,
        });
        let mut command = self.python();
        command
            .arg(write("gemx.py", Self::SCRIPT)?)
            .arg("make")
            .arg(write("job.json", &job.to_string())?);
        lock.run(command, "GEM-X")?;
        convert(folder)
    }
}

#[cfg(test)]
mod tests;
