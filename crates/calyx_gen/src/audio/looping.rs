//! Making a sound that repeats without a click or a jump.
//!
//! Neither generator makes loops. So a longer sound is generated, and a part of
//! it is chosen whose start sounds like what follows its end. The start then
//! fades over from what follows the end, so the last sample is followed by the
//! one that followed it before.

use serde::{Deserialize, Serialize};

use super::{decibels, Clip, RATE};

/// How long the start fades over from what follows the end.
const FADE: usize = RATE * 3 / 2;

/// Sounds are compared in steps of 0.1 s, over 4 s.
const STEP: usize = RATE / 10;
const COMPARED: usize = 40;

/// The notes that are compared: four octaves from C2 on.
const NOTES: usize = 48;

/// How much longer or shorter than asked a loop may be.
const TOLERANCE: f32 = 0.15;

pub struct Loop {
    pub clip: Clip,
    /// Where it starts in the longer sound, in seconds.
    pub start: f32,
    /// How different the longer sound is after the start and after the end,
    /// from 0 for the same to 1 for nothing in common.
    pub difference: f32,
}

/// What happens where a loop starts again.
#[derive(Debug, Deserialize, Serialize)]
pub struct Seam {
    /// The step between the last and the first sample, compared to the largest
    /// one within 0.1 s. A click is well above 1.
    pub step: f32,
    /// How much louder the first 0.5 s are than the last, in decibels.
    pub level_change_db: f32,
    /// The largest such change anywhere else in the loop.
    pub largest_level_change_db: f32,
}

impl Clip {
    /// The shortest loop, in seconds, so that the fade is not most of it.
    pub const SHORTEST_LOOP: f32 = 3.0;

    /// How long a sound has to be to make a loop of `seconds`.
    pub fn seconds_for_loop(seconds: f32) -> f32 {
        seconds * (1.0 + TOLERANCE) + (COMPARED * STEP) as f32 / RATE as f32
    }

    /// The longest loop that a sound of `seconds` is enough for, in whole seconds.
    pub fn longest_loop(seconds: f32) -> f32 {
        ((seconds - (COMPARED * STEP) as f32 / RATE as f32) / (1.0 + TOLERANCE)).floor()
    }

    /// The part of about `seconds` that repeats best, or `None` when the
    /// sound is too short or fades out too early for one.
    pub fn best_loop(&self, seconds: f32) -> Option<Loop> {
        let (start, end, difference) = self.best_ends(seconds)?;
        let (start, end) = (start * STEP, self.aligned(start * STEP, end * STEP));
        let mut clip = self.part(start, end - start);
        // Sounds that differ need more of both in the middle of the fade to
        // stay as loud as sounds that are the same.
        let alike = self.likeness(start, end, FADE).max(0.0);
        for (channel, source) in clip.channels.iter_mut().zip(&self.channels) {
            for at in 0..FADE {
                let turn = at as f32 / FADE as f32 * std::f32::consts::FRAC_PI_2;
                let (new, old) = turn.sin_cos();
                let both = (1.0 + 2.0 * new * old * alike).sqrt();
                channel[at] = (channel[at] * new + source[end + at] * old) / both;
            }
        }
        Some(Loop {
            clip,
            start: start as f32 / RATE as f32,
            difference,
        })
    }

    /// The steps between which the sound repeats best, and how different it is
    /// after them. Parts that are much quieter than the rest do not count, so
    /// that a seam is not in the silence of an intro and an ending.
    fn best_ends(&self, seconds: f32) -> Option<(usize, usize, f32)> {
        let notes = self.notes();
        let powers: Vec<f32> = notes
            .iter()
            .map(|n| n.iter().map(|v| v * v).sum())
            .collect();
        let part = |at: usize| powers[at..at + COMPARED].iter().sum::<f32>();
        let usual = powers.iter().sum::<f32>() / powers.len() as f32 * COMPARED as f32;
        let steps = |seconds: f32| (seconds * RATE as f32 / STEP as f32).round() as usize;
        // `aligned` may move the end back by more than a step.
        let shortest = steps(seconds * (1.0 - TOLERANCE)).max(FADE.div_ceil(STEP) + 2);
        let longest = steps(seconds * (1.0 + TOLERANCE));
        let last = notes.len().checked_sub(COMPARED)?;
        let mut best: Option<(usize, usize, f32)> = None;
        for start in 0..last {
            for end in start + shortest..=(start + longest).min(last) {
                let (one, other) = (part(start), part(end));
                if one.min(other) < usual * 0.25 {
                    continue;
                }
                let differs: f32 = (0..COMPARED)
                    .flat_map(|at| notes[start + at].iter().zip(&notes[end + at]))
                    .map(|(a, b)| (a - b) * (a - b))
                    .sum();
                let difference = differs / (one + other);
                if best.is_none_or(|(_, _, least)| difference < least) {
                    best = Some((start, end, difference));
                }
            }
        }
        best
    }

