use calyx_engine::profile_scope;
use calyx_engine::ui::{UiKey, UiKeyboardEvent};

use super::*;
use crate::remote::CAPTURE as CAPTURE_LOCK;
use crate::ui::test_screen::{empty_project, rect, texts, TestScreen};

/// Records a few frames with the scope "Panels".
fn record_frames() {
    let _capture = profiler::request_capture();
    for _ in 0..4 {
        profiler::new_frame();
        profile_scope!("Panels");
    }
}

#[test]
fn the_toolbar_switches_capture_and_sets_how_many_frames_count() {
    let _capture = CAPTURE_LOCK.lock();
    let (_project, mut state) = empty_project();
    let state = &mut *state;
    let profiler = &mut Profiler::default();
    let screen = &mut TestScreen::new(600.0, 500.0);
    let before = profiler::capture_switched_on();
    screen.click(profiler, state, CAPTURE);
    assert_eq!(profiler::capture_switched_on(), !before);
    screen.click(profiler, state, CAPTURE);
    assert_eq!(profiler::capture_switched_on(), before);

    screen.click(profiler, state, WINDOW);
    screen.keyboard(profiler, state, UiKeyboardEvent::SelectAll, Held::default());
    let text = UiKeyboardEvent::Text("30".into());
    screen.keyboard(profiler, state, text, Held::default());
    screen.key(profiler, state, UiKey::Enter);
    assert_eq!(profiler.window, 30);
}

#[test]
fn the_profile_shows_beside_or_over_its_scopes() {
    let _capture = CAPTURE_LOCK.lock();
    record_frames();
    let (_project, mut state) = empty_project();
    let state = &mut *state;
    // Only the frames above, and not those of other tests.
    let profiler = &mut Profiler {
        window: 3,
        ..Default::default()
    };
    for (more, is_wide) in [(-100.0, false), (100.0, true)] {
        // High enough for the scopes of tests that render meanwhile, which come first.
        let screen = &mut TestScreen::new(theme::WIDE_PROFILER + more, 5_000.0);
        let frame = screen.show(profiler, state);
        let texts = texts(&frame);
        for shown in [
            "Frame (",
            "frames from frame",
            "Counters (average)",
            "Draw calls",
            "Slowest frames",
            "CPU: ",
            "Panels",
        ] {
            let is_there = texts.iter().any(|text| text.contains(shown));
            assert!(is_there, "no {shown} in {texts:?}");
        }
        let summary = rect(&frame, "profiler/reset").unwrap();
        let scopes = rect(&frame, "profiler/scopes").unwrap();
        assert_eq!(scopes.min.x > summary.max.x, is_wide);
        assert_eq!(scopes.min.y > summary.max.y, !is_wide);
    }
}
