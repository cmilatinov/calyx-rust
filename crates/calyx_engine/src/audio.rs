//! Sound: game code plays [`Sound`]s through the [`AudioManager`] in
//! [`Resources::audio`](crate::resource::Resources::audio), and the host's
//! [`AudioOutput`] makes them heard. See `docs/design/engine/audio.md`.

mod device;
mod group;
mod manager;
mod output;
mod playback;

pub use manager::{AudioManager, Sound, SoundId, Volumes};
pub use output::{AudioHold, AudioOutput, StartedSound};

#[cfg(test)]
mod tests;
