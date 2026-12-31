use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use kira::info::Info;
use kira::sound::{Sound as KiraSound, SoundData};
use kira::{Frame, Panning};
use nalgebra_glm::Vec3;
use rtrb::{Consumer, Producer, RingBuffer};

use super::hearing::{Heard, Place};
use super::manager::{SoundGroup, SoundId};
use super::mixer::Mixer;

/// How many seconds of samples fit into the queue, beyond the delay.
const ROOM: f32 = 1.0;
/// How many seconds more than twice the delay may wait before the oldest are left out.
const MOST_ABOVE_DELAY: f32 = 0.1;
/// How many seconds stay then even without a delay.
const LEAST_LEFT: f64 = 0.02;
/// A sample below that is silence.
const INAUDIBLE: f32 = 1e-5;
/// How fast a change of volume or direction, and the click of a gap, fade: after this many
/// seconds about a third is left.
const FADE: f64 = 0.003;

/// A sound whose samples the game makes or receives while it plays, such as the voice of
/// another player, for [`AudioManager::play_live`](super::AudioManager::play_live).
///
/// It plays the samples one after the other, as fast as its sample rate says. When there are
/// none it is silent, and goes on with the next.
#[derive(Clone, Copy, Debug)]
pub struct LiveSound {
    pub(super) sample_rate: u32,
    pub(super) volume: f32,
    pub(super) delay: f32,
    pub(super) group: SoundGroup,
    pub(super) place: Option<Place>,
}

impl LiveSound {
    /// One channel with `sample_rate` samples per second.
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: sample_rate.max(1),
            volume: 1.0,
            delay: 0.08,
            group: SoundGroup::Effects,
            place: None,
        }
    }

    pub fn volume(self, volume: f32) -> Self {
        Self { volume, ..self }
    }

    /// How many seconds the first sample after a silence waits, 0.08 by default. That evens out
    /// samples that come irregularly: with less there are gaps, and with more it is late.
    pub fn delay(self, seconds: f32) -> Self {
        Self {
            // Neither negative nor invalid.
            delay: seconds.clamp(0.0, 1.0).max(0.0),
            ..self
        }
    }

    /// The volume group it plays in, Effects by default.
    pub fn group(self, group: SoundGroup) -> Self {
        Self { group, ..self }
    }

    /// Plays from `position`, as [`Sound::at`](super::Sound::at) does.
    /// [`AudioManager::set_position`](super::AudioManager::set_position) moves it.
    pub fn at(self, position: Vec3, loudest_distance: f32, silent_distance: f32) -> Self {
        Self {
            place: Some(Place {
                position,
                loudest_distance,
                silent_distance,
            }),
            ..self
        }
    }
}

/// A [`LiveSound`] that plays.
pub(super) struct PlayingLive {
    pub id: SoundId,
    pub sound: LiveSound,
    heard: Heard,
    /// What the game fed in this frame.
    fed: Vec<f32>,
    /// `None` until it plays in the mixer that there is.
    line: Option<Line>,
}

impl PlayingLive {
    pub fn new(id: SoundId, sound: LiveSound) -> Self {
        Self {
            id,
            sound,
            heard: Heard::PLAIN,
            fed: Vec::new(),
            line: None,
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.sound.volume = volume;
        self.apply();
    }

    pub fn set_heard(&mut self, heard: Heard) {
        self.heard = heard;
        self.apply();
    }

    fn apply(&self) {
        if let Some(line) = &self.line {
            line.controls
                .volume
                .set(self.sound.volume * self.heard.volume);
            line.controls.panning.set(self.heard.panning);
        }
    }

    pub fn feed(&mut self, samples: Vec<f32>) {
        self.fed.extend(samples);
    }

    /// Hands what it was fed to the mixer, where it starts if it does not play yet. What does
    /// not fit is lost.
    pub fn play(&mut self, mixer: &mut Mixer) {
        if self.line.is_none() {
            let track = &mut mixer.group(self.sound.group).sounds.track;
            self.line = track.play(LiveData(self.sound, self.heard)).ok();
        }
        let fed = self.fed.drain(..);
        if let Some(line) = &mut self.line {
            for sample in fed.take(line.samples.slots()) {
                let sample = if sample.is_finite() { sample } else { 0.0 };
                let _ = line.samples.push(sample);
            }
        }
    }

    /// The mixer it played in is gone.
    pub fn lose_mixer(&mut self) {
        self.line = None;
    }
}

/// The host's end of a sound in the mixer. The sound ends when this is dropped.
struct Line {
    samples: Producer<f32>,
    controls: Arc<Controls>,
}

impl Drop for Line {
    fn drop(&mut self) {
        self.controls.is_over.store(true, Ordering::Relaxed);
    }
}

/// What the audio thread reads while it plays.
struct Controls {
    volume: Value,
    panning: Value,
    is_over: AtomicBool,
}

struct Value(AtomicU32);

impl Value {
    fn new(value: f32) -> Self {
        Self(AtomicU32::new(value.to_bits()))
    }

