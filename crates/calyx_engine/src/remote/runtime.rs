use std::collections::VecDeque;
use std::path::PathBuf;

use calyx_remote_protocol::response::SetProfilerCaptureResponse;
use calyx_remote_protocol::{ErrorKind, ResponseEnvelope};
use serde::Serialize;

use super::capture::{composite_hud, save_png};
use super::server::{ClientId, RemoteServer};
use crate::profiler::{self, CaptureRequest, RangeReport};
use crate::render::{ReadbackPoll, RenderContext, TextureReadback};

/// Why a command failed, as its error response says it.
pub type CommandError = (ErrorKind, String);

/// What running a command gives: its success data, or `None` when a deferred
/// operation answers it on a later frame.
pub type CommandResult = Result<Option<serde_json::Value>, CommandError>;

/// Answers at once with `response` as the success data.
pub fn respond(response: impl Serialize) -> CommandResult {
    serde_json::to_value(response)
        .map(Some)
        .map_err(|error| (ErrorKind::Internal, error.to_string()))
}

/// Address of a response that will be sent once a deferred operation
/// completes.
#[derive(Clone, Copy)]
pub struct ResponseSlot {
    pub client: ClientId,
    pub request_id: u64,
}

/// How many frames a GPU texture readback may stay pending before the
/// screenshot request fails with a timeout.
const TEXTURE_READBACK_DEADLINE_FRAMES: u64 = 120;

/// Switches the profiler's capture on or off, as `set_profiler_capture`
/// asks, and answers whether it is still on for something else.
pub fn set_profiler_capture(enabled: bool) -> CommandResult {
    profiler::set_capture(enabled);
    respond(SetProfilerCaptureResponse {
        capturing: profiler::capture_requested(),
    })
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
    /// Waiting for the readback of a rendered view to complete, then writing
    /// the PNG.
    TextureShot {
        slot: ResponseSlot,
        path: PathBuf,
        readback: TextureReadback,
        /// The HUD to paint over the read-back view.
        hud: Option<image::RgbaImage>,
        deadline_frame: u64,
    },
    /// Waiting for the profiler to capture `frames` frames from `first` on
    /// and for the GPU to report them.
    ReadProfile {
        slot: ResponseSlot,
        first: u64,
        frames: u32,
        deadline_frame: u64,
        /// Keeps capture on for as long as the read is pending.
        _capture: CaptureRequest,
    },
}

impl PendingOp {
    /// Returns the response slot this operation will answer.
    pub fn slot(&self) -> &ResponseSlot {
        match self {
            PendingOp::StepFrames { slot, .. }
            | PendingOp::InputDrain { slot, .. }
            | PendingOp::WaitFrames { slot, .. }
            | PendingOp::TextureShot { slot, .. }
            | PendingOp::ReadProfile { slot, .. } => slot,
        }
    }
}

/// Main-thread state of the remote control layer, owned by the
/// host it controls.
pub struct RemoteRuntime {
    pub server: RemoteServer,
    /// Monotonic frame counter, incremented at the end of every host frame.
    pub frame_index: u64,
    /// Number of raw-input hooks that have run. Input delivery is tracked
    /// against this rather than `frame_index`, whose increment happens at the
    /// end of the frame in which a script is scheduled.
    pub hooks_run: u64,
    /// Synthetic egui events scheduled per upcoming frame; the front entry is
    /// delivered on the next `raw_input_hook` call.
    pub input_schedule: VecDeque<Vec<egui::Event>>,
    /// The keys that the delivered events hold down, and the modifiers of each.
    held_keys: Vec<(egui::Key, egui::Modifiers)>,
    /// Deferred operations polled at the end of every frame.
    pub pending: Vec<PendingOp>,
}

