use kira::backend::cpal::Error;
use kira::sound::static_sound::StaticSoundHandle;
use kira::sound::PlaybackState;
use kira::track::{MainTrackBuilder, TrackBuilder, TrackHandle};
use kira::{AudioManagerSettings, Capacities, Decibels, PlaybackRate, Tween};

use super::device::{Device, DeviceKind};
use super::manager::{AudioManager, Request, Sound, SoundId};
use crate::assets::audio_clip::AudioClip;
use crate::assets::{AssetId, BackgroundLoad};
use crate::logging::warn_once;
use crate::registries::Registries;
use crate::scene::SceneId;

/// Plays what game code asks of the [`AudioManager`]. The host of a game owns
/// it, in [`GameContext::audio`](crate::context::GameContext::audio), so the
/// audio backend only ever runs the host's code.
pub struct AudioOutput {
    mixer: kira::AudioManager<Device>,
    /// Holds every sound of the scene, so they pause and end together.
    scene_track: TrackHandle,
    scene: Option<SceneId>,
    paused: bool,
    sounds: Vec<PlayingSound>,
    started: Vec<StartedSound>,
    /// Loads clips before the frame goes on, so a headless game plays them on
    /// the same frame every time.
    wait_for_clips: bool,
}

/// A sound that started in the last [`AudioOutput::update`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StartedSound {
    pub id: SoundId,
    pub clip: AssetId,
    pub volume: f32,
    pub pitch: f32,
    pub looped: bool,
}

struct PlayingSound {
    start: StartedSound,
    /// The clips it was chosen from, which copies of one sound share.
    clips: Vec<AssetId>,
    /// `None` until the clip has loaded.
    handle: Option<StaticSoundHandle>,
}

impl AudioOutput {
    /// Plays through the system's audio device. Without one it logs a warning
    /// and is silent.
    pub fn open() -> Self {
        Self::or_silent(Self::with_device(DeviceKind::System))
    }

    pub(super) fn or_silent(opened: Result<Self, Error>) -> Self {
        opened.unwrap_or_else(|error| {
            log::warn!("The game has no sound, since no audio device opened: {error}");
            Self {
                wait_for_clips: false,
                ..Self::silent()
            }
        })
    }

    /// Opens no audio device. Sounds still start and end as they would on one.
    pub fn silent() -> Self {
        Self::with_device(DeviceKind::Silent).expect("a silent device always opens")
    }

    fn with_device(kind: DeviceKind) -> Result<Self, Error> {
        let mut mixer = kira::AudioManager::new(AudioManagerSettings {
            capacities: Capacities::default(),
            main_track_builder: MainTrackBuilder::default(),
            internal_buffer_size: 128,
            backend_settings: kind,
        })?;
        let scene_track = new_track(&mut mixer);
        Ok(Self {
            mixer,
            scene_track,
            scene: None,
            paused: false,
            sounds: Vec::new(),
            started: Vec::new(),
            wait_for_clips: kind == DeviceKind::Silent,
        })
    }

    /// Carries out what game code asked of `audio` in the frame that ends,
    /// `seconds` long. `scene` is the scene that plays, or `None` when none
    /// does. The sounds of a scene pause while it is `paused` and end when
    /// another plays.
    pub fn update(
        &mut self,
        audio: &mut AudioManager,
        registries: &Registries,
        scene: Option<SceneId>,
        paused: bool,
        seconds: f32,
    ) {
        self.started.clear();
        if scene != self.scene {
            self.scene = scene;
            self.end_all(audio);
        }
        if scene.is_none() {
            audio.requests.clear();
            audio.playing.clear();
        }
        if paused != self.paused {
            self.paused = paused;
            if paused {
                self.scene_track.pause(Tween::default());
            } else {
                self.scene_track.resume(Tween::default());
            }
        }
        for request in std::mem::take(&mut audio.requests) {
            self.carry_out(request, audio);
        }
        self.start_loaded(audio, registries);
        self.mixer.backend_mut().advance(seconds);
        self.sounds.retain(|sound| {
            let ended = sound
                .handle
                .as_ref()
                .is_some_and(|handle| handle.state() == PlaybackState::Stopped);
            if ended {
                audio.playing.remove(&sound.start.id);
            }
            !ended
        });
    }

    /// The sounds the last [`Self::update`] started, in the order game code
    /// played them.
    pub fn started(&self) -> &[StartedSound] {
        &self.started
    }

    /// The peak of the second half of the last update.
    #[cfg(test)]
    pub(crate) fn loudness(&mut self) -> f32 {
        let Device::Silent { samples, .. } = self.mixer.backend_mut() else {
            panic!("only a silent device keeps its samples");
        };
        samples[samples.len() / 2..]
            .iter()
            .fold(0.0, |peak, sample| peak.max(sample.abs()))
    }

