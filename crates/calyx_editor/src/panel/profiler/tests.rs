use calyx_engine::profiler::{FrameSample, GpuTimingStatus, ScopeSample, ThreadSample};
use calyx_engine::test_support::TestAssets;

use calyx_engine::ui::{UiKey, UiKeyboardEvent};

use super::*;
use crate::app_state::tests::test_state;
use crate::remote::CAPTURE as CAPTURE_LOCK;
use crate::ui::test_screen::{rect, texts, TestScreen};

/// A profiler that shows a report of one frame of 16 ms, with 4 ms in "Panels", of which
/// "Console" took 1, and 2 ms on the GPU.
fn profiler() -> Profiler {
    let ms = 1_000_000;
    let console = ScopeSample::new("Console", ms, vec![]);
    let frame = FrameSample {
        index: 7,
        frame_ns: 16 * ms,
        main_thread: "main".into(),
        threads: vec![ThreadSample {
            name: "main".into(),
            scopes: vec![ScopeSample::new("Panels", 4 * ms, vec![console])],
        }],
        gpu: Some(vec![ScopeSample::new("Shadows", 2 * ms, vec![])]),
    };
    let timing = GpuTimingStatus {
        available: true,
        reason: None,
    };
    Profiler {
        report: Some(ProfileReport::from_frames(&[&frame], timing)),
        recent: vec![FrameTimes {
            frame: 16.0,
            cpu: 4.0,
            gpu: Some(2.0),
        }],
        // Keeps the report until long after the test.
        refreshed: Some(Instant::now() + Duration::from_secs(3600)),
        ..Default::default()
    }
}

#[test]
fn the_toolbar_switches_capture_and_sets_how_many_frames_count() {
    let _capture = CAPTURE_LOCK.lock();
    let assets = TestAssets::engine();
    let root = assets.engine_root().to_path_buf();
    let state = &mut *test_state(root.parent().unwrap(), vec![root.clone()], true);
    let profiler = &mut profiler();
    let screen = &mut TestScreen::new(600.0, 500.0);
    let before = profiler::capture_requested();
    screen.click(profiler, state, CAPTURE);
    assert_eq!(profiler::capture_requested(), !before);
    screen.click(profiler, state, CAPTURE);
    assert_eq!(profiler::capture_requested(), before);

    screen.click(profiler, state, WINDOW);
    screen.keyboard(profiler, state, UiKeyboardEvent::SelectAll, Held::default());
    let text = UiKeyboardEvent::Text("30".into());
    screen.keyboard(profiler, state, text, Held::default());
    screen.key(profiler, state, UiKey::Enter);
    assert_eq!(profiler.window, 30);
}

#[test]
fn the_profiler_shows_the_summary_and_the_scopes() {
    let assets = TestAssets::engine();
    let root = assets.engine_root().to_path_buf();
    let state = &mut *test_state(root.parent().unwrap(), vec![root.clone()], true);
    let profiler = &mut profiler();
    // Under each other in the first size, and beside each other in the second.
    for width in [-100.0, 100.0].map(|more| theme::WIDE_PROFILER + more) {
        let screen = &mut TestScreen::new(width, 500.0);
        let frame = screen.show(profiler, state);
        let texts = texts(&frame);
        for shown in [
            "Frame (62 fps)",
            "16.00",
            "CPU-bound",
            "CPU: main",
            "Panels",
            "4.000",
            "Console",
            "1.000",
            "Shadows",
            "2.000",
        ] {
            let is_there = texts.iter().any(|text| text.contains(shown));
            assert!(is_there, "no {shown} in {texts:?}");
        }
    }
    // In a low panel the summary scrolls away and the scopes get its room.
    let screen = &mut TestScreen::new(600.0, 200.0);
    let frame = screen.show(profiler, state);
    let scopes = rect(&frame, SCOPES).unwrap();
    assert!(scopes.height() >= 4.0 * LINE_HEIGHT, "{scopes:?}");
    let area = frame.layout.find(&SUMMARY.into()).unwrap();
    let scroll = area.scroll.as_ref().unwrap();
    let below = scopes.max.y - area.rect.max.y;
    assert!(
        scroll.max_offset() >= below - 0.5,
        "{below} of the scopes stays hidden"
    );

    let screen = &mut TestScreen::new(600.0, 500.0);
    screen.click(profiler, state, &format!("{SCOPE}cpu/main/Panels"));
    assert!(!texts(&screen.show(profiler, state)).contains(&"Console"));
    screen.click(profiler, state, &format!("{SCOPE}cpu/main/Panels"));
    assert!(texts(&screen.show(profiler, state)).contains(&"Console"));
}
