use kira::track::{TrackBuilder, TrackHandle};
use kira::Tween;

use super::device::Device;
use super::playback::decibels;

/// The mixer track that has the volume of one group, over the tracks of its
/// sounds.
pub(super) struct Group {
    volume: TrackHandle,
    /// The sounds of the scene that plays.
    pub sounds: SoundTrack,
}

impl Group {
    pub fn new(mixer: &mut kira::AudioManager<Device>) -> Self {
        let mut volume = mixer
            .add_sub_track(TrackBuilder::new())
            .expect("the mixer has room for a track per group");
        let sounds = SoundTrack::new(&mut volume);
        Self { volume, sounds }
    }

    /// Another track of sounds in this group, which pauses and ends apart from
    /// the scene's.
    pub fn add_track(&mut self) -> SoundTrack {
        SoundTrack::new(&mut self.volume)
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume.set_volume(decibels(volume), Tween::default());
    }

    /// Ends the scene's sounds at once. A new track replaces the old one, since
    /// a paused track would keep its sounds until it resumes.
    pub fn end_sounds(&mut self) {
        self.sounds = self.add_track();
    }
}

/// Sounds that pause together.
pub(super) struct SoundTrack {
    pub track: TrackHandle,
    paused: bool,
}

impl SoundTrack {
    fn new(group: &mut TrackHandle) -> Self {
        let track = group
            .add_sub_track(TrackBuilder::new())
            .expect("a group has room for its sounds' tracks");
        Self {
            track,
            paused: false,
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        if paused == self.paused {
            return;
        }
        self.paused = paused;
        if paused {
            self.track.pause(Tween::default());
        } else {
            self.track.resume(Tween::default());
        }
    }
}
