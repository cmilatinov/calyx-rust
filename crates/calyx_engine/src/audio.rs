//! Sound: game code plays [`Sound`]s through the [`AudioManager`] in
//! [`Resources::audio`](crate::resource::Resources::audio), and the host's
//! [`AudioOutput`] makes them heard. See `docs/design/engine/audio.md`.

mod device;
mod manager;
mod output;

pub use manager::{AudioManager, Sound, SoundId};
pub use output::{AudioOutput, StartedSound};

#[cfg(test)]
mod tests;
