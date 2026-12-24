use std::io::Cursor;
use std::path::Path;
use std::time::Duration;

use calyx_engine_derive::TypeUuid;
use kira::sound::static_sound::StaticSoundData;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::errors::Error as DecodeError;
use symphonia::core::formats::TrackType;
use symphonia::core::io::MediaSourceStream;

use crate as calyx_engine;
use crate::assets::error::AssetError;
use crate::assets::{Asset, LoadedAsset};
use crate::registries::Registries;

/// A mono or stereo sound decoded from a WAV, OGG Vorbis, FLAC or MP3 file.
#[derive(TypeUuid)]
#[uuid = "d5817ae7-3550-4aea-b625-b32ac4caed36"]
pub struct AudioClip {
    sound: StaticSoundData,
    channels: usize,
}

impl AudioClip {
    pub(crate) fn sound(&self) -> &StaticSoundData {
        &self.sound
    }

    /// How long the sound plays at its own speed.
    pub fn duration(&self) -> Duration {
        self.sound.duration()
    }

    /// 1 for a mono sound, 2 for a stereo one.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Samples per second of each channel.
    pub fn sample_rate(&self) -> u32 {
        self.sound.sample_rate
    }
}

impl Asset for AudioClip {
    fn asset_name() -> &'static str {
        "Audio Clip"
    }

    fn file_extensions() -> &'static [&'static str] {
        &["wav", "ogg", "flac", "mp3"]
    }

    fn from_file(assets: &Registries, path: &Path) -> Result<LoadedAsset<Self>, AssetError> {
        let error = |kind: AssetError| kind.with_path(path).with_type(Self::asset_name());
        let bytes = assets
            .assets()
            .source()
            .read(path)
            .map_err(|err| error(AssetError::LoadError).with_source(err))?;
        // A program that saves over the file empties it before it writes.
        if bytes.is_empty() {
            return Err(error(AssetError::Incomplete).with_source("the audio file is empty"));
        }
        let channels = channel_count(&bytes)
            .map_err(|err| error(AssetError::LoadError).with_source(err))?
            .ok_or_else(|| error(AssetError::LoadError).with_source("the file has no audio"))?;
        let sound = StaticSoundData::from_cursor(Cursor::new(bytes))
            .map_err(|err| error(AssetError::LoadError).with_source(err))?;
        if sound.frames.is_empty() {
            return Err(error(AssetError::LoadError).with_source("the file has no audio"));
        }
        Ok(LoadedAsset::new(Self { sound, channels }))
    }
}

/// The channel count in the headers of an audio file. Kira's decoded sound is
/// always stereo and does not keep it.
fn channel_count(bytes: &[u8]) -> Result<Option<usize>, DecodeError> {
    let stream = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let format = symphonia::default::get_probe().probe(
        &Default::default(),
        stream,
        Default::default(),
        Default::default(),
    )?;
    let track = format.default_track(TrackType::Audio);
    Ok(track.and_then(|track| match &track.codec_params {
        Some(CodecParameters::Audio(params)) => Some(params.channels.as_ref()?.count()),
        _ => None,
    }))
}

#[cfg(test)]
mod tests;
