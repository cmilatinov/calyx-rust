//! The frames the profiler keeps: the latest ones, and the slowest since the
//! last reset.

use std::collections::VecDeque;
use std::sync::Arc;

use super::report::{slowest_of, FrameSample, ScopeSample, SLOWEST_FRAMES};
use super::{GPU_DEADLINE_FRAMES, HISTORY_FRAMES};

const CAPACITY: usize = HISTORY_FRAMES + GPU_DEADLINE_FRAMES;

/// A frame moves into the slowest ones only as it leaves the latest ones.
/// Until then it is looked for there, so no frame is copied, and the GPU's
/// timings have arrived long before it moves. Frames are shared, so that a report
/// can be made of them while the profiler records the next ones.
#[derive(Default)]
pub(super) struct History {
    latest: VecDeque<Arc<FrameSample>>,
    /// The slowest frames that left `latest`, slowest first.
    slowest: Vec<Arc<FrameSample>>,
    /// Index of the first frame that counts for the slowest ones.
    slowest_from: u64,
}

impl History {
    pub fn latest(&self) -> &VecDeque<Arc<FrameSample>> {
        &self.latest
    }

    pub fn push(&mut self, sample: FrameSample) {
        if self.latest.len() == CAPACITY {
            if let Some(oldest) = self.latest.pop_front() {
                self.keep_if_slow(oldest);
            }
        }
        self.latest.push_back(Arc::new(sample));
    }

    fn keep_if_slow(&mut self, sample: Arc<FrameSample>) {
        if sample.loads_scene || sample.index < self.slowest_from {
            return;
        }
        let place = self
            .slowest
            .partition_point(|kept| kept.frame_ns >= sample.frame_ns);
        if place < SLOWEST_FRAMES {
            self.slowest.insert(place, sample);
            self.slowest.truncate(SLOWEST_FRAMES);
        }
    }

    /// Adds the GPU's timings to `frame`, if it is still among the latest.
    pub fn set_gpu(&mut self, frame: u64, passes: Vec<ScopeSample>) {
        let mut latest = self.latest.iter_mut().rev();
        if let Some(sample) = latest.find(|sample| sample.index == frame) {
            // Copies the frame if a report is being made of it.
            Arc::make_mut(sample).gpu = Some(passes);
        }
    }

    /// The slowest frames since the last reset, slowest first.
    pub fn slowest(&self) -> Vec<&FrameSample> {
        let latest = self.latest.iter();
        let counted = latest.filter(|sample| sample.index >= self.slowest_from);
        slowest_of(self.slowest.iter().chain(counted).map(Arc::as_ref))
    }

    /// Forgets the slowest frames and looks for them from the frame `first` on.
    pub fn reset_slowest(&mut self, first: u64) {
        self.slowest.clear();
        self.slowest_from = first;
    }
}
