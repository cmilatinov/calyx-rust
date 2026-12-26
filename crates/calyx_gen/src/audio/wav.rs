//! 16-bit WAV files, which both generators write and the engine reads.

use std::path::Path;

use super::{Clip, RATE};

impl Clip {
    pub fn read(path: &Path) -> Result<Clip, String> {
        let failed = |err: String| format!("cannot read {}: {err}", path.display());
        let bytes = std::fs::read(path).map_err(|err| failed(err.to_string()))?;
        Clip::from_wav(&bytes).map_err(|err| failed(err.to_string()))
    }

    pub fn from_wav(bytes: &[u8]) -> Result<Clip, &'static str> {
        if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
            return Err("it is not a WAV file");
        }
        let mut rest = &bytes[12..];
        let mut count = None;
        while let Some((head, body)) = rest.split_at_checked(8) {
            let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
            let chunk = body.get(..size).ok_or("it is cut off")?;
            match &head[..4] {
                b"fmt " => count = Some(channel_count(chunk)?),
                b"data" => {
                    let count = count.ok_or("it has no format")?;
                    let samples: Vec<f32> = chunk
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
                        .collect();
                    let channel = |c| samples.chunks_exact(count).map(|f| f[c]).collect();
                    return Ok(Clip::new((0..count).map(channel).collect()));
                }
                _ => {}
            }
            // Chunks start at even places.
            rest = body.get(size + size % 2..).unwrap_or_default();
        }
        Err("it has no sound")
    }

    pub fn to_wav(&self) -> Vec<u8> {
        let count = self.channels.len();
        let size = self.frames() * count * 2;
        let mut bytes = Vec::with_capacity(44 + size);
        bytes.extend(b"RIFF");
        bytes.extend((36 + size as u32).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend((count as u16).to_le_bytes());
        bytes.extend((RATE as u32).to_le_bytes());
        bytes.extend(((RATE * count * 2) as u32).to_le_bytes());
        bytes.extend((count as u16 * 2).to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend((size as u32).to_le_bytes());
        for at in 0..self.frames() {
            for channel in &self.channels {
                let sample = (channel[at] * 32768.0).round().clamp(-32768.0, 32767.0);
                bytes.extend((sample as i16).to_le_bytes());
            }
        }
        bytes
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        std::fs::write(path, self.to_wav())
            .map_err(|err| format!("cannot write {}: {err}", path.display()))
    }
}

/// The channel count in a `fmt ` chunk, once the rest is what this reads.
fn channel_count(format: &[u8]) -> Result<usize, &'static str> {
    let number = |at: usize| Some(u16::from_le_bytes([*format.get(at)?, *format.get(at + 1)?]));
    let rate = |at| Some(u32::from(number(at)?) | u32::from(number(at + 2)?) << 16);
    let pcm = matches!(number(0), Some(1 | 0xFFFE)) && number(14) == Some(16);
    if !pcm || rate(4) != Some(RATE as u32) {
        return Err("it is not 16-bit PCM with 48000 samples per second");
    }
    match number(2) {
        Some(count @ 1..=2) => Ok(usize::from(count)),
        _ => Err("it is neither mono nor stereo"),
    }
}
