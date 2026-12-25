use super::*;
use crate::reflect_ui::test_harness::InspectorHarness;
use calyx_engine::assets::Asset;
use calyx_engine::test_support::TestAssets;

#[test]
fn the_editor_finds_the_inspector_of_an_audio_clip() {
    let harness = InspectorHarness::new();
    assert!(harness
        .inspector_registry()
        .asset_inspector_lookup(AudioClip::type_uuid())
        .is_some());
}

#[test]
fn a_clip_shows_its_format_and_its_button_plays_and_stops_it() {
    let assets = TestAssets::engine().copied();
    let path = assets.engine_root().join("tone.wav");
    let tone =
        include_bytes!("../../../../../calyx_engine/src/assets/audio_clip/fixtures/mono.wav");
    std::fs::write(&path, tone).unwrap();
    let clip = AudioClip::from_file(&assets.registries(), &path)
        .unwrap()
        .asset;

    let rate = format!("{} Hz", clip.sample_rate());

    let mut harness = InspectorHarness::new();
    let mut plays = false;
    for (button, then) in [("Play", true), ("Stop", false), ("Play", true)] {
        // As the audio manager does, it plays in the frame after the one that asks.
        let mut asked = plays;
        harness.idle(2, &mut |ui, _| {
            asked = AudioClipInspector::show_clip(ui, &clip, plays);
        });
        let shown = harness.texts();
        let row = ["Duration", "0.25 s", "Channels", "Mono", "Sample rate"];
        assert_eq!(shown, [&row[..], &[rate.as_str(), button]].concat());
        assert_eq!(asked, plays);
        let mut playing = plays;
        harness.click("/play", &mut |ui, _| {
            let is_read = ui.frame().is_some();
            asked = AudioClipInspector::show_clip(ui, &clip, playing);
            if is_read {
                playing = asked;
            }
        });
        plays = playing;
        assert_eq!(plays, then);
    }
}

#[test]
fn durations_read_as_seconds_or_minutes() {
    let label = |seconds| duration_label(Duration::from_secs_f64(seconds));
    assert_eq!(label(0.25), "0.25 s");
    assert_eq!(label(59.999), "1:00");
    assert_eq!(label(125.4), "2:05");
}