    /// How loud each note is in each step, from windows twice as long.
    fn notes(&self) -> Vec<[f32; NOTES]> {
        /// Fewer samples hold the notes too, and take less time.
        const LESS: usize = 8;
        let samples: Vec<f32> = self.mono().channels[0]
            .as_chunks::<LESS>()
            .0
            .iter()
            .map(|some| some.iter().sum::<f32>() / LESS as f32)
            .collect();
        let turns: [f32; NOTES] = std::array::from_fn(|note| {
            let tone = 65.41 * 2.0f32.powf(note as f32 / 12.0);
            std::f32::consts::TAU * tone * LESS as f32 / RATE as f32
        });
        let window = 2 * STEP / LESS;
        let curve: Vec<f32> = (0..window)
            .map(|at| {
                (std::f32::consts::PI * at as f32 / window as f32)
                    .sin()
                    .powi(2)
            })
            .collect();
        (0..=samples.len().saturating_sub(window))
            .step_by(STEP / LESS)
            .filter(|start| start + window <= samples.len())
            .map(|start| {
                turns.map(|turn| {
                    // Goertzel's way to measure one frequency.
                    let double = 2.0 * turn.cos();
                    let (mut last, mut before) = (0.0f32, 0.0f32);
                    for (sample, weight) in samples[start..].iter().zip(&curve) {
                        (last, before) = (sample * weight + double * last - before, last);
                    }
                    let power = last * last + before * before - double * last * before;
                    // An even weight for quiet and loud notes, nearer to hearing.
                    power.max(0.0).powf(0.25)
                })
            })
            .collect()
    }

    /// The place near `end` from which the waves run most like those from
    /// `start` on, so that beats and tones meet.
    fn aligned(&self, start: usize, end: usize) -> usize {
        let best = |places: &mut dyn Iterator<Item = usize>, every: usize| {
            let likeness = |at: &usize| self.likeness_of(start, *at, FADE, every);
            places
                .map(|at| (at, likeness(&at)))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map_or(end, |(at, _)| at)
        };
        let last = self.frames() - FADE;
        let near = best(&mut (end - STEP..=(end + STEP).min(last)).step_by(8), 8);
        best(&mut (near - 8..=(near + 8).min(last)), 1)
    }

    /// The correlation of `frames` samples from `one` and from `other` on: 1
    /// for the same waves, 0 for unrelated ones.
    fn likeness(&self, one: usize, other: usize, frames: usize) -> f32 {
        self.likeness_of(one, other, frames, 1)
    }

    /// The same from only one in `every` samples.
    fn likeness_of(&self, one: usize, other: usize, frames: usize, every: usize) -> f32 {
        let (mut both, mut first, mut second) = (0.0, 0.0, 0.0);
        for channel in &self.channels {
            let a = channel[one..one + frames].iter().step_by(every);
            let b = channel[other..other + frames].iter().step_by(every);
            for (a, b) in a.zip(b) {
                both += a * b;
                first += a * a;
                second += b * b;
            }
        }
        both / (first * second).sqrt().max(1e-9)
    }

    /// Its last `frames` samples and then its first ones, as a loop plays them.
    pub fn around_seam(&self, frames: usize) -> Clip {
        let frames = frames.min(self.frames());
        let join =
            |channel: &Vec<f32>| [&channel[channel.len() - frames..], &channel[..frames]].concat();
        Clip::new(self.channels.iter().map(join).collect())
    }

    /// Measures where this sound, played as a loop, starts again.
    pub fn seam(&self) -> Seam {
        const AROUND: usize = RATE / 10;
        const HALF: usize = RATE / 2;
        let frames = self.frames();
        let step = |channel: &Vec<f32>, at: usize| {
            (channel[at % frames] - channel[(at + frames - 1) % frames]).abs()
        };
        let steps = self.channels.iter().map(|channel| {
            let around = (1..AROUND).flat_map(|by| [frames - by, frames + by]);
            let largest = around.map(|at| step(channel, at)).fold(1e-6, f32::max);
            step(channel, frames) / largest
        });
        let change = |at: usize| {
            decibels(self.level(at % frames, HALF)) - decibels(self.level(at - HALF, HALF))
        };
        let elsewhere = (HALF..=frames.saturating_sub(HALF)).step_by(STEP);
        Seam {
            step: steps.fold(0.0, f32::max),
            level_change_db: change(frames),
            largest_level_change_db: elsewhere.map(|at| change(at).abs()).fold(0.0, f32::max),
        }
    }
}