impl RemoteRuntime {
    pub fn new(server: RemoteServer) -> Self {
        Self {
            server,
            frame_index: 0,
            hooks_run: 0,
            input_schedule: VecDeque::new(),
            held_keys: Vec::new(),
            pending: Vec::new(),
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

    /// Sends the response of a command that has run, unless a deferred
    /// operation answers it later.
    pub fn answer(&self, slot: &ResponseSlot, result: CommandResult) {
        match result {
            Ok(Some(data)) => self.respond_ok(slot, data),
            Ok(None) => {}
            Err((kind, message)) => self.respond_error(slot, kind, message),
        }
    }

    /// Answers once `frames` more frames, at least one, have run.
    pub fn wait_frames(&mut self, slot: &ResponseSlot, frames: u32) -> CommandResult {
        self.pending.push(PendingOp::WaitFrames {
            slot: *slot,
            done_at_frame: self.frame_index + u64::from(frames.max(1)),
        });
        Ok(None)
    }

    /// Answers once `readback` is written to `path` as a PNG with `hud` over
    /// it.
    pub fn save_texture_shot(
        &mut self,
        slot: &ResponseSlot,
        path: PathBuf,
        readback: TextureReadback,
        hud: Option<image::RgbaImage>,
    ) -> CommandResult {
        self.pending.push(PendingOp::TextureShot {
            slot: *slot,
            path,
            readback,
            hud,
            deadline_frame: self.frame_index + TEXTURE_READBACK_DEADLINE_FRAMES,
        });
        Ok(None)
    }

    /// Answers with the profile of the next `frames` frames, keeping capture
    /// on for them. A window longer than the profiler's history could never
    /// be reported whole, so it is refused.
    pub fn read_profile(&mut self, slot: &ResponseSlot, frames: u32) -> CommandResult {
        if !profiler::COMPILED_IN {
            return Err((
                ErrorKind::BadRequest,
                "this host was built with --cfg calyx_no_profiling".to_string(),
            ));
        }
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
        self.pending.push(PendingOp::ReadProfile {
            slot: *slot,
            first: profiler::first_captured_frame(),
            frames,
            deadline_frame: self.frame_index
                + u64::from(frames)
                + profiler::GPU_DEADLINE_FRAMES as u64,
            _capture: profiler::request_capture(),
        });
        Ok(None)
    }

    /// Counts down `frames` frames of the running simulation and then answers;
    /// the host starts the simulation, and pauses it once
    /// [`Self::poll_pending`] says so. Refuses zero frames and a second step
    /// while one is counting down.
    pub fn step_frames(&mut self, slot: &ResponseSlot, frames: u32) -> CommandResult {
        self.check_step(frames)?;
        self.pending.push(PendingOp::StepFrames {
            slot: *slot,
            remaining: frames,
        });
        Ok(None)
    }

    /// Whether [`Self::step_frames`] would take a step of `frames` now, for a
    /// host whose simulation may fail to start.
    pub fn check_step(&self, frames: u32) -> Result<(), CommandError> {
        if frames == 0 {
            return Err((ErrorKind::BadRequest, "frames must be at least 1".into()));
        }
        if self.has_pending_step() {
            return Err((
                ErrorKind::BadRequest,
                "a step_frames operation is already in progress".into(),
            ));
        }
        Ok(())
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

    /// Adds the events of the current frame to its raw input. The modifiers of a key are
    /// held in every frame from its press to its release, as a window reports them.
    pub fn inject_scheduled_events(&mut self, raw_input: &mut egui::RawInput) {
        for (_, modifiers) in &self.held_keys {
            raw_input.modifiers |= *modifiers;
        }
        for event in self.take_scheduled_events() {
            if let egui::Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } = &event
            {
                raw_input.modifiers |= *modifiers;
                self.held_keys.retain(|(held, _)| held != key);
                if *pressed {
                    self.held_keys.push((*key, *modifiers));
                }
            }
            raw_input.events.push(event);
        }
    }

    /// Whether a `step_frames` operation is already counting down. A second
    /// one would strand the first: whichever finishes earlier pauses the
    /// simulation, and the other then stops advancing.
    pub fn has_pending_step(&self) -> bool {
        self.pending
            .iter()
            .any(|op| matches!(op, PendingOp::StepFrames { .. }))
    }

    /// Whether an operation waits for frames to run: a step, a wait, an
    /// input script or a profile read.
    pub fn awaits_frames(&self) -> bool {
        self.pending
            .iter()
            .any(|op| !matches!(op, PendingOp::TextureShot { .. }))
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
    /// specific message, but the host's own controls can change the
    /// simulation without going through this layer.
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
        self.pending.retain(|op| op.slot().client != client);
        had_step
    }

    /// Polls all deferred operations at the end of a frame. `simulated` tells
    /// whether the scene simulation advanced this frame. Returns `true` when a
    /// `step_frames` operation just finished and simulation should pause.
    pub fn poll_pending(&mut self, render_context: &RenderContext, simulated: bool) -> bool {
        let mut pause_simulation = false;
        let mut index = 0;
        while index < self.pending.len() {
            let done = |finished: bool| finished.then_some(Ok(serde_json::Value::Null));
            let result = match &mut self.pending[index] {
                PendingOp::StepFrames { remaining, .. } => {
                    if simulated && *remaining > 0 {
                        *remaining -= 1;
                    }
                    pause_simulation |= *remaining == 0;
                    done(*remaining == 0)
                }
                PendingOp::InputDrain { done_at_hook, .. } => done(self.hooks_run >= *done_at_hook),
                PendingOp::WaitFrames { done_at_frame, .. } => {
                    done(self.frame_index >= *done_at_frame)
                }
                PendingOp::TextureShot {
                    path,
                    readback,
                    hud,
                    deadline_frame,
                    ..
                } => match readback.try_finish(render_context) {
                    ReadbackPoll::Pending => (self.frame_index >= *deadline_frame).then(|| {
                        Err((
                            ErrorKind::Timeout,
                            "texture readback did not complete in time".to_string(),
                        ))
                    }),
                    ReadbackPoll::Failed(message) => Some(Err((ErrorKind::Internal, message))),
                    ReadbackPoll::Ready(mut image) => {
                        let composited = match hud.take() {
                            Some(hud) => composite_hud(&mut image, &hud),
                            None => Ok(()),
                        };
                        Some(
                            composited
                                .map_err(|message| (ErrorKind::Internal, message))
                                .and_then(|()| save_png(path, image)),
                        )
                    }
                },
                PendingOp::ReadProfile {
                    first,
                    frames,
                    deadline_frame,
                    ..
                } => {
                    let timed_out = self.frame_index >= *deadline_frame;
                    match profiler::report_range(*first, *frames as usize) {
                        RangeReport::Ready { report, complete } if complete || timed_out => Some(
                            serde_json::to_value(report)
                                .map_err(|error| (ErrorKind::Internal, error.to_string())),
                        ),
                        RangeReport::Missing => Some(Err((
                            ErrorKind::Internal,
                            "the profiler no longer holds the requested frames".to_string(),
                        ))),
                        _ => timed_out.then(|| {
                            Err((
                                ErrorKind::Timeout,
                                "the profiled frames did not finish in time".to_string(),
                            ))
                        }),
                    }
                }
            };
            if let Some(result) = result {
                let op = self.pending.swap_remove(index);
                self.answer(op.slot(), result.map(Some));
            } else {
                index += 1;
            }
        }
        pause_simulation
    }
}

#[cfg(test)]
pub(crate) mod tests;
