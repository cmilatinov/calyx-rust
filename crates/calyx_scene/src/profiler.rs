//! Frame profiler: where each frame's time goes, as named CPU scopes per
//! thread and GPU timings per render pass.
//!
//! - CPU scopes are [puffin] scopes, opened with [`profile_scope!`] and
//!   [`profile_function!`]. Each records into its thread's own stream and
//!   nests in the scope open around it.
//! - GPU timings come from wgpu timestamp queries around each pass, opened
//!   with [`GpuScope`] (see [`gpu`]).
//! - The frame loop calls [`new_frame`] once per frame, first thing. It
//!   closes the previous frame into the history, which keeps enough frames
//!   for a report of [`HISTORY_FRAMES`], and attaches GPU timings to their frame
//!   once the GPU reports them, usually a frame or two later.
//! - [`report`] and [`report_range`] aggregate a window of frames into a
//!   [`ProfileReport`]: averages and maximums of the frame time, the CPU
//!   and GPU time and every scope, the 95th and 99th percentile of the frame
//!   time, and the window's slowest frames.
//! - A host adds what the frame drew and what its scene holds with
//!   [`record_counters`]. A report has their averages, maximums and last values.
//! - The profiler also keeps the slowest frames since recording started, which
//!   [`slowest_frames`] returns and [`reset_slowest_frames`] forgets. Frames
//!   that a host marks with [`mark_scene_load`] are never among the slowest.
//!
//! Capture is on while [`set_capture`] has switched it on or any
//! [`CaptureRequest`] is held, and a change applies at the next frame
//! boundary. While it is off a scope costs one atomic
//! load. Building with `RUSTFLAGS="--cfg calyx_no_profiling"` compiles the
//! CPU scope macros out, for measuring that cost.
//!
//! A project assembly (DLL) links its own copy of this module and of
//! puffin, whose capture stays off: scopes in project code record nothing.
//! The engine's scopes around component hooks and the HUD time project
//! code from the editor's side.

pub mod counters;
mod cpu;
pub mod gpu;
mod history;
mod report;

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Instant;

use history::History;

pub use counters::{CounterStats, FrameCounters, RenderCounts};
pub use gpu::{time_ui_pass, GpuScope, PassScope};
pub use puffin;
pub use report::{
    aggregate, FrameSample, FrameTimeStats, GpuTimingStatus, ProfileReport, ScopeSample,
    ScopeStats, SlowFrame, ThreadSample, ThreadStats, TimeStats, SLOWEST_FRAMES,
};

/// Whether the profiler is compiled in, that is, the build is not made
/// with `--cfg calyx_no_profiling`.
pub const COMPILED_IN: bool = !cfg!(calyx_no_profiling);

/// The most frames a report covers.
pub const HISTORY_FRAMES: usize = 600;

/// How many frames past its last frame a report may still wait for the GPU's
/// timings. The history keeps this many frames more, so a report of
/// [`HISTORY_FRAMES`] still has its first frame when its last one is timed.
pub const GPU_DEADLINE_FRAMES: usize = 60;

/// Opens a CPU scope named `$name`, with optional `$data` such as an
/// object or type name that is only evaluated while capturing, until the
/// end of the enclosing block.
#[cfg(not(calyx_no_profiling))]
#[macro_export]
macro_rules! profile_scope {
    ($($arg:tt)*) => {
        $crate::profiler::puffin::profile_scope!($($arg)*);
    };
}

/// Compiled out by `--cfg calyx_no_profiling`.
#[cfg(calyx_no_profiling)]
#[macro_export]
macro_rules! profile_scope {
    ($($arg:tt)*) => {};
}

/// Opens a CPU scope named after the enclosing function until its end.
#[cfg(not(calyx_no_profiling))]
#[macro_export]
macro_rules! profile_function {
    ($($arg:tt)*) => {
        $crate::profiler::puffin::profile_function!($($arg)*);
    };
}

/// Compiled out by `--cfg calyx_no_profiling`.
#[cfg(calyx_no_profiling)]
#[macro_export]
macro_rules! profile_function {
    ($($arg:tt)*) => {};
}

/// The switch that [`set_capture`] sets.
static SWITCHED_ON: AtomicBool = AtomicBool::new(false);
/// How many [`CaptureRequest`]s are held.
static REQUESTS: AtomicUsize = AtomicUsize::new(0);
/// Capture of the frame running now.
static CAPTURING: AtomicBool = AtomicBool::new(false);

