use kira::track::{TrackBuilder, TrackHandle};
use kira::Tween;

use super::device::Device;
use super::playback::decibels;

/// The mixer tracks of one volume group.
pub(super) struct Group {
    /// Has the group's volume.
    volume: TrackHandle,
    /// Holds the group's sounds, so they pause and end together.
    pub sounds: TrackHandle,
    paused: bool,
}

impl Group {
    pub fn new(mixer: &mut kira::AudioManager<Device>) -> Self {
        let mut volume = mixer
            .add_sub_track(TrackBuilder::new())
            .expect("the mixer has room for a track per group");
        let sounds = sounds_track(&mut volume);
        Self {
            volume,
            sounds,
            paused: false,
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume.set_volume(decibels(volume), Tween::default());
    }

    pub fn set_paused(&mut self, paused: bool) {
        if paused == self.paused {
            return;
        }
        self.paused = paused;
        if paused {
            self.sounds.pause(Tween::default());
        } else {
            self.sounds.resume(Tween::default());
        }
    }

    /// Ends every sound at once. A new track replaces the old one, since a
    /// paused track would keep its sounds until it resumes.
    pub fn end_sounds(&mut self) {
        self.sounds = sounds_track(&mut self.volume);
        self.paused = false;
    }
}

fn sounds_track(group: &mut TrackHandle) -> TrackHandle {
    group
        .add_sub_track(TrackBuilder::new())
        .expect("a group has room for its sounds' track")
}
