use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

use calyx_engine::profiler::{self, RangeReport};
use calyx_engine::remote::{ClientId, CommandError, RemoteRuntime, ResponseSlot};
use calyx_engine::render::{ReadbackPoll, TextureReadback};
use calyx_remote_protocol::response::{PackageResponse, ScreenshotResponse};
use calyx_remote_protocol::ErrorKind;

use super::hud_capture::{composite_hud, HudCapture};

/// How many frames a GPU texture readback may stay pending before the
/// screenshot request fails with a timeout.
const TEXTURE_READBACK_DEADLINE_FRAMES: u64 = 120;

/// A deferred operation of an editor-only command, completed by the frame loop
/// rather than by the command handler that created it.
enum EditorOp {
    /// Waiting for the profiler to capture `frames` frames from `first` on
    /// and for the GPU to report them; turns capture off again at the end
    /// when `stop_capture` is set.
    ReadProfile {
        slot: ResponseSlot,
        first: u64,
        frames: u32,
        stop_capture: bool,
        deadline_frame: u64,
    },
    /// Waiting for a scene/game texture readback to complete, then writing the
    /// PNG.
    TextureShot {
        slot: ResponseSlot,
        path: PathBuf,
        readback: TextureReadback,
        /// The HUD to paint over the read-back game view, for a capture at a
        /// requested size.
        hud: Option<image::RgbaImage>,
        deadline_frame: u64,
    },
    /// Waiting for the background executor to finish packaging the project:
    /// the package's folder or the packager's error.
    Package {
        slot: ResponseSlot,
        result: Receiver<Result<PathBuf, String>>,
    },
}

impl EditorOp {
    /// Returns the response slot this operation will answer.
    fn slot(&self) -> &ResponseSlot {
        match self {
            EditorOp::ReadProfile { slot, .. }
            | EditorOp::TextureShot { slot, .. }
            | EditorOp::Package { slot, .. } => slot,
        }
    }
}

/// A full-window screenshot in flight, matched against
/// [`egui::Event::Screenshot`] by the request id stored in the viewport
/// command's user data.
pub struct WindowShot {
    pub slot: ResponseSlot,
    pub path: PathBuf,
}

/// Main-thread state of the editor's remote control, owned by the editor app:
/// the engine's runtime, and what only the editor's commands need.
pub struct EditorRemote {
    pub runtime: RemoteRuntime,
    /// Deferred operations of the editor's own commands, polled at the end of
    /// every frame.
    pending: Vec<EditorOp>,
    /// Full-window screenshots awaiting their `Event::Screenshot`.
    pub pending_window_shots: Vec<WindowShot>,
    /// Game panel image rect (egui points) captured at the end of the last
    /// frame the Game tab was visible.
    pub last_game_rect: Option<egui::Rect>,
    /// Viewport panel image rect captured the same way.
    pub last_viewport_rect: Option<egui::Rect>,
    /// The [`profiler::capture_changes`] count of the last time a
    /// `read_profile` turned capture on. While it is still current, nobody
    /// else has asked for capture since, and the reads may turn it back off.
    read_capture: Option<u64>,
    /// Paints the HUD of game captures taken at a requested size.
    pub hud_capture: HudCapture,
}

impl EditorRemote {
    pub fn new(runtime: RemoteRuntime) -> Self {
        Self {
            runtime,
            pending: Vec::new(),
            pending_window_shots: Vec::new(),
            last_game_rect: None,
            last_viewport_rect: None,
            read_capture: None,
            hud_capture: HudCapture::default(),
        }
    }

    /// Drops every pending operation belonging to a disconnected client.
    /// Returns `true` when one of them was a step, as
    /// [`RemoteRuntime::drop_client`] does.
    pub fn drop_client(&mut self, client: ClientId) -> bool {
        let owed_capture_stop = self.owes_capture_stop();
        self.pending.retain(|op| op.slot().client != client);
        if owed_capture_stop {
            self.stop_capture_unless_reading();
        }
        self.pending_window_shots
            .retain(|shot| shot.slot.client != client);
        self.runtime.drop_client(client)
    }