    fn set(&self, value: f32) {
        self.0.store(value.to_bits(), Ordering::Relaxed);
    }

    fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
}

struct LiveData(LiveSound, Heard);

impl SoundData for LiveData {
    type Error = std::convert::Infallible;
    type Handle = Line;

    fn into_sound(self) -> Result<(Box<dyn KiraSound>, Line), Self::Error> {
        let Self(sound, heard) = self;
        let rate = sound.sample_rate as f32;
        let (producer, consumer) = RingBuffer::new(((2.0 * sound.delay + ROOM) * rate) as usize);
        let volume = sound.volume * heard.volume;
        let controls = Arc::new(Controls {
            volume: Value::new(volume),
            panning: Value::new(heard.panning),
            is_over: AtomicBool::new(false),
        });
        let live = Live {
            samples: consumer,
            controls: controls.clone(),
            rate: f64::from(sound.sample_rate),
            delay: f64::from(sound.delay),
            waited: 0.0,
            plays: false,
            between: [0.0; 2],
            at: 0.0,
            volume,
            panning: heard.panning,
            last: 0.0,
            step: 0.0,
            is_over: false,
        };
        let line = Line {
            samples: producer,
            controls,
        };
        Ok((Box::new(live), line))
    }
}

/// The audio thread's end of the queue. It neither allocates nor waits.
struct Live {
    samples: Consumer<f32>,
    controls: Arc<Controls>,
    /// Samples per second.
    rate: f64,
    /// In seconds.
    delay: f64,
    /// How long the first sample has waited, in seconds.
    waited: f64,
    plays: bool,
    /// The two samples it is between, and how far.
    between: [f32; 2],
    at: f64,
    volume: f32,
    panning: f32,
    /// What it played last, before volume and direction.
    last: f32,
    /// What is left of the last jump, such as at the beginning of a gap. It is added and fades, so
    /// no jump clicks.
    step: f32,
    is_over: bool,
}

impl Live {
    /// Leaves out the oldest samples when so many wait that it is far behind.
    fn catch_up(&mut self) {
        let count = |seconds: f64| (seconds * self.rate) as usize;
        let waiting = self.samples.slots();
        if waiting > count(2.0 * self.delay + f64::from(MOST_ABOVE_DELAY)) {
            let excess = waiting - count(self.delay.max(LEAST_LEFT));
            if let Ok(chunk) = self.samples.read_chunk(excess) {
                chunk.commit_all();
            }
            self.between = [self.next().unwrap_or_default(); 2];
            self.jump();
        }
    }

    fn next(&mut self) -> Option<f32> {
        self.samples.pop().ok()
    }

    fn value(&self) -> f32 {
        let [from, to] = self.between;
        from + (to - from) * self.at as f32
    }

    /// What it plays now does not follow what it played last.
    fn jump(&mut self) {
        self.step = self.last - self.value();
    }

    /// Goes on for `dt` seconds and returns what plays then.
    fn advance(&mut self, dt: f64, fades: f32) -> f32 {
        if self.plays {
            self.at += dt * self.rate;
            while self.at >= 1.0 {
                match self.next() {
                    Some(next) => {
                        self.between = [self.between[1], next];
                        self.at -= 1.0;
                    }
                    None => {
                        self.plays = false;
                        (self.between, self.at, self.waited) = ([0.0; 2], 0.0, 0.0);
                        self.jump();
                    }
                }
            }
        } else if !self.samples.is_empty() {
            self.waited += dt;
            if self.waited >= self.delay {
                self.plays = true;
                self.between = [self.next().unwrap_or_default(); 2];
                self.jump();
            }
        }
        self.step -= self.step * fades;
        if self.step.abs() < INAUDIBLE {
            self.step = 0.0;
        }
        self.last = self.value() + self.step;
        self.last
    }
}

impl KiraSound for Live {
    fn process(&mut self, out: &mut [Frame], dt: f64, _info: &Info) {
        let is_over = self.controls.is_over.load(Ordering::Relaxed);
        let volume = if is_over {
            0.0
        } else {
            self.controls.volume.get()
        };
        let panning = self.controls.panning.get();
        let fades = (1.0 - (-dt / FADE).exp()) as f32;
        if self.plays {
            self.catch_up();
        }
        for frame in out {
            self.volume += (volume - self.volume) * fades;
            self.panning += (panning - self.panning) * fades;
            let sample = self.advance(dt, fades) * self.volume;
            *frame = Frame::from_mono(sample).panned(Panning(self.panning));
        }
        self.is_over = is_over && self.volume.abs() < 0.001;
    }

    fn finished(&self) -> bool {
        self.is_over
    }
}
