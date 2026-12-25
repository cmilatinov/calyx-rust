use std::fmt::Display;
use std::time::Duration;

use kira::backend::cpal::Error;
use kira::track::{MainTrackBuilder, TrackBuilder, TrackHandle};
use kira::{AudioManagerSettings, Capacities, Tween};
use nalgebra_glm::Vec3;

use super::device::{Device, DeviceKind};
use super::group::{Group, SoundTrack};
use super::hearing::{Heard, Hearing, Place};
use super::manager::{AudioManager, Request, Sound, SoundGroup, SoundId, Volumes};
use super::playback::{decibels, Playback, Start};
use super::sources::Sources;
use crate::assets::audio_clip::AudioClip;
use crate::assets::{AssetId, BackgroundLoad};
use crate::logging::warn_once;
use crate::registries::Registries;
use crate::scene::{Scene, SceneId};

/// What waits in a frame instead of sounding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioHold {
    Nothing,
    /// The scene's sounds, while its assets load. The music goes on.
    Scene,
    /// Everything, while the game is paused.
    Everything,
}

/// Plays what game code asks of the [`AudioManager`]. The host of a game owns
/// it, in [`GameContext::audio`](crate::context::GameContext::audio), so the
/// audio backend only ever runs the host's code.
pub struct AudioOutput {
    mixer: kira::AudioManager<Device>,
    /// Silences the game, and not a preview. The sounds still go on.
    pub muted: bool,
    /// Holds every group and has the master volume.
    game: TrackHandle,
    effects: Group,
    ui: Group,
    music_group: Group,
    /// The game's music, which goes on when the scene changes.
    music_track: SoundTrack,
    /// The volumes the mixer has.
    volumes: Volumes,
    preview_track: TrackHandle,
    preview: Option<Preview>,
    scene: Option<SceneId>,
    hearing: Hearing,
    sources: Sources,
    sounds: Vec<PlayingSound>,
    music: Option<(AssetId, Playback)>,
    /// The music to change to once its clip has loaded, and over how long.
    next_music: Option<(AssetId, Duration)>,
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
    /// Its own volume, before distance lowers it.
    pub volume: f32,
    pub pitch: f32,
    pub looped: bool,
    /// Where it started, unless it is heard the same everywhere.
    pub position: Option<Vec3>,
}

struct PlayingSound {
    start: StartedSound,
    /// The clips it was chosen from, which copies of one sound share.
    clips: Vec<AssetId>,
    /// Whether it counts as a copy, and ends when there are too many.
    is_copy: bool,
    group: SoundGroup,
    place: Option<Place>,
    heard: Heard,
    /// `None` until the clip has loaded.
    playback: Option<Playback>,
}

/// A clip that plays by itself, apart from the game.
struct Preview {
    clip: AssetId,
    /// `None` until the clip has loaded.
    playback: Option<Playback>,
}

impl PlayingSound {
    fn set_volume(&mut self, volume: f32) {
        self.start.volume = volume;
        self.apply_volume();
    }

    fn set_pitch(&mut self, pitch: f32) {
        self.start.pitch = pitch;
        if let Some(playback) = &mut self.playback {
            playback.set_pitch(pitch);
        }
    }

    fn set_heard(&mut self, heard: Heard) {
        self.heard = heard;
        self.apply_volume();
        if let Some(playback) = &mut self.playback {
            playback.set_panning(heard.panning);
        }
    }

