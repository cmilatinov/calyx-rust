use std::path::PathBuf;

use super::*;
use crate::assets::error::AssetErrorKind;
use crate::assets::{AssetFiles, AssetRef, AssetRegistry, AssetSelection};
use crate::test_support::{test_registries_with_assets, test_render_context};
use crate::utils::TypeUuid;

const MONO_WAV: &[u8] = include_bytes!("fixtures/mono.wav");
const STEREO_FLAC: &[u8] = include_bytes!("fixtures/stereo.flac");

/// An asset root with the given files, deleted when dropped.
struct Root(PathBuf);

impl Root {
    fn new(files: &[(&str, &[u8])]) -> Self {
        let root = std::env::temp_dir().join(format!("calyx-audio-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        for (name, bytes) in files {
            std::fs::write(root.join(name), bytes).unwrap();
        }
        Self(root)
    }

    fn registries(&self) -> Registries {
        test_registries_with_assets(vec![self.0.clone()])
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The error of loading `bytes` as the file `name`.
fn load_error(name: &str, bytes: &[u8]) -> AssetError {
    let root = Root::new(&[(name, bytes)]);
    AudioClip::from_file(&root.registries(), &root.0.join(name))
        .err()
        .expect("the file does not load")
}

#[test]
fn every_format_loads_with_its_duration_channels_and_sample_rate() {
    let root = Root::new(&[
        ("wav.wav", MONO_WAV),
        ("ogg.ogg", include_bytes!("fixtures/stereo.ogg")),
        ("flac.flac", STEREO_FLAC),
        ("mp3.mp3", include_bytes!("fixtures/stereo.mp3")),
    ]);
    let registries = root.registries();
    for (name, channels, sample_rate) in [
        ("wav", 1, 22050),
        ("ogg", 2, 44100),
        ("flac", 2, 44100),
        ("mp3", 2, 44100),
    ] {
        let meta = registries.assets().asset_meta(name).unwrap();
        assert_eq!(meta.type_uuid, AudioClip::type_uuid(), "{name}");
        assert!(root.0.join(name).with_extension("meta").exists(), "{name}");

        let clip = AssetRef::<AudioClip>::from_id(meta.id)
            .get_ref(&registries)
            .unwrap_or_else(|| panic!("{name} loads"));
        let clip = clip.read();
        assert_eq!(clip.channels(), channels, "{name}");
        assert_eq!(clip.sample_rate(), sample_rate, "{name}");
        // An MP3 encoder pads the quarter second to whole frames.
        let seconds = clip.duration().as_secs_f32();
        assert!((0.24..0.33).contains(&seconds), "{name}: {seconds} s");
    }
}

#[test]
fn a_file_that_is_not_audio_does_not_load() {
    assert_eq!(
        load_error("noise.wav", b"not a sound").kind,
        AssetErrorKind::LoadError
    );
    assert_eq!(
        load_error("header.wav", &MONO_WAV[..44]).kind,
        AssetErrorKind::LoadError
    );
}

#[test]
fn an_empty_file_is_a_save_in_progress() {
    assert_eq!(load_error("a.wav", b"").kind, AssetErrorKind::Incomplete);
}

#[test]
fn a_reload_replaces_the_sound_and_a_broken_file_keeps_it() {
    let root = Root::new(&[("shot.flac", STEREO_FLAC)]);
    let registries = root.registries();
    let registry = registries.assets();
    let id = registry.asset_id("shot").unwrap();
    let held = registry.load_by_id::<AudioClip>(id).unwrap();
    assert_eq!(held.read().channels(), 2);

    // The decoder reads the content and ignores the extension.
    std::fs::write(root.0.join("shot.flac"), MONO_WAV).unwrap();
    registry.reload_by_id::<AudioClip>(id).unwrap();
    assert_eq!(held.read().channels(), 1);

    std::fs::write(root.0.join("shot.flac"), "broken").unwrap();
    assert!(registry.reload_by_id::<AudioClip>(id).is_err());
    assert_eq!(held.read().channels(), 1);
}

#[test]
fn a_package_holds_the_sound() {
    let root = Root::new(&[("shot.wav", MONO_WAV)]);
    let package = Root::new(&[]);
    let archive = package.0.join("game.cxassets");
    let folders = root.registries();
    let id = folders.assets().asset_id("shot").unwrap();
    folders
        .assets()
        .write_archive(&archive, &AssetSelection::default(), None)
        .unwrap();

    let packed = AssetRegistry::new(
        AssetFiles::packaged(&archive, None, None).unwrap(),
        test_render_context(),
        Registries::host_types(),
    )
    .unwrap();
    let clip = packed.load_by_id::<AudioClip>(id).unwrap();
    assert_eq!(clip.read().sample_rate(), 22050);
}