    /// Answers `slot` once the background executor sends what packaging the
    /// project gave.
    pub fn push_package(&mut self, slot: ResponseSlot, result: Receiver<Result<PathBuf, String>>) {
        self.pending.push(EditorOp::Package { slot, result });
    }

    /// Registers a texture screenshot readback with the standard deadline.
    pub fn push_texture_shot(
        &mut self,
        slot: ResponseSlot,
        path: PathBuf,
        readback: TextureReadback,
        hud: Option<image::RgbaImage>,
    ) {
        let deadline_frame = self.runtime.frame_index + TEXTURE_READBACK_DEADLINE_FRAMES;
        self.pending.push(EditorOp::TextureShot {
            slot,
            path,
            readback,
            hud,
            deadline_frame,
        });
    }

    /// Polls all deferred operations at the end of a frame. `simulated` tells
    /// whether the scene simulation advanced this frame. Returns `true` when a
    /// `step_frames` operation just finished and simulation should pause.
    pub fn poll_pending(
        &mut self,
        render_context: &calyx_engine::render::RenderContext,
        simulated: bool,
    ) -> bool {
        let frame_index = self.runtime.frame_index;
        let mut finished = Vec::new();

        for (index, op) in self.pending.iter_mut().enumerate() {
            match op {
                EditorOp::ReadProfile {
                    first,
                    frames,
                    deadline_frame,
                    ..
                } => {
                    let timed_out = frame_index >= *deadline_frame;
                    match profiler::report_range(*first, *frames as usize) {
                        RangeReport::Ready { report, complete } if complete || timed_out => {
                            finished.push((index, profile_json(&report)));
                        }
                        RangeReport::Missing => finished.push((
                            index,
                            Err((
                                ErrorKind::Internal,
                                "the profiler no longer holds the requested frames".to_string(),
                            )),
                        )),
                        _ if timed_out => finished.push((
                            index,
                            Err((
                                ErrorKind::Timeout,
                                "the profiled frames did not finish in time".to_string(),
                            )),
                        )),
                        _ => {}
                    }
                }
                EditorOp::Package { result, .. } => match result.try_recv() {
                    Ok(packaged) => finished.push((index, package_response(packaged))),
                    Err(TryRecvError::Disconnected) => finished.push((
                        index,
                        Err((ErrorKind::Internal, "packaging stopped early".to_string())),
                    )),
                    Err(TryRecvError::Empty) => {}
                },
                EditorOp::TextureShot {
                    path,
                    readback,
                    hud,
                    deadline_frame,
                    ..
                } => match readback.try_finish(render_context) {
                    ReadbackPoll::Pending => {
                        if frame_index >= *deadline_frame {
                            finished.push((
                                index,
                                Err((
                                    ErrorKind::Timeout,
                                    "texture readback did not complete in time".to_string(),
                                )),
                            ));
                        }
                    }
                    ReadbackPoll::Failed(message) => {
                        finished.push((index, Err((ErrorKind::Internal, message))));
                    }
                    ReadbackPoll::Ready(mut image) => {
                        let composited = match hud.take() {
                            Some(hud) => composite_hud(&mut image, &hud),
                            None => Ok(()),
                        };
                        finished.push((
                            index,
                            composited
                                .map_err(|message| (ErrorKind::Internal, message))
                                .and_then(|()| save_png(path, image)),
                        ));
                    }
                },
            }
        }

        for (index, result) in finished.into_iter().rev() {
            let op = self.pending.swap_remove(index);
            if let EditorOp::ReadProfile {
                stop_capture: true, ..
            } = op
            {
                self.stop_capture_unless_reading();
            }
            self.runtime.answer(op.slot(), result.map(Some));
        }

        self.runtime.poll_pending(simulated)
    }
}

