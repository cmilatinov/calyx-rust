use std::fmt::Display;
use std::thread::JoinHandle;
use std::time::Duration;

use kira::backend::cpal::Error;
use kira::track::TrackHandle;
use nalgebra_glm::Vec3;

#[cfg(test)]
use super::device::Device;
use super::device::{audio_devices, AudioDevice, DeviceKind};
use super::hearing::{Heard, Hearing, Place};
use super::live::PlayingLive;
use super::manager::{AudioManager, Request, Sound, SoundGroup, SoundId, Volumes};
use super::mixer::Mixer;
use super::playback::{Playback, Start};
use super::sources::Sources;
use crate::assets::audio_clip::AudioClip;
use crate::assets::{AssetId, BackgroundLoad};
use crate::logging::warn_once;
use crate::registries::Registries;
use crate::scene::{Scene, SceneId};

/// How often it looks whether the chosen device went away or is back, in seconds.
const LOOK_TIME: f32 = 3.0;

/// How long nothing may sound before it opens the default device anew, in seconds.
const STALL_TIME: f32 = 1.0;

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
    mixer: Mixer,
    /// `None` on a host that opens no device.
    choice: Option<DeviceChoice>,
    /// Silences the game, and not a preview. The sounds still go on.
    pub muted: bool,
    preview: Option<Preview>,
    scene: Option<SceneId>,
    hearing: Hearing,
    sources: Sources,
    sounds: Vec<PlayingSound>,
    live: Vec<PlayingLive>,
    music: Option<(AssetId, Playback)>,
    /// The music to change to once its clip has loaded, and over how long.
    next_music: Option<(AssetId, Duration)>,
    started: Vec<StartedSound>,
    /// Loads clips before the frame goes on, so a headless game plays them on
    /// the same frame every time.
    wait_for_clips: bool,
}

/// Follows the device that game code chooses. The system can take longer than a frame to
/// open one or to list them, so threads do that.
struct DeviceChoice {
    /// The [`AudioManager::device`] that it opened or tried to.
    device: Option<String>,
    /// The one that plays, or `None` while the system's default one does. It is not
    /// [`Self::device`] while that one is not there.
    playing: Option<String>,
    /// The seconds until it looks again.
    wait: f32,
    /// The seconds since the system last took sound from the mixer.
    stalled: f32,
    opening: Option<JoinHandle<Opened>>,
    listing: Option<JoinHandle<Option<Vec<AudioDevice>>>>,
    open: fn(Option<String>) -> Result<Mixer, Error>,
    list: fn() -> Option<Vec<AudioDevice>>,
}

/// The device that a thread tried to open, and its mixer.
type Opened = (Option<String>, Result<Mixer, Error>);

impl DeviceChoice {
    fn new() -> Self {
        Self {
            device: None,
            playing: None,
            wait: 0.0,
            stalled: 0.0,
            opening: None,
            listing: None,
            open: |device| Mixer::open(DeviceKind::System(device)),
            list: audio_devices,
        }
    }

    /// Follows what `audio` asks for. `was_lost` is whether the device that plays went
    /// away. Returns the mixer of another device once it is open.
    fn follow(&mut self, audio: &mut AudioManager, was_lost: bool, seconds: f32) -> Option<Mixer> {
        self.wait -= seconds;
        if let Some(devices) = take_finished(&mut self.listing).flatten() {
            self.check(&devices);
            audio.devices = devices;
        }
        // PulseAudio moves what plays to another device without telling. Elsewhere the
        // device reports that it is lost.
        let plays_chosen = self.playing.is_some() && self.playing == self.device;
        let watches =
            cfg!(target_os = "linux") && plays_chosen && self.opening.is_none() && self.wait <= 0.0;
        if watches {
            self.wait = LOOK_TIME;
        }
        if (std::mem::take(&mut audio.looks_for_devices) || watches) && self.listing.is_none() {
            self.listing = Some(std::thread::spawn(self.list));
        }
        if was_lost {
            self.go_on_by_default();
        }
        let mut mixer = None;
        let mut is_missing = false;
        match take_finished(&mut self.opening) {
            Some((device, Ok(opened))) => {
                self.playing = device;
                mixer = Some(opened);
            }
            Some((device, Err(error))) => {
                is_missing = device.is_some();
                self.wait = LOOK_TIME;
                let device = device.as_deref().unwrap_or("by default");
                warn_once(format!("audio device {device}"), || {
                    format!("The audio device {device} does not open: {error}")
                });
            }
            None => {}
        }
        if self.opening.is_none() {
            let is_another = audio.device != self.device;
            self.device.clone_from(&audio.device);
            if is_another || (self.playing != self.device && self.wait <= 0.0) {
                self.start_opening(self.device.clone());
            } else if is_missing && self.playing.is_some() {
                // The one chosen before still plays.
                self.start_opening(None);
            }
        }
        mixer
    }

