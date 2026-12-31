use std::path::PathBuf;
use std::time::{Duration, Instant};

use kira::backend::cpal::Error;

use super::device::{DeviceKind, SILENT_SAMPLE_RATE};
use super::mixer::Mixer;
use super::*;
use crate::assets::audio_clip::{AudioClip, ClipData};
use crate::assets::{AssetAccess, AssetRef};
use crate::component::{ComponentAudioListener, ComponentAudioSource, ComponentCamera};
use crate::math::Transform;
use crate::registries::Registries;
use crate::scene::{GameObject, Scene};
use crate::test_support::test_registries_with_assets;

/// A quarter second of a tone with an amplitude of 0.5.
const TONE: &[u8] = include_bytes!("../assets/audio_clip/fixtures/mono.wav");
/// The same length in stereo, with both channels at 0.5.
const OTHER_TONE: &[u8] = include_bytes!("../assets/audio_clip/fixtures/stereo.flac");
const FRAME: f32 = 0.05;

/// A WAV file of 12 seconds, long enough to be decoded as it plays, that holds
/// `level` throughout.
fn song(level: f32) -> Vec<u8> {
    const RATE: u32 = 8000;
    let samples = RATE * 12;
    let mut file = Vec::new();
    file.extend(b"RIFF");
    file.extend((36 + samples * 2).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    file.extend(1u16.to_le_bytes());
    file.extend(1u16.to_le_bytes());
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 2).to_le_bytes());
    file.extend(2u16.to_le_bytes());
    file.extend(16u16.to_le_bytes());
    file.extend(b"data");
    file.extend((samples * 2).to_le_bytes());
    let sample = ((level * f32::from(i16::MAX)) as i16).to_le_bytes();
    file.extend(sample.repeat(samples as usize));
    file
}

/// A game without an audio device, whose project holds three clips.
struct Game {
    root: PathBuf,
    registries: Registries,
    audio: AudioManager,
    output: AudioOutput,
    scene: Option<Scene>,
    hold: AudioHold,
}

impl Game {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("calyx-sound-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("tone.wav"), TONE).unwrap();
        std::fs::write(root.join("other.flac"), OTHER_TONE).unwrap();
        std::fs::write(root.join("song.wav"), song(0.25)).unwrap();
        let registries = test_registries_with_assets(vec![root.clone()]);
        Self {
            root,
            audio: AudioManager::default(),
            output: AudioOutput::silent(),
            scene: Some(new_scene(&registries)),
            registries,
            hold: AudioHold::Nothing,
        }
    }

    fn clip(&self, name: &str) -> AssetRef<AudioClip> {
        AssetRef::from_id(self.registries.assets().asset_id(name).unwrap())
    }

    fn tone(&self) -> Sound {
        Sound::new(&self.clip("tone"))
    }

    /// Ends a frame and returns how loud its last half was, past the short
    /// fades with which sounds change.
    fn frame(&mut self) -> f32 {
        self.output.update(
            &mut self.audio,
            &self.registries,
            self.scene.as_ref(),
            self.hold,
            FRAME,
        );
        self.output.loudness()
    }

    /// Ends a frame and returns how loud it was on the left and on the right.
    fn ears(&mut self) -> [f32; 2] {
        // Changes take a short fade, which a second frame leaves behind.
        self.frame();
        self.frame();
        self.output.loudness_of_each_ear()
    }

    fn scene(&mut self) -> &mut Scene {
        self.scene.as_mut().unwrap()
    }

    fn object_at(&mut self, x: f32, y: f32, z: f32) -> GameObject {
        let object = self.scene().create(None, None);
        self.move_to(object, x, y, z);
        object
    }

    fn move_to(&mut self, object: GameObject, x: f32, y: f32, z: f32) {
        self.scene()
            .set_world_transform(object, Transform::from_xyz(x, y, z));
        self.scene().prepare();
    }

    fn camera_at(&mut self, x: f32, y: f32, z: f32) -> GameObject {
        let camera = self.object_at(x, y, z);
        self.scene()
            .add_component(camera, ComponentCamera::default());
        camera
    }

    /// A looping tone, at full volume up to 10 away and silent from 20 on.
    fn source_at(&mut self, x: f32, y: f32, z: f32) -> GameObject {
        let source = ComponentAudioSource {
            clip: self.clip("tone"),
            looped: true,
            loudest_distance: 10.0,
            silent_distance: 20.0,
            ..Default::default()
        };
        let object = self.object_at(x, y, z);
        self.scene().add_component(object, source);
        object
    }

