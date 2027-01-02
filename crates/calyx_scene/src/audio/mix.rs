use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use kira::effect::{Effect, EffectBuilder};
use kira::info::Info;
use kira::Frame;
use rtrb::{Consumer, Producer, RingBuffer};

/// How many samples fit into the queue: more than a third of a second at the usual rates.
const ROOM: usize = 1 << 14;

/// Hears all that the game plays, as the device gets it, such as to find the echo of that in what
/// a microphone hears. [`AudioManager::take_mix`](super::AudioManager::take_mix) gives it.
///
/// It belongs on the thread that needs it, as it has the samples as soon as they are mixed.
pub struct MixListener {
    samples: Consumer<f32>,
    shared: Arc<Shared>,
}

struct Shared {
    /// How many samples the device plays in a second.
    sample_rate: AtomicU32,
    /// Whether samples did not fit since the listener last read.
    has_gap: AtomicBool,
}

/// What was mixed since the last read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MixPart {
    /// Both ears together, as one channel.
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    /// Whether some are missing, since nobody read for too long.
    pub has_gap: bool,
}

impl MixListener {
    pub fn read(&mut self) -> MixPart {
        let samples = match self.samples.read_chunk(self.samples.slots()) {
            Ok(chunk) => chunk.into_iter().collect(),
            Err(_) => Vec::new(),
        };
        MixPart {
            samples,
            sample_rate: self.shared.sample_rate.load(Ordering::Relaxed),
            has_gap: self.shared.has_gap.swap(false, Ordering::Relaxed),
        }
    }

    /// Whether the game plays through another device by now, so nothing more comes. Another
    /// listener hears that one.
    pub fn is_over(&self) -> bool {
        self.samples.is_abandoned()
    }
}

impl std::fmt::Debug for MixListener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MixListener")
    }
}

/// Sits at the end of a mixer and hands what it plays to the [`MixListener`], once there is one.
pub(super) struct Tap {
    ends: Consumer<End>,
    end: Option<End>,
    sample_rate: u32,
}

/// The audio thread's end of a [`MixListener`].
pub(super) struct End {
    samples: Producer<f32>,
    shared: Arc<Shared>,
}

/// Gives a [`Tap`] its listener.
pub(super) struct TapHandle(Producer<End>);

impl TapHandle {
    /// Another listener. The last one gets nothing more.
    pub fn listen(&mut self) -> Option<MixListener> {
        let (producer, consumer) = RingBuffer::new(ROOM);
        let shared = Arc::new(Shared {
            sample_rate: AtomicU32::new(0),
            has_gap: AtomicBool::new(false),
        });
        let end = End {
            samples: producer,
            shared: shared.clone(),
        };
        self.0.push(end).ok()?;
        Some(MixListener {
            samples: consumer,
            shared,
        })
    }
}

pub(super) struct TapBuilder;

impl EffectBuilder for TapBuilder {
    type Handle = TapHandle;

    fn build(self) -> (Box<dyn Effect>, TapHandle) {
        let (producer, consumer) = RingBuffer::new(4);
        let tap = Tap {
            ends: consumer,
            end: None,
            sample_rate: 0,
        };
        (Box::new(tap), TapHandle(producer))
    }
}

impl Effect for Tap {
    fn init(&mut self, sample_rate: u32, _internal_buffer_size: usize) {
        self.sample_rate = sample_rate;
    }

    fn on_change_sample_rate(&mut self, sample_rate: u32) {
        self.sample_rate = sample_rate;
    }

    fn process(&mut self, input: &mut [Frame], _dt: f64, _info: &Info) {
        if let Ok(end) = self.ends.pop() {
            self.end = Some(end);
        }
        let Some(end) = &mut self.end else {
            return;
        };
        end.shared
            .sample_rate
            .store(self.sample_rate, Ordering::Relaxed);
        for frame in input {
            // What does not fit is lost, as this thread must not wait.
            if end.samples.push((frame.left + frame.right) / 2.0).is_err() {
                end.shared.has_gap.store(true, Ordering::Relaxed);
            }
        }
    }
}