    /// Opens the default device anew once the system takes no more sound. Kira follows
    /// the default device by itself, but gives up for good when there is none for a
    /// moment, as while a headset connects. `was_heard` is whether sound went out since
    /// the last frame.
    fn revive(&mut self, was_heard: bool, seconds: f32) {
        if self.opening.is_some() {
            return;
        }
        // A long frame is no silence.
        self.stalled += seconds.min(0.1);
        if was_heard {
            self.stalled = 0.0;
        }
        if self.stalled > STALL_TIME {
            log::info!("The audio device went silent, so the default one opens again");
            self.playing = None;
            self.start_opening(None);
        }
    }

    fn start_opening(&mut self, device: Option<String>) {
        let open = self.open;
        self.wait = LOOK_TIME;
        // What it opens gets that long to start playing.
        self.stalled = STALL_TIME - LOOK_TIME;
        self.opening = Some(std::thread::spawn(move || (device.clone(), open(device))));
    }

    /// Notices that the device it plays through is not among the `devices` there are.
    fn check(&mut self, devices: &[AudioDevice]) {
        let is_there = |id: &String| devices.iter().any(|device| device.id == *id);
        if self.opening.is_none() && !self.playing.iter().all(is_there) {
            self.go_on_by_default();
        }
    }

    /// Notices that the system or Kira moved what plays to the default device.
    fn go_on_by_default(&mut self) {
        self.playing = None;
        self.wait = LOOK_TIME;
    }
}

