use super::*;
use crate::reflect_ui::test_harness::InspectorHarness;
use crate::reflect_ui::type_inspector::{InspectorContext, InspectorResponse};
use calyx_engine::assets::Asset;
use calyx_engine::test_support::TestAssets;
use egui::accesskit::Role;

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
        let mut draw = |ui: &mut Ui, _: &InspectorContext| {
            plays = AudioClipInspector::show_clip(ui, &clip, plays);
            InspectorResponse::NONE
        };
        harness.idle(2, &mut draw);
        let mut shown: Vec<_> = harness
            .nodes()
            .iter()
            .filter_map(|node| node.value.as_deref())
            .collect();
        // egui reports the text of a label twice.
        shown.dedup();
        assert_eq!(shown, ["0.25 s", "Mono", rate.as_str()]);
        let button = harness.labelled(Role::Button, button);
        harness.click(button, &mut draw);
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