impl EditorRemote {
    /// Starts a `read_profile` of the next `frames` frames for `slot`,
    /// turning capture on for them when it is off. A window longer than the
    /// profiler's history could never be reported whole, so it is refused.
    pub fn push_profile_read(
        &mut self,
        slot: ResponseSlot,
        frames: u32,
    ) -> Result<(), CommandError> {
        if frames as usize > profiler::HISTORY_FRAMES {
            return Err((
                ErrorKind::BadRequest,
                format!(
                    "frames must be at most {}, the frames the profiler keeps",
                    profiler::HISTORY_FRAMES
                ),
            ));
        }
        let frames = frames.max(1);
        // A read that finds capture off turns it on and owes turning it off.
        // One that finds it on leaves it on, unless reads turned it on and
        // nobody has asked for capture since.
        let stop_capture = if profiler::capture_requested() {
            self.owes_capture_stop() && self.reads_own_capture()
        } else {
            self.read_capture = Some(profiler::set_capture(true));
            true
        };
        self.pending.push(EditorOp::ReadProfile {
            slot,
            first: profiler::first_captured_frame(),
            frames,
            stop_capture,
            deadline_frame: self.runtime.frame_index
                + u64::from(frames)
                + PROFILE_GPU_DEADLINE_FRAMES,
        });
        Ok(())
    }

    /// Whether a pending `read_profile` turned capture on and will turn it
    /// off again.
    fn owes_capture_stop(&self) -> bool {
        self.pending.iter().any(|op| {
            matches!(
                op,
                EditorOp::ReadProfile {
                    stop_capture: true,
                    ..
                }
            )
        })
    }

    /// Whether capture is as the last read that turned it on left it: no
    /// one has started or stopped it since.
    fn reads_own_capture(&self) -> bool {
        self.read_capture == Some(profiler::capture_changes())
    }

    /// Turns capture off once no `read_profile` is waiting on it, unless
    /// someone asked for capture after the reads turned it on.
    fn stop_capture_unless_reading(&self) {
        if !self.owes_capture_stop() && self.reads_own_capture() {
            profiler::set_capture(false);
        }
    }
}

/// How many frames past its last profiled frame a `read_profile` waits for
/// the GPU's timings before it answers without the missing ones.
const PROFILE_GPU_DEADLINE_FRAMES: u64 = 60;

fn package_response(packaged: Result<PathBuf, String>) -> Result<serde_json::Value, CommandError> {
    let path = packaged.map_err(|message| (ErrorKind::BadRequest, message))?;
    serde_json::to_value(PackageResponse {
        path: path.display().to_string(),
    })
    .map_err(|error| (ErrorKind::Internal, error.to_string()))
}

fn profile_json(report: &profiler::ProfileReport) -> Result<serde_json::Value, CommandError> {
    serde_json::to_value(report).map_err(|error| (ErrorKind::Internal, error.to_string()))
}

/// Writes `image` to `path` as PNG, creating parent directories, and returns
/// the screenshot response as success data.
pub fn save_png(
    path: &std::path::Path,
    image: image::RgbaImage,
) -> Result<serde_json::Value, CommandError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let (width, height) = image.dimensions();
    image
        .save_with_format(path, image::ImageFormat::Png)
        .map_err(|error| {
            (
                ErrorKind::Internal,
                format!("failed to write {}: {error}", path.display()),
            )
        })?;
    let absolute = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    serde_json::to_value(ScreenshotResponse {
        path: absolute.display().to_string(),
        width,
        height,
    })
    .map_err(|error| (ErrorKind::Internal, error.to_string()))
}

/// Converts an egui screenshot into an owned RGBA image.
pub fn color_image_to_rgba(image: &egui::ColorImage) -> Option<image::RgbaImage> {
    let [width, height] = image.size;
    let mut pixels = Vec::with_capacity(width * height * 4);
    for color in &image.pixels {
        pixels.extend_from_slice(&color.to_array());
    }
    image::RgbaImage::from_raw(width as u32, height as u32, pixels)
}

#[cfg(test)]
pub(crate) mod tests;