/// What `work` returned, once it is done. Nothing if it panicked.
fn take_finished<T>(work: &mut Option<JoinHandle<T>>) -> Option<T> {
    let work = work.take_if(|work| work.is_finished())?;
    work.join().ok()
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
    /// Plays through the system's default audio device until game code chooses
    /// [another](AudioManager::device). Without one it logs a warning and is
    /// silent.
    pub fn open() -> Self {
        Self {
            choice: Some(DeviceChoice::new()),
            ..Self::or_silent(Self::with_device(DeviceKind::System(None)))
        }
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
        let wait_for_clips = kind == DeviceKind::Silent;
        Ok(Self {
            mixer: Mixer::open(kind)?,
            choice: None,
            muted: false,
            preview: None,
            scene: None,
            hearing: Hearing::default(),
            sources: Sources::default(),
            sounds: Vec::new(),
            live: Vec::new(),
            music: None,
            next_music: None,
            started: Vec::new(),
            wait_for_clips,
        })
    }

    /// Goes on through `mixer`. What plays cannot move there, so looped sounds and the
    /// music start over, live sounds go on with what comes next, and the others end.
    pub(super) fn change_mixer(&mut self, mixer: Mixer, audio: &mut AudioManager) {
        self.mixer = mixer;
        self.sounds.retain_mut(|sound| {
            let played = sound.playback.take().is_some();
            let ends = played && !sound.start.looped;
            if ends {
                audio.playing.remove(&sound.start.id);
            }
            !ends
        });
        self.live.iter_mut().for_each(PlayingLive::lose_mixer);
        if let Some((clip, _)) = self.music.take() {
            self.next_music.get_or_insert((clip, Duration::ZERO));
        }
        if let Some(preview) = &mut self.preview {
            preview.playback = None;
        }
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
        if let Some(choice) = &mut self.choice {
            let was_lost = self.mixer.device().was_lost();
            choice.revive(self.mixer.device().was_heard(), seconds);
            if let Some(mixer) = choice.follow(audio, was_lost, seconds) {
                self.change_mixer(mixer, audio);
            }
        }
        if audio.wants_mix {
            // Without room for it, it tries again in the next frame.
            audio.mix = self.mixer.tap.listen();
            audio.wants_mix = audio.mix.is_none();
        }
        let scene_id = scene.map(Scene::id);
        if scene_id != self.scene {
            self.scene = scene_id;
            self.end_sounds(audio);
            if scene.is_none() {
                // Also music that is still fading out.
                self.music = None;
                self.next_music = None;
                self.mixer.music_track = self.mixer.music_group.add_track();
            }
        }
        if scene.is_none() {
            audio.requests.clear();
            audio.source_requests.clear();
            audio.playing.clear();
            audio.music = None;
        }
        for group in self.mixer.groups() {
            group.sounds.set_paused(hold != AudioHold::Nothing);
        }
        let holds_music = hold == AudioHold::Everything;
        self.mixer.music_track.set_paused(holds_music);
        let master = if self.muted {
            0.0
        } else {
            audio.volumes.master
        };
        self.mixer.set_volumes(Volumes {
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
        for live in &mut self.live {
            live.play(&mut self.mixer);
        }
        self.start_loaded(audio, registries);
        self.start_next_music(audio, registries);
        self.start_preview(registries);
        self.mixer.device().advance(seconds);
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

    /// What the last update played, in stereo.
    #[cfg(test)]
    pub(crate) fn samples(&mut self) -> &[f32] {
        let Device::Silent { samples, .. } = self.mixer.device() else {
            panic!("only a silent device keeps its samples");
        };
        samples
    }

    /// The peak of the second half of the last update.
    #[cfg(test)]
    pub(crate) fn loudness(&mut self) -> f32 {
        let Device::Silent { samples, .. } = self.mixer.device() else {
            panic!("only a silent device keeps its samples");
        };
        samples[samples.len() / 2..]
            .iter()
            .fold(0.0, |peak, sample| peak.max(sample.abs()))
    }

    /// Works out how loud and from which side each sound is heard.
    fn place_sounds(&mut self, scene: &Scene) {
        self.hearing.update(scene);
        for live in &mut self.live {
            if let Some(place) = live.sound.place {
                live.set_heard(self.hearing.hear(place));
            }
        }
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
        let Device::Silent { samples, .. } = self.mixer.device() else {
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
        for live in self.live.drain(..) {
            audio.playing.remove(&live.id);
        }
        for group in self.mixer.groups() {
            group.end_sounds();
        }
        self.sources = Sources::default();
        self.hearing = Hearing::default();
    }

    fn carry_out(&mut self, request: Request, audio: &mut AudioManager) {
        match request {
            Request::Play(id, sound) => self.play(id, sound, audio),
            Request::PlayLive(id, sound) => self.live.push(PlayingLive::new(id, sound)),
            Request::Feed(id, samples) => {
                if let Some(live) = self.live_mut(id) {
                    live.feed(samples);
                }
            }
            Request::SetVolume(id, volume) => {
                if let Some(sound) = self.sound_mut(id) {
                    sound.set_volume(volume);
                } else if let Some(live) = self.live_mut(id) {
                    live.set_volume(volume);
                }
            }
            Request::SetPosition(id, position) => {
                let place = match self.sound_mut(id) {
                    Some(sound) => sound.place.as_mut(),
                    None => self.live_mut(id).and_then(|live| live.sound.place.as_mut()),
                };
                if let Some(place) = place {
                    place.position = position;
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

    fn live_mut(&mut self, id: SoundId) -> Option<&mut PlayingLive> {
        self.live.iter_mut().find(|live| live.id == id)
    }

    fn stop(&mut self, id: SoundId, audio: &mut AudioManager) {
        audio.playing.remove(&id);
        self.live.retain(|live| live.id != id);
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
            let group = self.mixer.group(sound.group);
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
                &mut self.mixer.music_track.track,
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
                &mut self.mixer.preview_track,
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

#[cfg(test)]
mod tests;
