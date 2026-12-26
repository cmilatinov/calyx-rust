//! The profiles the player logs while [`PROFILE_ENV`] is set.

use crate::profiler::{self, CaptureRequest, FrameSample, ProfileReport};
use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;

/// Environment variable that turns profiling on in the player, which then
/// logs a profile of the last [`PROFILE_LOG_FRAMES`] frames every as many
/// frames. A value other than `1` names a file each profile is also
/// appended to, one JSON report per line.
const PROFILE_ENV: &str = "CALYX_PROFILE";
const PROFILE_LOG_FRAMES: u64 = 600;

/// Logs a profile every [`PROFILE_LOG_FRAMES`] frames. Making the report takes
/// about as long as a frame of the game, so a thread makes and writes it, and
/// the profiled frames do not have that time in them.
pub(super) struct ProfileLog {
    /// Keeps the profiler's capture on.
    _capture: CaptureRequest,
    file: Option<PathBuf>,
    /// The thread that writes the latest profile.
    writer: Option<JoinHandle<()>>,
}

impl ProfileLog {
    /// The log that [`PROFILE_ENV`] asks for, if it is set.
    pub fn from_env() -> Option<Self> {
        std::env::var_os(PROFILE_ENV).map(|value| Self::new(profile_file(&value)))
    }

    fn new(file: Option<PathBuf>) -> Self {
        Self {
            _capture: profiler::request_capture(),
            file,
            writer: None,
        }
    }

    /// Starts writing a profile if one is due. Call it once per frame, after
    /// [`profiler::new_frame`].
    pub fn frame(&mut self) {
        let frame = profiler::current_frame();
        if !profiler::is_capturing() || frame == 0 || !frame.is_multiple_of(PROFILE_LOG_FRAMES) {
            return;
        }
        // Profiles are written in order.
        self.finish();
        let frames = profiler::latest_frames(PROFILE_LOG_FRAMES as usize);
        let file = self.file.clone();
        let writer = std::thread::Builder::new()
            .name("profile-log".to_string())
            .spawn(move || write_profile(&frames, file.as_deref()));
        match writer {
            Ok(writer) => self.writer = Some(writer),
            Err(error) => log::warn!("Failed to start writing the profile: {error}"),
        }
    }

    /// Waits until the latest profile is written.
    fn finish(&mut self) {
        if let Some(writer) = self.writer.take() {
            // A panic of the thread is already in the log.
            let _ = writer.join();
        }
    }
}

impl Drop for ProfileLog {
    /// The process would end the thread in the middle of its profile.
    fn drop(&mut self) {
        self.finish();
    }
}

/// Logs the profile of `frames` and appends it to `file`.
fn write_profile(frames: &[Arc<FrameSample>], file: Option<&Path>) {
    let frames: Vec<&FrameSample> = frames.iter().map(Arc::as_ref).collect();
    let report = ProfileReport::from_frames(&frames, profiler::gpu::status());
    let json = match serde_json::to_string(&report) {
        Ok(json) => json,
        Err(error) => {
            log::warn!("Failed to serialize the profile: {error}");
            return;
        }
    };
    log::info!("Profile of the last {} frames: {json}", report.frames);
    if let Some(path) = file {
        let written = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut file| writeln!(file, "{json}"));
        if let Err(error) = written {
            log::warn!("Failed to write the profile to {}: {error}", path.display());
        }
    }
}

/// The file profiles are appended to: `value`, the value of [`PROFILE_ENV`],
/// unless it is `1` or empty, which only turn profiling on.
fn profile_file(value: &OsStr) -> Option<PathBuf> {
    (!value.is_empty() && value != "1").then(|| PathBuf::from(value))
}

#[cfg(test)]
mod tests;