/// Sets the capture switch, which `profiler start` and `stop` and the
/// editor's Capture checkbox share. Switching it off does not end capture
/// that a [`CaptureRequest`] still asks for. A change applies from the next
/// frame on.
pub fn set_capture(on: bool) {
    SWITCHED_ON.store(on, Ordering::Relaxed);
}

/// Whether [`set_capture`] has switched capture on.
pub fn capture_switched_on() -> bool {
    SWITCHED_ON.load(Ordering::Relaxed)
}

/// Keeps capture on until it is dropped, whatever else starts or stops it.
#[must_use = "capture is only asked for while the request is held"]
pub struct CaptureRequest(());

/// Asks for capture from the next frame on, for as long as the returned
/// request is held.
pub fn request_capture() -> CaptureRequest {
    REQUESTS.fetch_add(1, Ordering::Relaxed);
    CaptureRequest(())
}

impl Drop for CaptureRequest {
    fn drop(&mut self) {
        REQUESTS.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Whether anything asks for capture, which is then on from the next frame.
pub fn capture_requested() -> bool {
    COMPILED_IN && (capture_switched_on() || REQUESTS.load(Ordering::Relaxed) > 0)
}

/// Whether the frame running now is captured.
#[inline]
pub fn is_capturing() -> bool {
    COMPILED_IN && CAPTURING.load(Ordering::Relaxed)
}

thread_local! {
    /// Whether the frame that this thread's frame loop runs now loads a scene.
    static LOADS_SCENE: Cell<bool> = const { Cell::new(false) };
    /// What [`record_counters`] was given in the frame that runs now.
    static COUNTERS: Cell<Option<FrameCounters>> = const { Cell::new(None) };
}

struct Profiler {
    /// Index of the frame running now.
    frame: u64,
    frame_start: Option<Instant>,
    main_thread: String,
    scopes: puffin::ScopeCollection,
    sink_installed: bool,
    history: History,
}

static PROFILER: LazyLock<Mutex<Profiler>> = LazyLock::new(|| {
    Mutex::new(Profiler {
        frame: 0,
        frame_start: None,
        main_thread: String::new(),
        scopes: Default::default(),
        sink_installed: false,
        history: History::default(),
    })
});

/// Ends the frame running now and starts the next. Call it from the frame
/// loop's thread, once per frame, before any scope of the frame opens.
pub fn new_frame() {
    let Ok(mut profiler) = PROFILER.lock() else {
        return;
    };
    let now = Instant::now();
    let frame_ns = profiler
        .frame_start
        .map_or(0, |start| (now - start).as_nanos() as u64);
    profiler.frame_start = Some(now);
    let finished = profiler.frame;
    let loads_scene = LOADS_SCENE.take();
    let counters = COUNTERS.take();
    if CAPTURING.load(Ordering::Relaxed) {
        puffin::GlobalProfiler::lock().new_frame();
        let profiler = &mut *profiler;
        let mut threads: Vec<ThreadSample> = Vec::new();
        for frame in cpu::take_frames() {
            for thread in cpu::threads_of(&frame, &mut profiler.scopes) {
                match threads.iter_mut().find(|other| other.name == thread.name) {
                    Some(other) => {
                        for scope in thread.scopes {
                            ScopeSample::merge_into(&mut other.scopes, scope);
                        }
                    }
                    None => threads.push(thread),
                }
            }
        }
        if profiler.main_thread.is_empty() {
            profiler.main_thread = std::thread::current().name().unwrap_or("main").to_owned();
        }
        let main_thread = profiler.main_thread.clone();
        threads.sort_by_key(|thread| thread.name != main_thread);
        profiler.history.push(FrameSample {
            index: finished,
            frame_ns,
            main_thread,
            threads,
            gpu: None,
            loads_scene,
            counters,
        });
    }
    gpu::end_frame(finished);
    for (frame, passes) in gpu::collect() {
        profiler.history.set_gpu(frame, passes);
    }

    let requested = capture_requested();
    if requested != CAPTURING.load(Ordering::Relaxed) {
        if requested && !profiler.sink_installed {
            cpu::install_sink();
            profiler.sink_installed = true;
        }
        if requested {
            profiler.history.reset_slowest(finished + 1);
        }
        puffin::set_scopes_on(requested);
        CAPTURING.store(requested, Ordering::Relaxed);
    }
    profiler.frame = finished + 1;
}

/// Marks the frame running now as one that loads a scene. It counts in reports,
/// but is left out of the slowest frames, which a load would fill. Call it from
/// the frame loop's thread.
pub fn mark_scene_load() {
    LOADS_SCENE.set(true);
}

/// Adds `counters` to the frame running now. Call it from the frame loop's
/// thread, and only while [`is_capturing`], so that nothing is counted for
/// frames that are not recorded.
pub fn record_counters(counters: FrameCounters) {
    COUNTERS.set(Some(counters));
}

/// The [`SLOWEST_FRAMES`] slowest frames since recording started or
/// [`reset_slowest_frames`] was last called, slowest first. They stay when
/// recording stops.
pub fn slowest_frames() -> Vec<FrameSample> {
    PROFILER.lock().map_or_else(
        |_| Vec::new(),
        |profiler| profiler.history.slowest().into_iter().cloned().collect(),
    )
}

/// Forgets the slowest frames, and looks for them again from the frame running
/// now on.
pub fn reset_slowest_frames() {
    if let Ok(mut profiler) = PROFILER.lock() {
        let now = profiler.frame;
        profiler.history.reset_slowest(now);
    }
}

/// Index of the frame running now.
pub fn current_frame() -> u64 {
    PROFILER.lock().map_or(0, |profiler| profiler.frame)
}

/// Index of the first frame that capture fully covers once it is on: the
/// frame running now when it is already captured, else the next.
pub fn first_captured_frame() -> u64 {
    current_frame() + u64::from(!is_capturing())
}

/// The last `frames` captured frames, oldest first. Getting them is cheap, so a
/// thread other than the frame loop's can make a report of them with
/// [`ProfileReport::from_frames`].
pub fn latest_frames(frames: usize) -> Vec<Arc<FrameSample>> {
    let Ok(profiler) = PROFILER.lock() else {
        return Vec::new();
    };
    let latest = profiler.history.latest();
    let skip = latest.len().saturating_sub(frames);
    latest.iter().skip(skip).cloned().collect()
}

/// Aggregates the last `frames` captured frames.
pub fn report(frames: usize) -> ProfileReport {
    let frames = latest_frames(frames);
    let window: Vec<&FrameSample> = frames.iter().map(Arc::as_ref).collect();
    ProfileReport::from_frames(&window, gpu::status())
}

/// What [`report_range`] found for a window of frames.
pub enum RangeReport {
    /// Some of the frames have not been captured yet.
    Pending,
    /// The frames are captured, and `complete` tells whether every one of
    /// them has its GPU timings (always, without GPU timing).
    Ready {
        report: Box<ProfileReport>,
        complete: bool,
    },
    /// The history no longer holds every frame of the window.
    Missing,
}

/// Aggregates the `frames` frames starting at `first`.
pub fn report_range(first: u64, frames: usize) -> RangeReport {
    let Ok(profiler) = PROFILER.lock() else {
        return RangeReport::Missing;
    };
    let end = first + frames as u64;
    let window: Vec<&FrameSample> = profiler
        .history
        .latest()
        .iter()
        .map(Arc::as_ref)
        .filter(|sample| (first..end).contains(&sample.index))
        .collect();
    if window.len() == frames {
        let status = gpu::status();
        let complete = !status.available || window.iter().all(|sample| sample.gpu.is_some());
        return RangeReport::Ready {
            report: Box::new(ProfileReport::from_frames(&window, status)),
            complete,
        };
    }
    if profiler.frame < end {
        RangeReport::Pending
    } else {
        RangeReport::Missing
    }
}

/// Visits the frames in the history, oldest first.
pub fn with_history<R>(visit: impl FnOnce(&VecDeque<Arc<FrameSample>>) -> R) -> Option<R> {
    PROFILER
        .lock()
        .ok()
        .map(|profiler| visit(profiler.history.latest()))
}

/// Held by each test that runs profiled frames or changes capture, which all
/// of them share.
#[cfg(any(test, feature = "test-support"))]
pub static CAPTURE: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests;