    fn apply_volume(&mut self) {
        if let Some(playback) = &mut self.playback {
            playback.set_volume(self.start.volume * self.heard.volume);
        }
    }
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
        let mut add_track = || {
            mixer
                .add_sub_track(TrackBuilder::new())
                .expect("a new mixer has room for two tracks")
        };
        let mut game = add_track();
        let preview_track = add_track();
        let mut music_group = Group::new(&mut game);
        Ok(Self {
            effects: Group::new(&mut game),
            ui: Group::new(&mut game),
            muted: false,
            game,
            preview_track,
            preview: None,
            music_track: music_group.add_track(),
            music_group,
            mixer,
            volumes: Volumes {
                master: 1.0,
                music: 1.0,
                effects: 1.0,
                ui: 1.0,
            },
            scene: None,
            hearing: Hearing::default(),
            sources: Sources::default(),
            sounds: Vec::new(),
            music: None,
            next_music: None,
            started: Vec::new(),
            wait_for_clips: kind == DeviceKind::Silent,
        })
    }

    /// Carries out what game code asked of `audio` in the frame that ends,
    /// `seconds` long. `scene` is the scene that plays, or `None` when none
    /// does. Its sounds end when another scene plays, and the music ends when
    /// none does. `hold` is what waits this frame.
    pub fn update(
        &mut self,
        audio: &mut AudioManager,
        registries: &Registries,
        scene: Option<&Scene>,
        hold: AudioHold,
        seconds: f32,
    ) {
        self.started.clear();
        let scene_id = scene.map(Scene::id);
        if scene_id != self.scene {
            self.scene = scene_id;
            self.end_sounds(audio);
            if scene.is_none() {
                // Also music that is still fading out.
                self.music = None;
                self.next_music = None;
                self.music_track = self.music_group.add_track();
            }
        }
        if scene.is_none() {
            audio.requests.clear();
            audio.source_requests.clear();
            audio.playing.clear();
            audio.music = None;
        }
        for group in [&mut self.effects, &mut self.ui, &mut self.music_group] {
            group.sounds.set_paused(hold != AudioHold::Nothing);
        }
        self.music_track.set_paused(hold == AudioHold::Everything);
        let master = if self.muted {
            0.0
        } else {
            audio.volumes.master
        };
        self.set_volumes(Volumes {
            master,
            ..audio.volumes
        });
        let source_sounds = scene
            .map(|scene| self.sources.update(audio, scene))
            .unwrap_or_default();
        for request in std::mem::take(&mut audio.requests) {
            self.carry_out(request, audio);
        }
        for source in source_sounds {
            if let Some(sound) = self.sound_mut(source.id) {
                if sound.playback.is_none() {
                    sound.start.position = Some(source.place.position);
                }
                sound.place = Some(source.place);
                if sound.start.volume != source.volume {
                    sound.set_volume(source.volume);
                }
                if sound.start.pitch != source.pitch {
                    sound.set_pitch(source.pitch);
                }
            }
        }
        if let Some(scene) = scene {
            self.place_sounds(scene);
        }
        self.start_loaded(audio, registries);
        self.start_next_music(audio, registries);
        self.start_preview(registries);
        self.mixer.backend_mut().advance(seconds);
        self.remove_ended(audio);
    }

    /// Plays `clip` once at its own volume, whatever the game does, or nothing.
    /// The clip that plays already goes on, and another one ends.
    pub fn set_preview(&mut self, clip: Option<AssetId>) {
        if clip == self.previewed() {
            return;
        }
        let next = clip.map(|clip| Preview {
            clip,
            playback: None,
        });
        if let Some(mut playback) =
            std::mem::replace(&mut self.preview, next).and_then(|previous| previous.playback)
        {
            playback.stop(Duration::ZERO);
        }
    }

    /// The clip of the preview, until it ends.
    pub fn previewed(&self) -> Option<AssetId> {
        self.preview.as_ref().map(|preview| preview.clip)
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

    /// Works out how loud and from which side each sound is heard.
    fn place_sounds(&mut self, scene: &Scene) {
        self.hearing.update(scene);
        for sound in &mut self.sounds {
            let Some(place) = sound.place else {
                continue;
            };
            let heard = self.hearing.hear(place);
            if heard != sound.heard {
                sound.set_heard(heard);
            }
        }
    }

    /// The peaks of the left and the right channel, as [`Self::loudness`].
    #[cfg(test)]
    pub(crate) fn loudness_of_each_ear(&mut self) -> [f32; 2] {
        let Device::Silent { samples, .. } = self.mixer.backend_mut() else {
            panic!("only a silent device keeps its samples");
        };
        let frames = samples.len() / 2;
        [0, 1].map(|channel| {
            samples[frames / 2 * 2..]
                .iter()
                .skip(channel)
                .step_by(2)
                .fold(0.0, |peak: f32, sample| peak.max(sample.abs()))
        })
    }

    fn end_sounds(&mut self, audio: &mut AudioManager) {
        for sound in self.sounds.drain(..) {
            audio.playing.remove(&sound.start.id);
        }
        for group in [&mut self.effects, &mut self.ui, &mut self.music_group] {
            group.end_sounds();
        }
        self.sources = Sources::default();
        self.hearing = Hearing::default();
    }

    fn set_volumes(&mut self, volumes: Volumes) {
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

    fn carry_out(&mut self, request: Request, audio: &mut AudioManager) {
        match request {
            Request::Play(id, sound) => self.play(id, sound, audio),
            Request::SetVolume(id, volume) => {
                if let Some(sound) = self.sound_mut(id) {
                    sound.set_volume(volume);
                }
            }
            Request::SetPitch(id, pitch) => {
                if let Some(sound) = self.sound_mut(id) {
                    sound.set_pitch(pitch);
                }
            }
            Request::Stop(id) => self.stop(id, audio),
            Request::PlayMusic(clip, fade) => {
                // The game may return to the music that plays before the one
                // it asked for in between has loaded.
                let plays = self.music.as_ref().is_some_and(|(music, _)| *music == clip);
                self.next_music = (!plays).then_some((clip, fade));
            }
            Request::StopMusic(fade) => {
                self.next_music = None;
                if let Some((_, mut music)) = self.music.take() {
                    music.stop(fade);
                }
            }
        }
    }

    fn sound_mut(&mut self, id: SoundId) -> Option<&mut PlayingSound> {
        self.sounds.iter_mut().find(|sound| sound.start.id == id)
    }

    fn stop(&mut self, id: SoundId, audio: &mut AudioManager) {
        audio.playing.remove(&id);
        if let Some(index) = self.sounds.iter().position(|sound| sound.start.id == id) {
            if let Some(mut playback) = self.sounds.remove(index).playback {
                playback.stop(Duration::ZERO);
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
        let max_copies = sound.max_copies.filter(|_| !sound.looped);
        if let Some(max_copies) = max_copies {
            let copies: Vec<_> = self
                .sounds
                .iter()
                .filter(|other| other.is_copy && other.clips == sound.clips)
                .map(|other| other.start.id)
                .collect();
            let excess = (copies.len() + 1).saturating_sub(max_copies.max(1));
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
                position: sound.place.map(|place| place.position),
            },
            clips: sound.clips,
            is_copy: max_copies.is_some(),
            group: sound.group,
            place: sound.place,
            heard: Heard::PLAIN,
            playback: None,
        });
    }

    /// Starts the sounds whose clips have loaded. One whose clip does not load
    /// ends.
    fn start_loaded(&mut self, audio: &mut AudioManager, registries: &Registries) {
        self.sounds.retain_mut(|sound| {
            if sound.playback.is_some() {
                return true;
            }
            let start = sound.start;
            let group = match sound.group {
                SoundGroup::Effects => &mut self.effects,
                SoundGroup::Music => &mut self.music_group,
                SoundGroup::Ui => &mut self.ui,
            };
            let playback = match load_clip(registries, start.clip, self.wait_for_clips) {
                BackgroundLoad::Loading => return true,
                BackgroundLoad::Loaded(clip) => start_clip(
                    &clip.read(),
                    start.clip,
                    &mut group.sounds.track,
                    Start {
                        volume: start.volume * sound.heard.volume,
                        panning: sound.heard.panning,
                        pitch: start.pitch,
                        looped: start.looped,
                        fade_in: Duration::ZERO,
                    },
                ),
                BackgroundLoad::Failed(error) => {
                    warn_unplayable(start.clip, error);
                    None
                }
            };
            if playback.is_some() {
                self.started.push(start);
            } else {
                audio.playing.remove(&start.id);
            }
            sound.playback = playback;
            sound.playback.is_some()
        });
    }

    /// Crossfades to the next music once its clip has loaded.
    fn start_next_music(&mut self, audio: &mut AudioManager, registries: &Registries) {
        let Some((id, fade)) = self.next_music else {
            return;
        };
        let next = match load_clip(registries, id, self.wait_for_clips) {
            BackgroundLoad::Loading => return,
            BackgroundLoad::Loaded(clip) => start_clip(
                &clip.read(),
                id,
                &mut self.music_track.track,
                Start {
                    volume: 1.0,
                    panning: 0.0,
                    pitch: 1.0,
                    looped: true,
                    fade_in: fade,
                },
            ),
            BackgroundLoad::Failed(error) => {
                warn_unplayable(id, error);
                None
            }
        };
        self.next_music = None;
        if next.is_none() {
            audio.music = None;
        }
        let next = next.map(|playback| (id, playback));
        if let Some((_, mut previous)) = std::mem::replace(&mut self.music, next) {
            previous.stop(fade);
        }
    }

    /// Starts the preview once its clip has loaded.
    fn start_preview(&mut self, registries: &Registries) {
        let Some(preview) = &mut self.preview else {
            return;
        };
        if preview.playback.is_some() {
            return;
        }
        preview.playback = match load_clip(registries, preview.clip, self.wait_for_clips) {
            BackgroundLoad::Loading => return,
            BackgroundLoad::Loaded(clip) => start_clip(
                &clip.read(),
                preview.clip,
                &mut self.preview_track,
                Start {
                    volume: 1.0,
                    panning: 0.0,
                    pitch: 1.0,
                    looped: false,
                    fade_in: Duration::ZERO,
                },
            ),
            BackgroundLoad::Failed(error) => {
                warn_unplayable(preview.clip, error);
                None
            }
        };
        if preview.playback.is_none() {
            self.preview = None;
        }
    }

    /// Forgets the sounds that ended.
    fn remove_ended(&mut self, audio: &mut AudioManager) {
        self.sounds.retain_mut(|sound| {
            let clip = sound.start.clip;
            let ended = sound
                .playback
                .as_mut()
                .is_some_and(|playback| has_ended(playback, clip));
            if ended {
                audio.playing.remove(&sound.start.id);
            }
            !ended
        });
        let preview_ended = self.preview.as_mut().is_some_and(|preview| {
            let playback = preview.playback.as_mut();
            playback.is_some_and(|playback| has_ended(playback, preview.clip))
        });
        if preview_ended {
            self.preview = None;
        }
        // Music loops, so it ends by itself only when its file is broken.
        if let Some((clip, music)) = &mut self.music {
            if has_ended(music, *clip) {
                if audio.music == Some(*clip) {
                    audio.music = None;
                }
                self.music = None;
            }
        }
    }
}

fn load_clip(registries: &Registries, clip: AssetId, wait: bool) -> BackgroundLoad<AudioClip> {
    let assets = registries.assets();
    if !wait {
        return assets.load_by_id_in_background(clip);
    }
    match assets.load_by_id(clip) {
        Ok(clip) => BackgroundLoad::Loaded(clip),
        Err(error) => BackgroundLoad::Failed(error),
    }
}

fn start_clip(
    clip: &AudioClip,
    id: AssetId,
    track: &mut TrackHandle,
    start: Start,
) -> Option<Playback> {
    Playback::start(clip, track, start)
        .map_err(|error| warn_unplayable(id, error))
        .ok()
}

fn has_ended(playback: &mut Playback, clip: AssetId) -> bool {
    if let Some(error) = playback.take_error() {
        warn_unplayable(clip, error);
    }
    playback.has_ended()
}

fn warn_unplayable(clip: AssetId, error: impl Display) {
    warn_once(format!("audio: clip {clip}"), || {
        format!("Cannot play audio clip {clip}: {error}")
    });
}

fn random_between((min, max): (f32, f32)) -> f32 {
    min + (max - min) * rand::random::<f32>()
}
