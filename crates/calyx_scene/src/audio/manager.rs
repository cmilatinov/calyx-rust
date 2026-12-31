use std::collections::HashSet;
use std::time::Duration;

use calyx_project::VolumeSettings;
use nalgebra_glm::Vec3;
use serde::{Deserialize, Serialize};

use crate::assets::audio_clip::AudioClip;
use crate::assets::{AssetAccess, AssetId, AssetRef};
use crate::reflect::Reflect;
use crate::scene::GameObject;
use crate::utils::TypeUuid;

use super::device::AudioDevice;
use super::hearing::Place;
use super::live::LiveSound;
use super::mix::MixListener;

/// The volume group of a [`Sound`]; see [`Volumes`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "3f9d1a52-7e0c-4b0b-8f0e-6a2f6f0d5b83"]
pub enum SoundGroup {
    /// The sounds of the game's world.
    #[default]
    Effects,
    /// Music that a scene plays as a sound, such as a radio. It ends with the
    /// scene, unlike [`AudioManager::play_music`].
    Music,
    Ui,
}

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
    /// `None` for the sound of an audio source, which belongs to its object and
    /// neither counts as a copy nor ends as one.
    pub(super) max_copies: Option<usize>,
    pub(super) group: SoundGroup,
    pub(super) place: Option<Place>,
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
            max_copies: Some(8),
            group: SoundGroup::Effects,
            place: None,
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
    /// ends the oldest. Looped sounds and those of
    /// audio sources neither count nor end this way.
    pub fn max_copies(self, max_copies: usize) -> Self {
        Self {
            max_copies: Some(max_copies),
            ..self
        }
    }

    /// The volume group it plays in, Effects by default.
    pub fn group(self, group: SoundGroup) -> Self {
        Self { group, ..self }
    }

    /// Plays from `position`, so it is heard from there. Up to
    /// `loudest_distance` from the listener it has its full volume, and from
    /// `silent_distance` on it is silent.
    pub fn at(self, position: Vec3, loudest_distance: f32, silent_distance: f32) -> Self {
        Self {
            place: Some(Place {
                position,
                loudest_distance,
                silent_distance,
            }),
            ..self
        }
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
    /// The [id](AudioDevice::id) of the device to play through. `None` is the system's
    /// default one, which also plays while the system does not have the device. When this
    /// changes, looped sounds and the music start over, and the others end.
    pub device: Option<String>,
    pub(super) devices: Vec<AudioDevice>,
    pub(super) looks_for_devices: bool,
    pub(super) wants_mix: bool,
    pub(super) mix: Option<MixListener>,
    next_id: u64,
    pub(super) requests: Vec<Request>,
    /// The audio sources to play, or to stop.
    pub(super) source_requests: Vec<(GameObject, bool)>,
    pub(super) playing: HashSet<SoundId>,
    pub(super) music: Option<AssetId>,
}

#[derive(Debug)]
pub(super) enum Request {
    Play(SoundId, Sound),
    PlayLive(SoundId, LiveSound),
    Feed(SoundId, Vec<f32>),
    SetVolume(SoundId, f32),
    SetPitch(SoundId, f32),
    SetPosition(SoundId, Vec3),
    Stop(SoundId),
    PlayMusic(AssetId, Duration),
    StopMusic(Duration),
}

impl AudioManager {
    /// Starts `sound`. It ends with the scene that plays, if not before.
    pub fn play(&mut self, sound: Sound) -> SoundId {
        let id = self.begin();
        self.requests.push(Request::Play(id, sound));
        id
    }

    /// Starts `sound`, which plays what the game [feeds](Self::feed) it. It is silent
    /// without samples, and ends when it is stopped or with the scene that plays.
    pub fn play_live(&mut self, sound: LiveSound) -> SoundId {
        let id = self.begin();
        self.requests.push(Request::PlayLive(id, sound));
        id
    }

    /// Appends `samples` to a [live](Self::play_live) sound, if it is still playing. Those
    /// that would come far too late are left out.
    pub fn feed(&mut self, sound: SoundId, samples: Vec<f32>) {
        if self.is_playing(sound) {
            self.requests.push(Request::Feed(sound, samples));
        }
    }

    fn begin(&mut self) -> SoundId {
        let id = SoundId(self.next_id);
        self.next_id += 1;
        self.playing.insert(id);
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

    /// Changes the pitch of `sound`, if it is still playing. A live sound keeps its own.
    pub fn set_pitch(&mut self, sound: SoundId, pitch: f32) {
        self.requests.push(Request::SetPitch(sound, pitch));
    }

    /// Moves `sound`, if it is still playing and plays from a position.
    pub fn set_position(&mut self, sound: SoundId, position: Vec3) {
        self.requests.push(Request::SetPosition(sound, position));
    }

    /// Ends `sound`, if it is still playing.
    pub fn stop(&mut self, sound: SoundId) {
        self.playing.remove(&sound);
        self.requests.push(Request::Stop(sound));
    }

    /// Plays the enabled [`ComponentAudioSource`](crate::component::ComponentAudioSource)
    /// of `object` from the beginning.
    pub fn play_source(&mut self, object: GameObject) {
        self.source_requests.push((object, true));
    }

    /// Stops the sound of `object`'s audio source.
    pub fn stop_source(&mut self, object: GameObject) {
        self.source_requests.push((object, false));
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

    /// The devices there were to play through when the game last
    /// [looked for them](Self::look_for_devices). None on a silent host.
    pub fn devices(&self) -> &[AudioDevice] {
        &self.devices
    }

    /// Asks the system for its [devices](Self::devices), which takes some frames. A game
    /// does this every few seconds while it lets the player choose one.
    pub fn look_for_devices(&mut self) {
        self.looks_for_devices = true;
    }

    /// Asks for a [`MixListener`], which hears all that the game plays from the next frame
    /// on. The last one gets nothing more.
    pub fn listen_to_mix(&mut self) {
        self.wants_mix = true;
    }

    /// The listener, once after each time that the game [asked](Self::listen_to_mix) for one.
    pub fn take_mix(&mut self) -> Option<MixListener> {
        self.mix.take()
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
