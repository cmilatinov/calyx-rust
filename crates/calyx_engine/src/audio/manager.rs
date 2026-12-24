use std::collections::HashSet;
use std::time::Duration;

use calyx_project::VolumeSettings;

use crate::assets::audio_clip::AudioClip;
use crate::assets::{AssetAccess, AssetId, AssetRef};

/// What to play, for [`AudioManager::play`].
///
/// Volumes are factors of the clip's own amplitude: 0 is silent and 1 leaves
/// the clip as it is. A pitch is a factor of its speed: 2 is twice as fast and
/// an octave higher.
#[derive(Clone, Debug)]
pub struct Sound {
    pub(super) clips: Vec<AssetId>,
    pub(super) volume: (f32, f32),
    pub(super) pitch: (f32, f32),
    pub(super) looped: bool,
    pub(super) max_copies: usize,
    pub(super) ui: bool,
}

impl Sound {
    /// Plays `clip` once, as it is.
    pub fn new(clip: &AssetRef<AudioClip>) -> Self {
        Self::one_of([clip])
    }

    /// Plays one of `clips`, chosen at random on each play.
    pub fn one_of<'a>(clips: impl IntoIterator<Item = &'a AssetRef<AudioClip>>) -> Self {
        Self {
            clips: clips.into_iter().map(AssetRef::id).collect(),
            volume: (1.0, 1.0),
            pitch: (1.0, 1.0),
            looped: false,
            max_copies: 8,
            ui: false,
        }
    }

    pub fn volume(self, volume: f32) -> Self {
        self.volume_between(volume, volume)
    }

    /// Each play takes a random volume from `min` to `max`.
    pub fn volume_between(self, min: f32, max: f32) -> Self {
        Self {
            volume: (min, max),
            ..self
        }
    }

    pub fn pitch(self, pitch: f32) -> Self {
        self.pitch_between(pitch, pitch)
    }

    /// Each play takes a random pitch from `min` to `max`.
    pub fn pitch_between(self, min: f32, max: f32) -> Self {
        Self {
            pitch: (min, max),
            ..self
        }
    }

    /// Repeats the clip until the sound is stopped.
    pub fn looped(self) -> Self {
        Self {
            looped: true,
            ..self
        }
    }

    /// How many plays of the same clips sound at once, 8 by default. One more
    /// ends the oldest. Looped sounds neither count nor end this way.
    pub fn max_copies(self, max_copies: usize) -> Self {
        Self { max_copies, ..self }
    }

    /// Plays in the UI volume group. Other sounds play in the Effects group.
    pub fn ui(self) -> Self {
        Self { ui: true, ..self }
    }
}

/// One play of a [`Sound`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SoundId(u64);

/// The volume of each group of sounds, as a factor: 0 is silent and 1 leaves
/// the group as it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volumes {
    /// Everything, on top of its group's volume.
    pub master: f32,
    pub music: f32,
    pub effects: f32,
    pub ui: f32,
}

impl Default for Volumes {
    fn default() -> Self {
        VolumeSettings::default().into()
    }
}

impl From<VolumeSettings> for Volumes {
    fn from(settings: VolumeSettings) -> Self {
        let factor = |percent: u8| f32::from(percent) / 100.0;
        Self {
            master: factor(settings.master),
            music: factor(settings.music),
            effects: factor(settings.effects),
            ui: factor(settings.ui),
        }
    }
}

/// Plays sounds and music for game code.
///
/// It only queues what game code asks for. The host's
/// [`AudioOutput`](super::AudioOutput) carries it out at the end of the frame,
/// so no code of a project's assembly runs or stays in the audio backend.
#[derive(Debug, Default)]
pub struct AudioManager {
    /// The volumes that sounds play at, also those that play already. They
    /// start as the project's.
    pub volumes: Volumes,
    next_id: u64,
    pub(super) requests: Vec<Request>,
    pub(super) playing: HashSet<SoundId>,
    pub(super) music: Option<AssetId>,
}

#[derive(Debug)]
pub(super) enum Request {
    Play(SoundId, Sound),
    SetVolume(SoundId, f32),
    SetPitch(SoundId, f32),
    Stop(SoundId),
    PlayMusic(AssetId, Duration),
    StopMusic(Duration),
}

impl AudioManager {
    /// Starts `sound`. It ends with the scene that plays, if not before.
    pub fn play(&mut self, sound: Sound) -> SoundId {
        let id = SoundId(self.next_id);
        self.next_id += 1;
        self.playing.insert(id);
        self.requests.push(Request::Play(id, sound));
        id
    }

    /// Whether `sound` has neither ended nor been stopped. A paused sound is
    /// still playing.
    pub fn is_playing(&self, sound: SoundId) -> bool {
        self.playing.contains(&sound)
    }

    /// Changes the volume of `sound`, if it is still playing.
    pub fn set_volume(&mut self, sound: SoundId, volume: f32) {
        self.requests.push(Request::SetVolume(sound, volume));
    }

    /// Changes the pitch of `sound`, if it is still playing.
    pub fn set_pitch(&mut self, sound: SoundId, pitch: f32) {
        self.requests.push(Request::SetPitch(sound, pitch));
    }

    /// Ends `sound`, if it is still playing.
    pub fn stop(&mut self, sound: SoundId) {
        self.playing.remove(&sound);
        self.requests.push(Request::Stop(sound));
    }

    /// Loops `clip` as the game's music, which goes on when another scene
    /// plays. It fades in over `fade_seconds` while the music that plays fades
    /// out. Does nothing when `clip` is the music already.
    pub fn play_music(&mut self, clip: &AssetRef<AudioClip>, fade_seconds: f32) {
        if self.music == Some(clip.id()) {
            return;
        }
        self.music = Some(clip.id());
        let request = Request::PlayMusic(clip.id(), fade_duration(fade_seconds));
        self.requests.push(request);
    }

    /// Fades the music out over `fade_seconds`.
    pub fn stop_music(&mut self, fade_seconds: f32) {
        if self.music.take().is_some() {
            let request = Request::StopMusic(fade_duration(fade_seconds));
            self.requests.push(request);
        }
    }

    /// The clip that plays as music, or that will once it has loaded.
    pub fn music(&self) -> Option<AssetId> {
        self.music
    }
}

/// A negative or invalid fade is none.
fn fade_duration(seconds: f32) -> Duration {
    Duration::try_from_secs_f32(seconds).unwrap_or_default()
}
