//! Sound: game code plays [`Sound`]s through the [`AudioManager`] in
//! [`Resources::audio`](crate::resource::Resources::audio), and the host's
//! [`AudioOutput`] makes them heard. See `docs/design/engine/audio.md`.

mod device;
mod group;
mod hearing;
mod live;
mod manager;
mod mix;
mod mixer;
mod output;
mod playback;
mod sources;

pub use device::AudioDevice;
pub use live::LiveSound;
pub use manager::{AudioManager, Sound, SoundGroup, SoundId, Volumes};
pub use mix::{MixListener, MixPart};
pub use output::{AudioHold, AudioOutput, StartedSound};

#[cfg(test)]
mod tests;
