use std::time::Duration;

use kira::sound::static_sound::StaticSoundHandle;
use kira::sound::streaming::{StreamingSoundData, StreamingSoundHandle};
use kira::sound::{FromFileError, PlaybackState};
use kira::track::TrackHandle;
use kira::{Decibels, Easing, Panning, PlaybackRate, Tween};

use crate::assets::audio_clip::{AudioClip, ClipData};

/// How a clip starts on a track.
pub(super) struct Start {
    pub volume: f32,
    /// -1 is left and 1 is right.
    pub panning: f32,
    pub pitch: f32,
    pub looped: bool,
    pub fade_in: Duration,
}

/// A clip that plays, from its decoded samples or decoded as it plays.
pub(super) enum Playback {
    Decoded(StaticSoundHandle),
    Streamed(StreamingSoundHandle<FromFileError>),
}

impl Playback {
    pub fn start(clip: &AudioClip, track: &mut TrackHandle, start: Start) -> Result<Self, String> {
        let volume = decibels(start.volume);
        let rate = playback_rate(start.pitch);
        let fade_in = (!start.fade_in.is_zero()).then(|| fade(start.fade_in, Easing::OutPowi(4)));
        match clip.data() {
            ClipData::Decoded(sound) => {
                let mut sound = sound
                    .volume(volume)
                    .panning(start.panning)
                    .playback_rate(rate)
                    .fade_in_tween(fade_in);
                if start.looped {
                    sound = sound.loop_region(..);
                }
                let handle = track.play(sound).map_err(|error| error.to_string())?;
                Ok(Self::Decoded(handle))
            }
            ClipData::Encoded(file) => {
                let mut sound = StreamingSoundData::from_cursor(std::io::Cursor::new(file.clone()))
                    .map_err(|error| error.to_string())?
                    .volume(volume)
                    .panning(start.panning)
                    .playback_rate(rate)
                    .fade_in_tween(fade_in);
                if start.looped {
                    sound = sound.loop_region(..);
                }
                let handle = track.play(sound).map_err(|error| error.to_string())?;
                Ok(Self::Streamed(handle))
            }
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        let volume = decibels(volume);
        match self {
            Self::Decoded(handle) => handle.set_volume(volume, Tween::default()),
            Self::Streamed(handle) => handle.set_volume(volume, Tween::default()),
        }
    }

    pub fn set_pitch(&mut self, pitch: f32) {
        let rate = playback_rate(pitch);
        match self {
            Self::Decoded(handle) => handle.set_playback_rate(rate, Tween::default()),
            Self::Streamed(handle) => handle.set_playback_rate(rate, Tween::default()),
        }
    }

    pub fn set_panning(&mut self, panning: f32) {
        let panning = Panning(panning);
        match self {
            Self::Decoded(handle) => handle.set_panning(panning, Tween::default()),
            Self::Streamed(handle) => handle.set_panning(panning, Tween::default()),
        }
    }

    /// Ends it after it has faded out, or at once without a click.
    pub fn stop(&mut self, fade_out: Duration) {
        let tween = if fade_out.is_zero() {
            Tween::default()
        } else {
            fade(fade_out, Easing::InPowi(4))
        };
        match self {
            Self::Decoded(handle) => handle.stop(tween),
            Self::Streamed(handle) => handle.stop(tween),
        }
    }

    pub fn has_ended(&self) -> bool {
        let state = match self {
            Self::Decoded(handle) => handle.state(),
            Self::Streamed(handle) => handle.state(),
        };
        state == PlaybackState::Stopped
    }

    /// Why decoding failed, which ends it.
    pub fn take_error(&mut self) -> Option<FromFileError> {
        match self {
            Self::Decoded(_) => None,
            Self::Streamed(handle) => handle.pop_error(),
        }
    }
}

/// Kira fades in decibels, from or to -60. Halfway along the fourth power both
/// ends of a crossfade are about 4 dB down, so together they stay about as loud
/// as one. In a straight line they would be 30 dB down.
fn fade(duration: Duration, easing: Easing) -> Tween {
    Tween {
        duration,
        easing,
        ..Default::default()
    }
}

pub(super) fn decibels(volume: f32) -> Decibels {
    if volume > 0.0 {
        Decibels(20.0 * volume.log10())
    } else {
        Decibels::SILENCE
    }
}

/// A pitch of 0 or less would hold or reverse the sound, which then never ends.
fn playback_rate(pitch: f32) -> PlaybackRate {
    PlaybackRate(f64::from(pitch.max(0.01)))
}
