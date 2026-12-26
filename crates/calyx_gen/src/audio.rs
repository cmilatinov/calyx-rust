//! Sound in memory: reading and writing WAV files, cutting, making loops and
//! measuring.

mod looping;
mod loudness;
mod wav;

pub use looping::{Loop, Seam};

/// Samples per second. Both generators make this many.
pub const RATE: usize = 48_000;

/// Silence is looked for in windows of 5 ms.
const WINDOW: usize = RATE / 200;

/// A mono or stereo sound, whose loudest possible sample is 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    /// The samples of each channel, all equally many.
    channels: Vec<Vec<f32>>,
}

impl Clip {
    pub fn new(channels: Vec<Vec<f32>>) -> Self {
        assert!(!channels.is_empty() && channels.iter().all(|c| c.len() == channels[0].len()));
        Self { channels }
    }

    pub fn channels(&self) -> &[Vec<f32>] {
        &self.channels
    }

    /// Samples of each channel.
    pub fn frames(&self) -> usize {
        self.channels[0].len()
    }

    pub fn seconds(&self) -> f32 {
        self.frames() as f32 / RATE as f32
    }

    /// Its channels mixed into one.
    pub fn mono(&self) -> Clip {
        let share = 1.0 / self.channels.len() as f32;
        let mixed = (0..self.frames())
            .map(|at| self.channels.iter().map(|c| c[at]).sum::<f32>() * share)
            .collect();
        Clip::new(vec![mixed])
    }

    pub fn peak(&self) -> f32 {
        let samples = self.channels.iter().flatten();
        samples.fold(0.0, |peak, sample| peak.max(sample.abs()))
    }

    pub fn amplify(&mut self, gain: f32) {
        for sample in self.channels.iter_mut().flatten() {
            *sample *= gain;
        }
    }

    /// Whether its waves are cut off at full volume, which is heard as
    /// distortion and cannot be repaired. One sample there is only a peak.
    pub fn is_clipped(&self) -> bool {
        const FULL: f32 = 0.999;
        self.channels.iter().any(|channel| {
            channel
                .windows(4)
                .any(|run| run.iter().all(|s| *s >= FULL) || run.iter().all(|s| *s <= -FULL))
        })
    }

    /// The sound without the silence around it, or `None` when it is all
    /// silent. The end fades out, because the cut may be in a quiet rest.
    pub fn trimmed(&self) -> Option<Clip> {
        /// Compared to the loudest window. What is quieter counts as silent.
        const START: f32 = 0.01;
        const END: f32 = 0.003;
        /// Louder than the last bit of a 16-bit file.
        const AUDIBLE: f32 = 0.0003;
        const FADE: usize = RATE / 50;

        let levels = self.levels();
        let loudest = levels.iter().fold(0.0f32, |a, b| a.max(*b));
        if loudest < AUDIBLE {
            return None;
        }
        let first = levels.iter().position(|level| *level >= loudest * START)?;
        let last = levels.iter().rposition(|level| *level >= loudest * END)?;
        // One window more on each side keeps the start of the attack.
        let start = first.saturating_sub(1) * WINDOW;
        let end = ((last + 2) * WINDOW).min(self.frames());
        let mut clip = self.part(start, end - start);
        let fade = FADE.min(clip.frames());
        for channel in &mut clip.channels {
            for (left, sample) in channel.iter_mut().rev().take(fade).enumerate() {
                *sample *= left as f32 / fade as f32;
            }
            // The first sample may be off zero, which would click.
            for (at, sample) in channel.iter_mut().take(WINDOW / 4).enumerate() {
                *sample *= at as f32 / (WINDOW / 4) as f32;
            }
        }
        Some(clip)
    }

    /// The separate sounds in it, such as the footsteps of somebody walking.
    /// Leaves out what the start or the end of the clip may have cut off, and
    /// noises much quieter than the loudest sound.
    pub fn events(&self) -> Vec<Clip> {
        /// Compared to the loudest window. What is quieter lies between two.
        const BETWEEN: f32 = 0.01;
        /// A shorter rest is part of one sound.
        const REST: usize = 12;
        /// Compared to the loudest window. A sound without one as loud is noise.
        const NOISE: f32 = 0.1;

        let levels = self.levels();
        let loudest = |levels: &[f32]| levels.iter().fold(0.0f32, |a, b| a.max(*b));
        let whole = loudest(&levels);
        let mut found = Vec::new();
        let mut start = None;
        let mut rest = REST;
        for (at, level) in levels.iter().enumerate() {
            if *level > whole * BETWEEN {
                // At the start of the clip nothing tells how long the rest was.
                if rest >= REST {
                    start = (at > 0).then_some(at);
                }
                rest = 0;
            } else {
                rest += 1;
                if let (REST, Some(start)) = (rest, start) {
                    if loudest(&levels[start..at]) > whole * NOISE {
                        found.push(self.part(start * WINDOW, (at - start) * WINDOW));
                    }
                }
            }
        }
        let sounds = found.iter().filter_map(Clip::trimmed);
        sounds.collect()
    }

    /// The level of each window.
    fn levels(&self) -> Vec<f32> {
        (0..self.frames())
            .step_by(WINDOW)
            .map(|start| self.level(start, WINDOW))
            .collect()
    }

    pub fn part(&self, start: usize, frames: usize) -> Clip {
        let cut = |channel: &Vec<f32>| channel[start..start + frames].to_vec();
        Clip::new(self.channels.iter().map(cut).collect())
    }

    /// The root mean square of up to `frames` samples from `start` on.
    fn level(&self, start: usize, frames: usize) -> f32 {
        let end = (start + frames).min(self.frames());
        let samples = self.channels.iter().flat_map(|c| &c[start..end]);
        let power: f32 = samples.map(|sample| sample * sample).sum();
        (power / ((end - start) * self.channels.len()) as f32).sqrt()
    }
}

/// A factor in decibels.
pub fn decibels(factor: f32) -> f32 {
    20.0 * factor.max(1e-9).log10()
}

/// The factor of some decibels.
pub fn factor(decibels: f32) -> f32 {
    10.0f32.powf(decibels / 20.0)
}

#[cfg(test)]
mod tests;
