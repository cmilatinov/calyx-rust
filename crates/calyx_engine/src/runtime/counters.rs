//! What a host counts in each frame that the profiler records.

use crate::profiler::{self, FrameCounters, RenderCounts};
use crate::render::{ParticleSimulation, RenderContext};
use crate::scene::Scene;

/// Adds to the profiler's current frame what `scene`, which the host shows, holds,
/// the GPU memory in use and `render`, what the game view drew if the frame rendered
/// one. Reads nothing while the profiler does not record. The host calls it once a
/// frame, on the thread of its frame loop.
pub fn record_frame_counters(
    render_context: &RenderContext,
    scene: &Scene,
    particles: &ParticleSimulation,
    render: Option<RenderCounts>,
) {
    if !profiler::is_capturing() {
        return;
    }
    let memory = render_context.device().get_internal_counters().hal;
    // A backend that does not count its memory leaves these at zero.
    let bytes = |count: isize| u64::try_from(count).ok().filter(|&bytes| bytes > 0);
    let simulates_scene = particles.scene_id() == Some(scene.id());
    let live = particles
        .systems()
        .filter(|_| simulates_scene)
        .filter_map(|system| particles.live_count(system));
    let physics = scene.physics();
    profiler::record_counters(FrameCounters {
        render,
        texture_bytes: bytes(memory.texture_memory.read()),
        buffer_bytes: bytes(memory.buffer_memory.read()),
        objects: scene.objects().count() as u64,
        rigid_bodies: physics.bodies.len() as u64,
        colliders: physics.colliders.len() as u64,
        live_particles: live.map(u64::from).sum(),
    });
}

#[cfg(test)]
mod tests;
