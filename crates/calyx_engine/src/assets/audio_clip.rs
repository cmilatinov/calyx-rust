use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use calyx_engine_derive::TypeUuid;
use kira::sound::static_sound::StaticSoundData;
use kira::sound::streaming::StreamingSoundData;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::errors::Error as DecodeError;
use symphonia::core::formats::TrackType;
use symphonia::core::io::MediaSourceStream;

use crate as calyx_engine;
use crate::assets::error::AssetError;
use crate::assets::{Asset, LoadedAsset};
use crate::registries::Registries;

/// Clips this long or longer are decoded as they play. Ten seconds of decoded
/// sound take about 4 MB.
const STREAMED_FROM: Duration = Duration::from_secs(10);

/// A mono or stereo sound from a WAV, OGG Vorbis, FLAC or MP3 file.
#[derive(TypeUuid)]
#[uuid = "d5817ae7-3550-4aea-b625-b32ac4caed36"]
pub struct AudioClip {
    data: ClipData,
    duration: Duration,
    channels: usize,
    sample_rate: u32,
}

/// What a clip holds in memory.
pub(crate) enum ClipData {
    /// The samples of a short clip.
    Decoded(StaticSoundData),
    /// The file of a long clip, such as music.
    Encoded(Arc<[u8]>),
}

impl AudioClip {
    pub(crate) fn data(&self) -> &ClipData {
        &self.data
    }

    /// How long the sound plays at its own speed.
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// 1 for a mono sound, 2 for a stereo one.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Samples per second of each channel.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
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
        let (channels, sample_rate) = header(&bytes)
            .map_err(|err| error(AssetError::LoadError).with_source(err))?
            .ok_or_else(|| error(AssetError::LoadError).with_source("the file has no audio"))?;
        let bytes: Arc<[u8]> = bytes.into();
        // A file that does not say how long it is has to be decoded to know.
        let stream = StreamingSoundData::from_cursor(Cursor::new(bytes.clone()));
        let streamed = stream
            .map(|stream| stream.duration())
            .ok()
            .filter(|&duration| duration >= STREAMED_FROM && channels <= 2);
        let (data, duration) = match streamed {
            Some(duration) => (ClipData::Encoded(bytes), duration),
            None => {
                let sound = StaticSoundData::from_cursor(Cursor::new(bytes))
                    .map_err(|err| error(AssetError::LoadError).with_source(err))?;
                if sound.frames.is_empty() {
                    return Err(error(AssetError::LoadError).with_source("the file has no audio"));
                }
                let duration = sound.duration();
                (ClipData::Decoded(sound), duration)
            }
        };
        Ok(LoadedAsset::new(Self {
            data,
            duration,
            channels,
            sample_rate,
        }))
    }
}

/// The channel count and sample rate in the headers of an audio file. Kira's
/// decoded sound is always stereo and does not keep the channel count.
fn header(bytes: &[u8]) -> Result<Option<(usize, u32)>, DecodeError> {
    let stream = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let format = symphonia::default::get_probe().probe(
        &Default::default(),
        stream,
        Default::default(),
        Default::default(),
    )?;
    let track = format.default_track(TrackType::Audio);
    Ok(track.and_then(|track| match &track.codec_params {
        Some(CodecParameters::Audio(params)) => {
            Some((params.channels.as_ref()?.count(), params.sample_rate?))
        }
        _ => None,
    }))
}

#[cfg(test)]
mod tests;
