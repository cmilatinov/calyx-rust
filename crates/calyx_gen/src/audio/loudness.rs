//! How loud a sound is to a person, in LUFS, as ITU-R BS.1770-4 measures it.

use super::{Clip, RATE};

/// The standard's window, and how far the next one is.
const BLOCK: usize = RATE * 2 / 5;
const HOP: usize = BLOCK / 4;

impl Clip {
    /// The loudness of its loudest 0.4 s, for a short sound.
    pub fn loudest_moment(&self) -> f32 {
        lufs(self.block_powers().into_iter().fold(0.0, f64::max))
    }

    /// The loudness of the whole, for a long sound. Pauses do not count.
    pub fn loudness(&self) -> f32 {
        let blocks = self.block_powers();
        let above = |limit: f32| {
            let loud: Vec<f64> = blocks
                .iter()
                .copied()
                .filter(|p| lufs(*p) > limit)
                .collect();
            loud.iter().sum::<f64>() / loud.len().max(1) as f64
        };
        lufs(above(lufs(above(-70.0)) - 10.0))
    }

    /// The power of each block, with the weights of the standard. A mono sound
    /// counts double, because both speakers play it.
    fn block_powers(&self) -> Vec<f64> {
        // The response of the head, then that of the ear to low tones.
        const HEAD: Filter = Filter {
            b: [1.53512485958697, -2.69169618940638, 1.19839281085285],
            a: [-1.69065929318241, 0.73248077421585],
        };
        const EAR: Filter = Filter {
            b: [1.0, -2.0, 1.0],
            a: [-1.99004745483398, 0.99007225036621],
        };
        let mut squares = vec![0.0; self.frames().max(BLOCK)];
        let copies = 2.0 / self.channels.len() as f64;
        for channel in &self.channels {
            let samples = channel.iter().map(|sample| f64::from(*sample));
            let heard = EAR.apply(HEAD.apply(samples));
            for (square, sample) in squares.iter_mut().zip(heard) {
                *square += sample * sample * copies;
            }
        }
        (0..=squares.len() - BLOCK)
            .step_by(HOP)
            .map(|start| squares[start..start + BLOCK].iter().sum::<f64>() / BLOCK as f64)
            .collect()
    }
}

fn lufs(power: f64) -> f32 {
    (-0.691 + 10.0 * power.max(1e-12).log10()) as f32
}

struct Filter {
    b: [f64; 3],
    a: [f64; 2],
}

impl Filter {
    fn apply(&self, input: impl Iterator<Item = f64>) -> impl Iterator<Item = f64> {
        let (b, a) = (self.b, self.a);
        let mut held = [0.0; 2];
        input.map(move |x| {
            let y = b[0] * x + held[0];
            held = [b[1] * x - a[0] * y + held[1], b[2] * x - a[1] * y];
            y
        })
    }
}
