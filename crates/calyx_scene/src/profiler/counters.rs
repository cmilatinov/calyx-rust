//! What the frames drew and what their scene held, beside their times.

use serde::Serialize;

use super::report::FrameSample;

/// What a scene renderer submitted for one view.
///
/// It covers the shadow maps, the object ids, the particles and the full-screen
/// passes with the meshes. A mesh drawn into three shadow maps and the G-buffer is
/// four draw calls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RenderCounts {
    pub draw_calls: u32,
    /// The triangles of every instance, before the GPU clips or culls any.
    pub triangles: u64,
    pub instances: u64,
    /// The static batches that the camera's passes drew.
    pub static_batches_drawn: u32,
    /// The static batches that they left out, being outside the view. A shadow
    /// map can still draw them.
    pub static_batches_culled: u32,
    /// The lights that got a shadow map.
    pub shadow_lights: u32,
}

/// What a host counted in one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameCounters {
    /// `None` when the frame rendered no game view.
    pub render: Option<RenderCounts>,
    /// The GPU memory of every texture of the device, render targets included, in
    /// bytes. `None` when the graphics backend does not count it.
    pub texture_bytes: Option<u64>,
    /// The same of every buffer.
    pub buffer_bytes: Option<u64>,
    pub objects: u64,
    pub rigid_bodies: u64,
    pub colliders: u64,
    /// The particles that the CPU has started and whose lifetime has not ended.
    pub live_particles: u64,
}

/// The average, maximum and most recent value of a counter over the frames that
/// have it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CounterStats {
    pub name: &'static str,
    pub avg: f64,
    pub max: u64,
    pub last: u64,
}

/// The name of the counter of [`FrameCounters::texture_bytes`].
pub const TEXTURE_BYTES: &str = "Texture bytes";
/// The name of the counter of [`FrameCounters::buffer_bytes`].
pub const BUFFER_BYTES: &str = "Buffer bytes";

/// Reads one counter of a frame.
pub type ReadCounter = fn(&FrameCounters) -> Option<u64>;

/// Every counter by its name, in the order of a report.
pub const COUNTERS: [(&str, ReadCounter); 12] = [
    ("Draw calls", |frame| Some(frame.render?.draw_calls.into())),
    ("Triangles", |frame| Some(frame.render?.triangles)),
    ("Instances", |frame| Some(frame.render?.instances)),
    ("Static batches drawn", |frame| {
        Some(frame.render?.static_batches_drawn.into())
    }),
    ("Static batches culled", |frame| {
        Some(frame.render?.static_batches_culled.into())
    }),
    ("Shadow lights", |frame| {
        Some(frame.render?.shadow_lights.into())
    }),
    (TEXTURE_BYTES, |frame| frame.texture_bytes),
    (BUFFER_BYTES, |frame| frame.buffer_bytes),
    ("Objects", |frame| Some(frame.objects)),
    ("Rigid bodies", |frame| Some(frame.rigid_bodies)),
    ("Colliders", |frame| Some(frame.colliders)),
    ("Live particles", |frame| Some(frame.live_particles)),
];

/// The statistics of each counter that any of `frames` has, oldest first.
pub(super) fn counter_stats(frames: &[&FrameSample]) -> Vec<CounterStats> {
    let counted: Vec<&FrameCounters> = frames
        .iter()
        .filter_map(|frame| frame.counters.as_ref())
        .collect();
    let stats = |(name, read): &(&'static str, ReadCounter)| {
        let values: Vec<u64> = counted.iter().filter_map(|frame| read(frame)).collect();
        Some(CounterStats {
            name,
            avg: values.iter().sum::<u64>() as f64 / values.len() as f64,
            max: *values.iter().max()?,
            last: *values.last()?,
        })
    };
    COUNTERS.iter().filter_map(stats).collect()
}
