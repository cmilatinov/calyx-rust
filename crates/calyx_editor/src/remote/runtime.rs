use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

use calyx_engine::profiler::{self, RangeReport};
use calyx_engine::render::{ReadbackPoll, TextureReadback};
use calyx_remote_protocol::response::{PackageResponse, ScreenshotResponse};
use calyx_remote_protocol::{ErrorKind, ResponseEnvelope};

use super::hud_capture::{composite_hud, HudCapture};
use super::server::{ClientId, RemoteServer};

/// How many frames a GPU texture readback may stay pending before the
/// screenshot request fails with a timeout.
const TEXTURE_READBACK_DEADLINE_FRAMES: u64 = 120;

/// Address of a response that will be sent once a deferred operation
/// completes.
#[derive(Clone, Copy)]
pub struct ResponseSlot {
    pub client: ClientId,
    pub request_id: u64,
}

/// A deferred operation completed by the frame loop rather than by the
/// command handler that created it.
pub enum PendingOp {
    /// Counting down simulated frames for `step_frames`; pauses on zero.
    StepFrames { slot: ResponseSlot, remaining: u32 },
    /// Waiting until every scheduled synthetic input event has been delivered.
    /// Tracked in raw-input hooks rather than frames because scheduling happens
    /// after the current frame's hook has already run.
    InputDrain {
        slot: ResponseSlot,
        done_at_hook: u64,
    },
    /// Waiting for a number of frames to elapse.
    WaitFrames {
        slot: ResponseSlot,
        done_at_frame: u64,
    },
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

impl PendingOp {
    /// Returns the response slot this operation will answer.
    pub fn slot(&self) -> &ResponseSlot {
        match self {
            PendingOp::StepFrames { slot, .. }
            | PendingOp::InputDrain { slot, .. }
            | PendingOp::WaitFrames { slot, .. }
            | PendingOp::ReadProfile { slot, .. }
            | PendingOp::TextureShot { slot, .. }
            | PendingOp::Package { slot, .. } => slot,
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

/// Main-thread state of the remote control layer, owned by the editor app.
pub struct RemoteRuntime {
    pub server: RemoteServer,
    /// Monotonic frame counter, incremented at the end of every editor frame.
    pub frame_index: u64,
    /// Number of raw-input hooks that have run. Input delivery is tracked
    /// against this rather than `frame_index`, whose increment happens at the
    /// end of the frame in which a script is scheduled.
    pub hooks_run: u64,
    /// Synthetic egui events scheduled per upcoming frame; the front entry is
    /// delivered on the next `raw_input_hook` call.
    pub input_schedule: VecDeque<Vec<egui::Event>>,
    /// Deferred operations polled at the end of every frame.
    pub pending: Vec<PendingOp>,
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

impl RemoteRuntime {
    pub fn new(server: RemoteServer) -> Self {
        Self {
            server,
            frame_index: 0,
            hooks_run: 0,
            input_schedule: VecDeque::new(),
            pending: Vec::new(),
            pending_window_shots: Vec::new(),
            last_game_rect: None,
            last_viewport_rect: None,
            read_capture: None,
            hud_capture: HudCapture::default(),
        }
    }

    /// Sends a success response.
    pub fn respond_ok(&self, slot: &ResponseSlot, data: serde_json::Value) {
        self.server
            .respond(slot.client, &ResponseEnvelope::ok(slot.request_id, data));
    }

    /// Sends an error response.
    pub fn respond_error(&self, slot: &ResponseSlot, kind: ErrorKind, message: impl Into<String>) {
        self.server.respond(
            slot.client,
            &ResponseEnvelope::error(slot.request_id, kind, message),
        );
    }

    /// Merges per-frame event buckets into the schedule. Bucket `i` is
    /// delivered by the `i + 1`th raw-input hook from now. Returns the hook
    /// count at which the last bucket will have been delivered.
    pub fn schedule_events(&mut self, buckets: Vec<Vec<egui::Event>>) -> u64 {
        let bucket_count = buckets.len() as u64;
        for (offset, events) in buckets.into_iter().enumerate() {
            if self.input_schedule.len() <= offset {
                self.input_schedule.resize_with(offset + 1, Vec::new);
            }
            self.input_schedule[offset].extend(events);
        }
        self.hooks_run + bucket_count
    }

    /// Returns the events to inject into the current frame's raw input.
    pub fn take_scheduled_events(&mut self) -> Vec<egui::Event> {
        self.hooks_run += 1;
        self.input_schedule.pop_front().unwrap_or_default()
    }

    /// Whether a `step_frames` operation is already counting down. A second
    /// one would strand the first: whichever finishes earlier pauses the
    /// simulation, and the other then stops advancing.
    pub fn has_pending_step(&self) -> bool {
        self.pending
            .iter()
            .any(|op| matches!(op, PendingOp::StepFrames { .. }))
    }

    /// Abandons every pending step operation, answering each with `message`.
    /// Commands that take the simulation out of the running state must call
    /// this: `poll_pending` only counts down while the simulation advances, so
    /// an interrupted step would otherwise never answer its client.
    pub fn cancel_pending_steps(&mut self, message: &str) {
        let mut index = 0;
        while index < self.pending.len() {
            if matches!(self.pending[index], PendingOp::StepFrames { .. }) {
                let op = self.pending.swap_remove(index);
                self.respond_error(op.slot(), ErrorKind::Cancelled, message);
            } else {
                index += 1;
            }
        }
    }

    /// Abandons pending steps once the simulation is no longer running at the
    /// end of a frame. Remote commands cancel their own interruptions with a
    /// specific message, but the toolbar's pause and stop and scene loads from
    /// the editor UI change the simulation without going through this layer.
    pub fn cancel_steps_unless_running(&mut self, running: bool) {
        if !running {
            self.cancel_pending_steps("simulation stopped running before the step finished");
        }
    }

    /// Drops every pending operation belonging to a disconnected client.
    /// Returns `true` when one of them was a step, whose countdown was the only
    /// thing that would have paused the simulation again.
    pub fn drop_client(&mut self, client: ClientId) -> bool {
        let had_step = self
            .pending
            .iter()
            .any(|op| op.slot().client == client && matches!(op, PendingOp::StepFrames { .. }));
        let owed_capture_stop = self.owes_capture_stop();
        self.pending.retain(|op| op.slot().client != client);
        if owed_capture_stop {
            self.stop_capture_unless_reading();
        }
        self.pending_window_shots
            .retain(|shot| shot.slot.client != client);
        had_step
    }

    /// Registers a texture screenshot readback with the standard deadline.
    pub fn push_texture_shot(
        &mut self,
        slot: ResponseSlot,
        path: PathBuf,
        readback: TextureReadback,
        hud: Option<image::RgbaImage>,
    ) {
        let deadline_frame = self.frame_index + TEXTURE_READBACK_DEADLINE_FRAMES;
        self.pending.push(PendingOp::TextureShot {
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
        let frame_index = self.frame_index;
        let hooks_run = self.hooks_run;
        let mut pause_simulation = false;
        let mut finished = Vec::new();

        for (index, op) in self.pending.iter_mut().enumerate() {
            match op {
                PendingOp::StepFrames { remaining, .. } => {
                    if simulated && *remaining > 0 {
                        *remaining -= 1;
                    }
                    if *remaining == 0 {
                        pause_simulation = true;
                        finished.push((index, Ok(serde_json::Value::Null)));
                    }
                }
                PendingOp::InputDrain { done_at_hook, .. } => {
                    if hooks_run >= *done_at_hook {
                        finished.push((index, Ok(serde_json::Value::Null)));
                    }
                }
                PendingOp::WaitFrames { done_at_frame, .. } => {
                    if frame_index >= *done_at_frame {
                        finished.push((index, Ok(serde_json::Value::Null)));
                    }
                }
                PendingOp::ReadProfile {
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
                PendingOp::Package { result, .. } => match result.try_recv() {
                    Ok(packaged) => finished.push((index, package_response(packaged))),
                    Err(TryRecvError::Disconnected) => finished.push((
                        index,
                        Err((ErrorKind::Internal, "packaging stopped early".to_string())),
                    )),
                    Err(TryRecvError::Empty) => {}
                },
                PendingOp::TextureShot {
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
            if let PendingOp::ReadProfile {
                stop_capture: true, ..
            } = op
            {
                self.stop_capture_unless_reading();
            }
            let slot = op.slot();
            match result {
                Ok(data) => self.respond_ok(slot, data),
                Err((kind, message)) => self.respond_error(slot, kind, message),
            }
        }

        pause_simulation
    }
}

impl RemoteRuntime {
    /// Starts a `read_profile` of the next `frames` frames for `slot`,
    /// turning capture on for them when it is off. A window longer than the
    /// profiler's history could never be reported whole, so it is refused.
    pub fn push_profile_read(
        &mut self,
        slot: ResponseSlot,
        frames: u32,
    ) -> Result<(), (ErrorKind, String)> {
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
        self.pending.push(PendingOp::ReadProfile {
            slot,
            first: profiler::first_captured_frame(),
            frames,
            stop_capture,
            deadline_frame: self.frame_index + u64::from(frames) + PROFILE_GPU_DEADLINE_FRAMES,
        });
        Ok(())
    }

    /// Whether a pending `read_profile` turned capture on and will turn it
    /// off again.
    fn owes_capture_stop(&self) -> bool {
        self.pending.iter().any(|op| {
            matches!(
                op,
                PendingOp::ReadProfile {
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

fn package_response(
    packaged: Result<PathBuf, String>,
) -> Result<serde_json::Value, (ErrorKind, String)> {
    let path = packaged.map_err(|message| (ErrorKind::BadRequest, message))?;
    serde_json::to_value(PackageResponse {
        path: path.display().to_string(),
    })
    .map_err(|error| (ErrorKind::Internal, error.to_string()))
}

fn profile_json(
    report: &profiler::ProfileReport,
) -> Result<serde_json::Value, (ErrorKind, String)> {
    serde_json::to_value(report).map_err(|error| (ErrorKind::Internal, error.to_string()))
}

/// Writes `image` to `path` as PNG, creating parent directories, and returns
/// the screenshot response as success data.
pub fn save_png(
    path: &std::path::Path,
    image: image::RgbaImage,
) -> Result<serde_json::Value, (ErrorKind, String)> {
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
