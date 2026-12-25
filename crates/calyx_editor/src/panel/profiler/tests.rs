use calyx_engine::profiler::{FrameSample, GpuTimingStatus, ScopeSample, ThreadSample};

use calyx_engine::ui::{UiKey, UiKeyboardEvent};

use super::*;
use crate::remote::CAPTURE as CAPTURE_LOCK;
use crate::ui::test_screen::{empty_project, rect, texts, texts_in, TestScreen};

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
        loads_scene: false,
    };
    // Its 25 ms were not in the window, and its GPU timings never came.
    let slow = FrameSample {
        index: 3,
        frame_ns: 25 * ms,
        threads: vec![ThreadSample {
            name: "main".into(),
            scopes: vec![ScopeSample::new("Load sound", 21 * ms, vec![])],
        }],
        gpu: None,
        ..frame.clone()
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
        slowest: vec![slow, frame],
        // Keeps the report until long after the test.
        refreshed: Some(Instant::now() + Duration::from_secs(3600)),
        ..Default::default()
    }
}

#[test]
fn the_toolbar_switches_capture_and_sets_how_many_frames_count() {
    let _capture = CAPTURE_LOCK.lock();
    let (_project, mut state) = empty_project();
    let state = &mut *state;
    let profiler = &mut profiler();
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
fn the_profiler_shows_the_summary_and_the_scopes() {
    let (_project, mut state) = empty_project();
    let state = &mut *state;
    let profiler = &mut profiler();
    // Under each other in the first size, and beside each other in the second.
    for width in [-100.0, 100.0].map(|more| theme::WIDE_PROFILER + more) {
        let screen = &mut TestScreen::new(width, 500.0);
        let frame = screen.show(profiler, state);
        let texts = texts(&frame);
        for shown in [
            "Frame (62 fps)",
            "16.00",
            "95th percentile 16.00 ms, 99th 16.00 ms",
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

#[test]
fn a_slow_frame_shows_its_scopes_until_the_averages_are_chosen_again() {
    let _capture = CAPTURE_LOCK.lock();
    let (_project, mut state) = empty_project();
    let state = &mut *state;
    let profiler = &mut profiler();
    // Under each other in the first size, and beside each other in the second.
    for width in [-100.0, 100.0].map(|more| theme::WIDE_PROFILER + more) {
        let screen = &mut TestScreen::new(width, 900.0);
        let frame = screen.show(profiler, state);
        let row = format!("{SLOW_FRAME}3");
        assert_eq!(texts_in(&frame, &row), ["Frame 3", "25.00", "21.00", "-"]);
        assert!(rect(&frame, AVERAGES).is_none());

        screen.click(profiler, state, &row);
        let frame = screen.show(profiler, state);
        let shown = texts(&frame);
        assert!(shown.contains(&"Frame 3: 25.00 ms"), "{shown:?}");
        let scopes = texts_in(&frame, SCOPES);
        assert_eq!(scopes, ["CPU: main", "Load sound", "21.000", "1.0"]);

        screen.click(profiler, state, AVERAGES);
        let frame = screen.show(profiler, state);
        assert!(texts_in(&frame, SCOPES).contains(&"Console"));
        assert!(rect(&frame, AVERAGES).is_none());
    }

    let screen = &mut TestScreen::new(600.0, 900.0);
    screen.click(profiler, state, &format!("{SLOW_FRAME}3"));
    profiler.slowest.clear();
    assert!(texts_in(&screen.show(profiler, state), SCOPES).contains(&"Load sound"));
    screen.click(profiler, state, RESET);
    assert!(profiler.chosen.is_none() && profiler.slowest.is_empty());
}
