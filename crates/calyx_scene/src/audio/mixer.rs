use kira::backend::cpal::Error;
use kira::track::{MainTrackBuilder, TrackBuilder, TrackHandle};
use kira::{AudioManagerSettings, Capacities, Tween};

use super::device::{Device, DeviceKind};
use super::group::{Group, SoundTrack};
use super::manager::{SoundGroup, Volumes};
use super::mix::{TapBuilder, TapHandle};
use super::playback::decibels;

/// The mixer of one device, with its tracks. Another device needs another mixer.
pub(super) struct Mixer {
    manager: kira::AudioManager<Device>,
    /// Holds every group and has the master volume.
    game: TrackHandle,
    pub effects: Group,
    pub ui: Group,
    pub music_group: Group,
    /// The game's music, which goes on when the scene changes.
    pub music_track: SoundTrack,
    /// Hears all of it.
    pub tap: TapHandle,
    /// The volumes the tracks have.
    volumes: Volumes,
    pub preview_track: TrackHandle,
}

impl Mixer {
    pub fn open(kind: DeviceKind) -> Result<Self, Error> {
        let mut main_track_builder = MainTrackBuilder::default();
        let tap = main_track_builder.add_effect(TapBuilder);
        let mut manager = kira::AudioManager::new(AudioManagerSettings {
            capacities: Capacities::default(),
            main_track_builder,
            internal_buffer_size: 128,
            backend_settings: kind,
        })?;
        let mut add_track = || {
            manager
                .add_sub_track(TrackBuilder::new())
                .expect("a new mixer has room for two tracks")
        };
        let mut game = add_track();
        let preview_track = add_track();
        let mut music_group = Group::new(&mut game);
        Ok(Self {
            effects: Group::new(&mut game),
            ui: Group::new(&mut game),
            game,
            preview_track,
            music_track: music_group.add_track(),
            music_group,
            manager,
            tap,
            volumes: Volumes {
                master: 1.0,
                music: 1.0,
                effects: 1.0,
                ui: 1.0,
            },
        })
    }

    pub fn device(&mut self) -> &mut Device {
        self.manager.backend_mut()
    }

    pub fn group(&mut self, group: SoundGroup) -> &mut Group {
        match group {
            SoundGroup::Effects => &mut self.effects,
            SoundGroup::Music => &mut self.music_group,
            SoundGroup::Ui => &mut self.ui,
        }
    }

    pub fn groups(&mut self) -> [&mut Group; 3] {
        [&mut self.effects, &mut self.ui, &mut self.music_group]
    }

    pub fn set_volumes(&mut self, volumes: Volumes) {
        if volumes == self.volumes {
            return;
        }
        self.volumes = volumes;
        self.game
            .set_volume(decibels(volumes.master), Tween::default());
        self.music_group.set_volume(volumes.music);
        self.effects.set_volume(volumes.effects);
        self.ui.set_volume(volumes.ui);
    }
}