    fn change_source(
        &mut self,
        object: GameObject,
        change: impl FnOnce(&mut ComponentAudioSource),
    ) {
        self.scene().write_component(object, change).unwrap();
    }

    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.frame();
        }
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn new_scene(registries: &Registries) -> Scene {
    Scene::new(registries.clone())
}

fn assert_near(value: f32, expected: f32) {
    assert!((value - expected).abs() < 0.03, "{value} is not {expected}");
}

#[test]
fn a_sound_plays_once_and_a_looped_one_until_it_is_stopped() {
    let mut game = Game::new();
    let once = game.audio.play(game.tone());
    assert_near(game.frame(), 0.5);
    assert!(game.audio.is_playing(once));
    game.frames(6);
    assert!(!game.audio.is_playing(once));
    assert_eq!(game.frame(), 0.0);

    let looped = game.audio.play(game.tone().looped());
    game.frames(20);
    assert!(game.audio.is_playing(looped));
    assert_near(game.frame(), 0.5);
    game.audio.stop(looped);
    assert!(!game.audio.is_playing(looped));
    game.frame();
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn volume_and_pitch_apply_at_the_start_and_change_while_it_plays() {
    let mut game = Game::new();
    let sound = game.audio.play(game.tone().looped().volume(0.5));
    assert_near(game.frame(), 0.25);
    game.audio.set_volume(sound, 1.5);
    game.frame();
    assert_near(game.frame(), 0.75);
    game.audio.set_volume(sound, 0.0);
    game.frame();
    assert_eq!(game.frame(), 0.0);

    // A quarter second at half the speed lasts half a second.
    let slow = game.audio.play(game.tone().pitch(0.5));
    game.frames(8);
    assert!(game.audio.is_playing(slow));
    game.audio.set_pitch(slow, 4.0);
    game.frames(2);
    assert!(!game.audio.is_playing(slow));
}

#[test]
fn a_change_in_the_frame_a_sound_starts_applies_to_it() {
    let mut game = Game::new();
    let sound = game.audio.play(game.tone());
    game.audio.set_volume(sound, 0.5);
    let stopped = game.audio.play(game.tone());
    game.audio.stop(stopped);
    assert_near(game.frame(), 0.25);
    assert_eq!(game.output.started().len(), 1);
    assert_eq!(game.output.started()[0].id, sound);
    assert_eq!(game.output.started()[0].volume, 0.5);
    game.frame();
    assert!(game.output.started().is_empty());
}

#[test]
fn plays_vary_in_clip_volume_and_pitch_within_their_ranges() {
    let mut game = Game::new();
    let clips = [game.clip("tone"), game.clip("other")];
    let sound = Sound::one_of(&clips)
        .volume_between(0.01, 0.02)
        .pitch_between(0.9, 1.1)
        .max_copies(64);
    for _ in 0..64 {
        game.audio.play(sound.clone());
    }
    game.frame();
    let started = game.output.started();
    assert_eq!(started.len(), 64);
    for clip in &clips {
        assert!(started.iter().any(|start| start.clip == clip.id()));
    }
    assert!(started.iter().all(|s| (0.01..=0.02).contains(&s.volume)));
    assert!(started.iter().all(|s| (0.9..=1.1).contains(&s.pitch)));
    assert!(started.iter().any(|s| s.pitch != started[0].pitch));
}

#[test]
fn a_play_over_the_copy_limit_ends_the_oldest_and_no_loop() {
    let mut game = Game::new();
    let looped = game.audio.play(game.tone().looped());
    let other = game.audio.play(Sound::new(&game.clip("other")));
    let plays: Vec<_> = (0..3)
        .map(|_| game.audio.play(game.tone().max_copies(2)))
        .collect();
    game.frame();
    let playing: Vec<_> = plays.iter().map(|&id| game.audio.is_playing(id)).collect();
    assert_eq!(playing, [false, true, true]);
    assert!(game.audio.is_playing(looped));
    assert!(game.audio.is_playing(other));
}

#[test]
fn a_pause_holds_sounds_where_they_are() {
    let mut game = Game::new();
    let sound = game.audio.play(game.tone());
    game.frames(2);
    game.hold = AudioHold::Everything;
    game.frame();
    assert_eq!(game.frame(), 0.0);
    game.frames(20);
    assert!(game.audio.is_playing(sound));
    game.hold = AudioHold::Nothing;
    game.frame();
    assert_near(game.frame(), 0.5);
    game.frames(4);
    assert!(!game.audio.is_playing(sound));
}

#[test]
fn another_scene_ends_the_sounds_even_when_paused_and_plays_its_own() {
    let mut game = Game::new();
    let sound = game.audio.play(game.tone().looped());
    game.frame();
    game.hold = AudioHold::Everything;
    game.frame();

    game.scene = Some(new_scene(&game.registries));
    game.hold = AudioHold::Nothing;
    let next = game.audio.play(game.tone().looped().volume(0.2));
    game.frame();
    assert_near(game.frame(), 0.1);
    assert!(!game.audio.is_playing(sound));
    assert!(game.audio.is_playing(next));

    game.scene = None;
    let unheard = game.audio.play(game.tone());
    assert_eq!(game.frame(), 0.0);
    assert!(!game.audio.is_playing(next));
    assert!(!game.audio.is_playing(unheard));
}

#[test]
fn a_reload_leaves_a_playing_sound_alone_and_the_next_play_uses_it() {
    let mut game = Game::new();
    let clip = game.clip("tone");
    let looped = game.audio.play(game.tone().looped());
    game.frame();

    let silence: Vec<u8> = TONE[..44]
        .iter()
        .copied()
        .chain(vec![0; TONE.len() - 44])
        .collect();
    std::fs::write(game.root.join("tone.wav"), silence).unwrap();
    game.registries
        .assets()
        .reload_by_id::<AudioClip>(clip.id())
        .unwrap();
    assert_near(game.frame(), 0.5);

    game.audio.stop(looped);
    game.audio.play(game.tone());
    game.frame();
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn a_sound_without_a_clip_that_loads_ends() {
    let mut game = Game::new();
    let missing = game.audio.play(Sound::new(&AssetRef::default()));
    let empty = game.audio.play(Sound::one_of([]));
    game.frame();
    assert!(!game.audio.is_playing(missing));
    assert!(!game.audio.is_playing(empty));
    assert!(game.output.started().is_empty());
}

#[test]
fn without_a_device_sounds_play_silently_once_their_clip_has_loaded() {
    let mut game = Game::new();
    game.output = AudioOutput::or_silent(Err(Error::NoDefaultOutputDevice));
    let sound = game.audio.play(game.tone());
    let deadline = Instant::now() + Duration::from_secs(20);
    while game.output.started().is_empty() {
        assert!(Instant::now() < deadline, "the clip did not load");
        std::thread::sleep(Duration::from_millis(1));
        game.frame();
    }
    assert!(game.audio.is_playing(sound));
    game.frames(6);
    assert!(!game.audio.is_playing(sound));
}

#[test]
fn silence_keeps_time_across_frames_shorter_than_a_sample() {
    let mut game = Game::new();
    let sound = game.audio.play(game.tone());
    let step = 0.4 / SILENT_SAMPLE_RATE as f32;
    let steps = (0.26 / step) as usize;
    for index in 0..steps {
        if index == steps / 2 {
            assert!(game.audio.is_playing(sound));
        }
        game.output.update(
            &mut game.audio,
            &game.registries,
            game.scene.as_ref(),
            AudioHold::Nothing,
            step,
        );
    }
    assert!(!game.audio.is_playing(sound));
}

#[test]
fn music_fades_in_loops_and_fades_out() {
    let mut game = Game::new();
    let tone = game.clip("tone");
    game.audio.play_music(&tone, 0.5);
    let early = game.frame();
    assert!(early < 0.4, "{early} has not faded in");
    game.frames(12);
    assert_near(game.frame(), 0.5);
    assert_eq!(game.audio.music(), Some(tone.id()));

    game.audio.stop_music(0.5);
    assert_eq!(game.audio.music(), None);
    game.frames(4);
    let fading = game.frame();
    assert!(fading > 0.0 && fading < 0.5, "{fading} is not fading out");
    game.frames(8);
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn a_crossfade_stays_audible_and_leaves_only_the_new_music() {
    let mut game = Game::new();
    game.audio.play_music(&game.clip("tone"), 0.0);
    game.frames(3);
    game.audio.play_music(&game.clip("other"), 1.0);
    let quietest = (0..20).map(|_| game.frame()).fold(1.0, f32::min);
    assert!(quietest > 0.25, "the crossfade drops to {quietest}");
    game.frames(3);
    assert_near(game.frame(), 0.5);
    game.audio.stop_music(0.0);
    game.frames(2);
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn playing_the_music_that_plays_does_not_restart_it() {
    let mut game = Game::new();
    let tone = game.clip("tone");
    game.audio.play_music(&tone, 0.0);
    game.frames(3);
    game.audio.play_music(&tone, 5.0);
    for _ in 0..5 {
        assert_near(game.frame(), 0.5);
    }
}

#[test]
fn music_goes_on_in_another_scene_pauses_and_ends_with_play() {
    let mut game = Game::new();
    let tone = game.clip("tone");
    game.audio.play_music(&tone, 0.0);
    game.frames(3);
    game.scene = Some(new_scene(&game.registries));
    assert_near(game.frame(), 0.5);

    game.hold = AudioHold::Everything;
    game.frame();
    assert_eq!(game.frame(), 0.0);
    // The other scene's sounds are new, but the music was paused before it.
    game.scene = Some(new_scene(&game.registries));
    game.hold = AudioHold::Nothing;
    game.frame();
    assert_near(game.frame(), 0.5);

    game.scene = None;
    game.frame();
    assert_eq!(game.frame(), 0.0);
    assert_eq!(game.audio.music(), None);
    game.scene = Some(new_scene(&game.registries));
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn a_long_clip_is_decoded_as_it_plays() {
    let mut game = Game::new();
    let song = game.clip("song");
    let clip = game
        .registries
        .assets()
        .load_by_id::<AudioClip>(song.id())
        .unwrap();
    assert!(matches!(clip.read().data(), ClipData::Encoded(_)));
    assert_eq!(clip.read().duration(), Duration::from_secs(12));
    assert_eq!(
        (clip.read().channels(), clip.read().sample_rate()),
        (1, 8000)
    );

    game.audio.play_music(&song, 0.0);
    // Another thread decodes it.
    let deadline = Instant::now() + Duration::from_secs(20);
    while (game.frame() - 0.25).abs() > 0.03 {
        assert!(Instant::now() < deadline, "the song is not heard");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn music_that_does_not_load_leaves_silence() {
    let mut game = Game::new();
    game.audio.play_music(&game.clip("tone"), 0.0);
    game.frames(2);
    let missing = AssetRef::from_id(uuid::Uuid::new_v4());
    game.audio.play_music(&missing, 0.0);
    game.frames(2);
    assert_eq!(game.audio.music(), None);
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn each_group_and_everything_have_a_volume_that_changes_while_they_play() {
    let mut game = Game::new();
    let silent = Volumes {
        master: 1.0,
        music: 0.0,
        effects: 0.0,
        ui: 0.0,
    };
    game.audio.play_music(&game.clip("tone"), 0.0);
    game.audio.play(game.tone().looped());
    game.audio.play(game.tone().looped().group(SoundGroup::Ui));
    game.frame();
    for volumes in [
        Volumes {
            music: 0.5,
            ..silent
        },
        Volumes {
            effects: 0.5,
            ..silent
        },
        Volumes { ui: 0.5, ..silent },
    ] {
        game.audio.volumes = volumes;
        game.frame();
        assert_near(game.frame(), 0.25);
        game.audio.volumes.master = 0.4;
        game.frame();
        assert_near(game.frame(), 0.1);
    }
    game.audio.volumes = silent;
    game.frame();
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn on_another_device_loops_and_music_go_on_at_their_volumes() {
    let mut game = Game::new();
    game.audio.volumes.effects = 0.5;
    game.audio.volumes.music = 0.25;
    let loops = game.audio.play(game.tone().looped());
    let ends = game.audio.play(game.tone());
    game.audio.play_music(&game.clip("tone"), 0.0);
    game.frames(3);
    let mixer = Mixer::open(DeviceKind::Silent).unwrap();
    game.output.change_mixer(mixer, &mut game.audio);
    // It has not started on the first device, so it does on the second.
    let starts = game.audio.play(game.tone().volume(0.5));
    game.frame();
    assert!(game.audio.is_playing(loops) && game.audio.is_playing(starts));
    assert!(!game.audio.is_playing(ends));
    assert_near(game.frame(), 0.25 + 0.125 + 0.125);
    game.audio.stop(loops);
    game.audio.stop(starts);
    game.audio.stop_music(0.0);
    game.frame();
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn a_silent_host_opens_no_device_that_the_game_asks_for() {
    let mut game = Game::new();
    game.audio.device = Some("nothing:at all".into());
    game.audio.look_for_devices();
    game.audio.play(game.tone().looped());
    game.frames(3);
    assert_near(game.frame(), 0.5);
    assert!(game.audio.devices().is_empty());
}

#[test]
fn a_device_that_does_not_exist_does_not_open() {
    for id in ["", "headphones", "nothing:at all"] {
        assert!(Mixer::open(DeviceKind::System(Some(id.into()))).is_err());
    }
}

#[test]
fn stop_also_ends_music_that_fades_out() {
    let mut game = Game::new();
    game.audio.play_music(&game.clip("tone"), 0.0);
    game.frames(3);
    game.audio.stop_music(5.0);
    assert!(game.frame() > 0.0);
    game.scene = None;
    game.frame();
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn music_goes_on_while_a_scene_loads() {
    let mut game = Game::new();
    game.audio.play_music(&game.clip("tone"), 0.0);
    game.audio.play(game.tone().looped());
    game.frames(3);
    assert_near(game.frame(), 1.0);
    game.hold = AudioHold::Scene;
    game.frame();
    assert_near(game.frame(), 0.5);
}

#[test]
fn returning_to_the_music_that_plays_leaves_it_alone() {
    let mut game = Game::new();
    let tone = game.clip("tone");
    game.audio.play_music(&tone, 0.0);
    game.frames(3);
    game.audio.play_music(&game.clip("other"), 0.0);
    game.audio.play_music(&tone, 5.0);
    assert_eq!(game.audio.music(), Some(tone.id()));
    for _ in 0..5 {
        assert_near(game.frame(), 0.5);
    }
}

#[test]
fn a_source_gets_quieter_with_distance_and_follows_its_object() {
    let mut game = Game::new();
    game.camera_at(0.0, 0.0, 0.0);
    let source = game.source_at(0.0, 0.0, 0.0);
    assert_near(game.frame(), 0.5);
    game.move_to(source, 0.0, 0.0, 10.0);
    assert_eq!(game.ears()[0], game.ears()[1]);
    assert_near(game.frame(), 0.5);
    game.move_to(source, 0.0, 0.0, 15.0);
    game.frame();
    assert_near(game.frame(), 0.25);
    game.move_to(source, 0.0, 0.0, 20.0);
    game.frame();
    assert!(game.frame() < 0.001);
    game.move_to(source, 0.0, 0.0, -5.0);
    game.frame();
    assert_near(game.frame(), 0.5);
}

#[test]
fn a_source_is_heard_from_its_side_of_the_camera() {
    let mut game = Game::new();
    let camera = game.camera_at(0.0, 0.0, 0.0);
    let source = game.source_at(10.0, 0.0, 0.0);
    let [left, right] = game.ears();
    assert!(right > 2.0 * left && left > 0.0, "{left} {right}");
    // Closer sounds move to the middle.
    game.move_to(source, 1.0, 0.0, 0.0);
    let [left, right] = game.ears();
    assert!(right > left && right < 1.2 * left, "{left} {right}");
    // Turned around, the camera has it on the other side.
    game.move_to(source, 10.0, 0.0, 0.0);
    let mut turned = Transform::default();
    turned.rotation = nalgebra::UnitQuaternion::from_euler_angles(0.0, std::f32::consts::PI, 0.0);
    game.scene().set_world_transform(camera, turned);
    game.scene().prepare();
    let [left, right] = game.ears();
    assert!(left > 2.0 * right, "{left} {right}");
}

#[test]
fn a_one_shot_plays_at_a_position() {
    let mut game = Game::new();
    game.camera_at(0.0, 0.0, 0.0);
    let far = nalgebra_glm::vec3(-15.0, 0.0, 0.0);
    game.audio.play(game.tone().at(far, 10.0, 20.0));
    game.frame();
    let [left, right] = game.output.loudness_of_each_ear();
    assert!(left > 2.0 * right && left < 0.4, "{left} {right}");
    assert_eq!(game.output.started()[0].position, Some(far));
}

#[test]
fn a_listener_hears_instead_of_the_camera_and_its_last_position_stays() {
    let mut game = Game::new();
    game.camera_at(0.0, 100.0, 0.0);
    game.source_at(0.0, 0.0, 0.0);
    game.frame();
    assert!(game.frame() < 0.001);
    let tank = game.object_at(0.0, 0.0, 15.0);
    game.scene()
        .add_component(tank, ComponentAudioListener::default());
    game.frame();
    assert_near(game.frame(), 0.25);

    game.scene().delete(tank);
    game.scene().prepare();
    assert!(!game.scene().contains(tank));
    game.frame();
    assert_near(game.frame(), 0.25);

    let next = game.object_at(0.0, 0.0, 5.0);
    game.scene()
        .add_component(next, ComponentAudioListener::default());
    game.frame();
    assert_near(game.frame(), 0.5);
    // A disabled one no longer listens where it goes.
    game.scene()
        .set_component_enabled::<ComponentAudioListener>(next, false);
    game.move_to(next, 0.0, 0.0, 50.0);
    game.frame();
    assert_near(game.frame(), 0.5);
}

#[test]
fn without_a_listener_or_camera_a_source_plays_as_it_is() {
    let mut game = Game::new();
    game.source_at(100.0, 0.0, 0.0);
    assert_near(game.frame(), 0.5);
}

#[test]
fn a_source_stops_when_it_is_disabled_removed_or_deleted() {
    let mut game = Game::new();
    let source = game.source_at(0.0, 0.0, 0.0);
    assert_near(game.frame(), 0.5);
    game.scene()
        .set_component_enabled::<ComponentAudioSource>(source, false);
    game.frame();
    assert_eq!(game.frame(), 0.0);
    game.scene()
        .set_component_enabled::<ComponentAudioSource>(source, true);
    assert_near(game.frame(), 0.5);
    game.scene()
        .remove_component::<ComponentAudioSource>(source);
    game.frame();
    assert_eq!(game.frame(), 0.0);

    let source = game.source_at(0.0, 0.0, 0.0);
    assert_near(game.frame(), 0.5);
    game.scene().delete(source);
    game.scene().prepare();
    game.frame();
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn one_shots_over_the_copy_limit_leave_a_source_with_the_same_clip_alone() {
    let mut game = Game::new();
    let source = game.source_at(0.0, 0.0, 0.0);
    game.change_source(source, |source| source.looped = false);
    game.frame();
    let first = game.audio.play(game.tone().volume(0.0).max_copies(1));
    let second = game.audio.play(game.tone().volume(0.0).max_copies(1));
    assert_near(game.frame(), 0.5);
    assert!(!game.audio.is_playing(first));
    assert!(game.audio.is_playing(second));
}

#[test]
fn game_code_plays_and_stops_a_source_that_does_not_play_on_start() {
    let mut game = Game::new();
    let source = game.source_at(0.0, 0.0, 0.0);
    game.change_source(source, |source| source.play_on_start = false);
    assert_eq!(game.frame(), 0.0);
    game.audio.play_source(source);
    assert_near(game.frame(), 0.5);
    // Playing it again leaves one sound.
    game.audio.play_source(source);
    game.frame();
    assert_near(game.frame(), 0.5);
    game.audio.stop_source(source);
    game.frame();
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn a_sources_volume_pitch_and_distances_change_while_it_plays() {
    let mut game = Game::new();
    game.camera_at(0.0, 0.0, 0.0);
    let source = game.source_at(0.0, 0.0, 15.0);
    game.change_source(source, |source| source.volume = 2.0);
    assert_near(game.frame(), 0.5);
    game.change_source(source, |source| source.volume = 1.0);
    game.frame();
    assert_near(game.frame(), 0.25);
    game.change_source(source, |source| source.loudest_distance = 15.0);
    game.frame();
    assert_near(game.frame(), 0.5);

    // A quarter second lasts about one second at a quarter of the speed.
    game.change_source(source, |source| {
        source.looped = false;
        source.pitch = 0.25;
    });
    game.audio.play_source(source);
    game.frames(15);
    assert_near(game.frame(), 0.5);
    game.change_source(source, |source| source.pitch = 4.0);
    game.frames(3);
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn a_source_in_the_music_group_ends_with_its_scene_and_the_music_goes_on() {
    let mut game = Game::new();
    let source = game.source_at(0.0, 0.0, 0.0);
    game.change_source(source, |source| source.group = SoundGroup::Music);
    game.audio.volumes.effects = 0.0;
    assert_near(game.frame(), 0.5);
    game.audio.volumes.music = 0.0;
    game.frame();
    assert_eq!(game.frame(), 0.0);
    game.audio.volumes.music = 1.0;
    // A scene that loads holds the source, and not the music.
    game.hold = AudioHold::Scene;
    game.frame();
    assert_eq!(game.frame(), 0.0);
    game.audio.play_music(&game.clip("other"), 0.0);
    assert_near(game.frame(), 0.5);
    game.audio.stop_music(0.0);
    game.frame();
    game.hold = AudioHold::Nothing;
    game.frame();
    assert_near(game.frame(), 0.5);
    game.scene = Some(new_scene(&game.registries));
    game.frame();
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn muting_silences_the_game_and_its_sounds_go_on() {
    let mut game = Game::new();
    game.audio.volumes.master = 0.5;
    let sound = game.audio.play(game.tone());
    game.audio.play_music(&game.clip("other"), 0.0);
    game.output.muted = true;
    game.frame();
    assert_eq!(game.frame(), 0.0);
    assert!(game.audio.is_playing(sound));
    game.frames(6);
    assert!(!game.audio.is_playing(sound));
    game.output.muted = false;
    game.frame();
    assert_near(game.frame(), 0.25);
}

#[test]
fn a_preview_is_heard_while_the_game_is_muted_paused_or_stopped() {
    let mut game = Game::new();
    let tone = game.clip("tone").id();
    game.audio.play(game.tone().looped());
    game.output.muted = true;
    game.audio.volumes.master = 0.0;
    game.hold = AudioHold::Everything;
    game.frames(2);
    game.output.set_preview(Some(tone));
    assert_near(game.frame(), 0.5);
    assert!(game.output.started().is_empty());
    game.scene = None;
    assert_near(game.frame(), 0.5);
    assert_eq!(game.output.previewed(), Some(tone));
    game.frames(5);
    assert_eq!(game.output.previewed(), None, "it ends by itself");
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn another_preview_ends_the_first_and_none_ends_it() {
    let mut game = Game::new();
    game.scene = None;
    let [tone, other] = ["tone", "other"].map(|name| game.clip(name).id());
    game.output.set_preview(Some(tone));
    game.frames(3);
    // Asked for again it goes on, and does not start over.
    game.output.set_preview(Some(tone));
    game.frames(3);
    assert_eq!(game.output.previewed(), None);

    game.output.set_preview(Some(tone));
    game.frame();
    game.output.set_preview(Some(other));
    game.frame();
    assert_near(game.frame(), 0.5);
    assert_eq!(game.output.previewed(), Some(other));
    game.output.set_preview(None);
    game.frame();
    assert_eq!(game.frame(), 0.0);
    assert_eq!(game.output.previewed(), None);
}

/// Samples per second of the live sounds of the tests.
const RATE: u32 = 16_000;

fn seconds(count: f32, level: f32) -> Vec<f32> {
    vec![level; (count * RATE as f32) as usize]
}

#[test]
fn a_live_sound_plays_what_it_is_fed_after_its_delay_and_is_silent_without() {
    let mut game = Game::new();
    let live = game.audio.play_live(LiveSound::new(RATE).delay(0.1));
    game.audio.feed(live, seconds(0.2, 0.5));
    game.frame();
    assert_eq!(game.frame(), 0.0, "it waits");
    for _ in 0..4 {
        assert_near(game.frame(), 0.5);
    }
    game.frame();
    assert_eq!(game.frame(), 0.0);
    assert!(game.audio.is_playing(live));

    // It waits again, also for less than its delay.
    game.audio.feed(live, seconds(0.05, 0.3));
    game.frames(2);
    assert_near(game.frame(), 0.3);
    game.frame();
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn samples_that_come_in_uneven_pieces_have_no_gap() {
    let mut game = Game::new();
    let live = game.audio.play_live(LiveSound::new(RATE).delay(0.1));
    game.audio.feed(live, seconds(0.05, 0.5));
    game.frames(2);
    for pieces in [2, 0, 2, 1, 0, 2, 1, 1] {
        for _ in 0..pieces {
            game.audio.feed(live, seconds(0.05, 0.5));
        }
        assert_near(game.frame(), 0.5);
    }
}

#[test]
fn a_live_sound_that_is_far_behind_leaves_out_the_oldest() {
    let mut game = Game::new();
    let live = game.audio.play_live(LiveSound::new(RATE).delay(0.1));
    game.audio.feed(live, seconds(0.1, 0.2));
    game.frames(3);
    game.audio.feed(live, seconds(0.4, 0.2));
    game.audio.feed(live, seconds(0.1, 0.6));
    assert_near(game.frame(), 0.6);
    assert_near(game.frame(), 0.6);
    game.frame();
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn a_live_sound_moves_changes_its_volume_and_stops() {
    let mut game = Game::new();
    game.camera_at(0.0, 0.0, 0.0);
    let at = |x| nalgebra_glm::vec3(x, 0.0, 0.0);
    let sound = LiveSound::new(RATE).delay(0.05).at(at(0.0), 10.0, 20.0);
    let live = game.audio.play_live(sound);
    let hear = |game: &mut Game| {
        for _ in 0..4 {
            game.audio.feed(live, seconds(FRAME, 0.5));
            game.frame();
        }
        game.output.loudness_of_each_ear()
    };
    let [left, right] = hear(&mut game);
    assert_near(left, 0.5);
    assert_near(right, 0.5);
    game.audio.set_position(live, at(10.0));
    let [left, right] = hear(&mut game);
    assert!(left < right - 0.1, "{left} {right}");
    game.audio.set_volume(live, 0.5);
    let [_, quieter] = hear(&mut game);
    assert_near(quieter, right / 2.0);
    game.audio.set_position(live, at(25.0));
    assert!(hear(&mut game).iter().all(|ear| *ear < 0.001));
    game.audio.set_position(live, at(0.0));
    hear(&mut game);
    game.audio.stop(live);
    assert!(!game.audio.is_playing(live));
    assert_eq!(hear(&mut game), [0.0; 2]);
}

#[test]
fn a_live_sound_goes_on_with_another_mixer_and_ends_with_its_scene() {
    let mut game = Game::new();
    let live = game.audio.play_live(LiveSound::new(RATE).delay(0.0));
    game.audio.feed(live, seconds(1.0, 0.5));
    game.frame();
    let mixer = Mixer::open(DeviceKind::Silent).unwrap();
    game.output.change_mixer(mixer, &mut game.audio);
    assert_eq!(game.frame(), 0.0);
    game.audio.feed(live, seconds(0.1, 0.5));
    assert_near(game.frame(), 0.5);
    game.scene = Some(new_scene(&game.registries));
    game.frame();
    assert!(!game.audio.is_playing(live));
    game.audio.feed(live, seconds(0.1, 0.5));
    game.frame();
    assert_eq!(game.frame(), 0.0);
}

#[test]
fn a_gap_in_a_live_sound_does_not_click() {
    let mut game = Game::new();
    let live = game.audio.play_live(LiveSound::new(RATE).delay(0.0));
    game.audio.feed(live, seconds(1.5 * FRAME, 0.5));
    let mut played = Vec::new();
    for _ in 0..3 {
        game.frame();
        played.extend(game.output.samples().iter().step_by(2).copied());
    }
    assert!(played.iter().any(|it| *it > 0.49));
    let jump = played.windows(2).map(|two| (two[1] - two[0]).abs());
    assert!(jump.fold(0.0, f32::max) < 0.05);
}

#[test]
fn a_mix_listener_hears_all_that_plays_until_the_device_changes() {
    let mut game = Game::new();
    assert!(game.audio.take_mix().is_none());
    game.audio.listen_to_mix();
    game.audio.play(game.tone().looped());
    game.frame();
    let mut mix = game.audio.take_mix().unwrap();
    assert!(game.audio.take_mix().is_none());
    mix.read();
    game.audio.volumes.master = 0.5;
    game.frame();
    let played = game.output.samples().iter().step_by(2).copied();
    let expected = MixPart {
        samples: played.collect(),
        sample_rate: SILENT_SAMPLE_RATE,
        has_gap: false,
    };
    assert_eq!(mix.read(), expected);
    assert!(mix.read().samples.is_empty());

    // Whoever does not read loses some, and is told once.
    game.frames(60);
    assert!(mix.read().has_gap);
    assert!(!mix.read().has_gap && !mix.is_over());

    let mixer = Mixer::open(DeviceKind::Silent).unwrap();
    game.output.change_mixer(mixer, &mut game.audio);
    game.frame();
    assert!(mix.is_over());
    game.audio.listen_to_mix();
    game.frame();
    assert!(!game.audio.take_mix().unwrap().is_over());
}