    /// Ends every sound at once. A new track replaces the old one, since a
    /// paused track would keep its sounds until it resumes.
    fn end_all(&mut self, audio: &mut AudioManager) {
        for sound in self.sounds.drain(..) {
            audio.playing.remove(&sound.start.id);
        }
        self.scene_track = new_track(&mut self.mixer);
        self.paused = false;
    }

    fn carry_out(&mut self, request: Request, audio: &mut AudioManager) {
        match request {
            Request::Play(id, sound) => self.play(id, sound, audio),
            Request::SetVolume(id, volume) => {
                if let Some(sound) = self.sound_mut(id) {
                    sound.start.volume = volume;
                    if let Some(handle) = &mut sound.handle {
                        handle.set_volume(decibels(volume), Tween::default());
                    }
                }
            }
            Request::SetPitch(id, pitch) => {
                if let Some(sound) = self.sound_mut(id) {
                    sound.start.pitch = pitch;
                    if let Some(handle) = &mut sound.handle {
                        handle.set_playback_rate(playback_rate(pitch), Tween::default());
                    }
                }
            }
            Request::Stop(id) => self.stop(id, audio),
        }
    }

    fn sound_mut(&mut self, id: SoundId) -> Option<&mut PlayingSound> {
        self.sounds.iter_mut().find(|sound| sound.start.id == id)
    }

    fn stop(&mut self, id: SoundId, audio: &mut AudioManager) {
        audio.playing.remove(&id);
        if let Some(index) = self.sounds.iter().position(|sound| sound.start.id == id) {
            if let Some(mut handle) = self.sounds.remove(index).handle {
                handle.stop(Tween::default());
            }
        }
    }

    /// Chooses the clip, volume and pitch of this play. It happens here and
    /// not in [`AudioManager::play`] because the random generator is a
    /// thread-local that a project's assembly must not start.
    fn play(&mut self, id: SoundId, sound: Sound, audio: &mut AudioManager) {
        let Some(&clip) = sound
            .clips
            .get(rand::random_range(0..sound.clips.len().max(1)))
        else {
            audio.playing.remove(&id);
            return;
        };
        if !sound.looped {
            let copies: Vec<_> = self
                .sounds
                .iter()
                .filter(|other| !other.start.looped && other.clips == sound.clips)
                .map(|other| other.start.id)
                .collect();
            let excess = (copies.len() + 1).saturating_sub(sound.max_copies.max(1));
            for &oldest in &copies[..excess] {
                self.stop(oldest, audio);
            }
        }
        self.sounds.push(PlayingSound {
            start: StartedSound {
                id,
                clip,
                volume: random_between(sound.volume),
                pitch: random_between(sound.pitch),
                looped: sound.looped,
            },
            clips: sound.clips,
            handle: None,
        });
    }

    /// Starts the sounds whose clips have loaded. One whose clip does not load
    /// ends.
    fn start_loaded(&mut self, audio: &mut AudioManager, registries: &Registries) {
        let assets = registries.assets();
        self.sounds.retain_mut(|sound| {
            if sound.handle.is_some() {
                return true;
            }
            let start = sound.start;
            let clip = if self.wait_for_clips {
                match assets.load_by_id::<AudioClip>(start.clip) {
                    Ok(clip) => BackgroundLoad::Loaded(clip),
                    Err(error) => BackgroundLoad::Failed(error),
                }
            } else {
                assets.load_by_id_in_background::<AudioClip>(start.clip)
            };
            match clip {
                BackgroundLoad::Loading => return true,
                BackgroundLoad::Loaded(clip) => {
                    let mut data = clip
                        .read()
                        .sound()
                        .volume(decibels(start.volume))
                        .playback_rate(playback_rate(start.pitch));
                    if start.looped {
                        data = data.loop_region(..);
                    }
                    match self.scene_track.play(data) {
                        Ok(handle) => {
                            sound.handle = Some(handle);
                            self.started.push(start);
                            return true;
                        }
                        Err(error) => warn_once("audio: sound limit", || {
                            format!("A sound did not play, since too many play at once: {error}")
                        }),
                    }
                }
                BackgroundLoad::Failed(error) => {
                    warn_once(format!("audio: clip {}", start.clip), || {
                        format!("Cannot play audio clip {}: {error}", start.clip)
                    });
                }
            }
            audio.playing.remove(&start.id);
            false
        });
    }
}

fn new_track(mixer: &mut kira::AudioManager<Device>) -> TrackHandle {
    mixer
        .add_sub_track(TrackBuilder::new())
        .expect("the mixer has room for the scene's track")
}

fn random_between((min, max): (f32, f32)) -> f32 {
    min + (max - min) * rand::random::<f32>()
}

fn decibels(volume: f32) -> Decibels {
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
