use super::*;
use crate::profiler::{FrameCounters, GpuTimingStatus, RenderCounts, ScopeSample, ThreadSample};
use crate::ui::{standalone_ui_context, UiHost, UiInput, UiSize};

const MS: u64 = 1_000_000;
const WIDTH: f32 = 600.0;

/// One frame of 16 ms, with 4 ms in "Panels", of which "Console" took 1, and 2 ms on the
/// GPU.
fn frame() -> FrameSample {
    let console = ScopeSample::new("Console", MS, vec![]);
    FrameSample {
        index: 7,
        frame_ns: 16 * MS,
        main_thread: "main".into(),
        threads: vec![ThreadSample {
            name: "main".into(),
            scopes: vec![ScopeSample::new("Panels", 4 * MS, vec![console])],
        }],
        gpu: Some(vec![ScopeSample::new("Shadows", 2 * MS, vec![])]),
        loads_scene: false,
        counters: None,
    }
}

/// A profile of [`frame`], and in its slowest frames also one of 25 ms before it, whose GPU
/// timings never came.
fn view(gpu_reason: Option<&str>) -> ProfileView {
    let frame = frame();
    let slow = FrameSample {
        index: 3,
        frame_ns: 25 * MS,
        threads: vec![ThreadSample {
            name: "main".into(),
            scopes: vec![ScopeSample::new("Load sound", 21 * MS, vec![])],
        }],
        gpu: None,
        ..frame.clone()
    };
    let timing = GpuTimingStatus {
        available: gpu_reason.is_none(),
        reason: gpu_reason.map(str::to_owned),
    };
    ProfileView {
        report: Some(ProfileReport::from_frames(&[&frame], timing)),
        recent: vec![FrameTimes {
            frame: 16.0,
            cpu: 4.0,
            gpu: Some(2.0),
        }],
        slowest: vec![slow, frame],
        ..Default::default()
    }
}

/// With captions as small as in the editor and the player.
fn theme() -> Theme {
    let mut theme = Theme::default();
    theme.text.caption.size = 12.0;
    theme
}

/// A host of a view, in a space `height` high.
struct TestHost {
    host: UiHost,
    context: UiContext,
    height: f32,
}

impl TestHost {
    fn new(height: f32) -> Self {
        let context = standalone_ui_context();
        Self {
            host: UiHost::default(),
            context: context.with_theme(&theme(), UiSize::new(WIDTH, height)),
            height,
        }
    }

    fn frame(&mut self, view: &mut ProfileView, input: UiInput) -> UiFrame {
        let theme = theme();
        let size = UiSize::new(WIDTH, self.height);
        let viewport = UiRect::from_min_size(UiPoint::ZERO, size);
        let context = &self.context;
        let frame = self
            .host
            .build_frame(context, viewport, input, &theme, |ui| {
                let report = view.report().unwrap();
                let top = column()
                    .width(UiLength::Fill)
                    .flex_shrink(0.0)
                    .child(view.summary(&theme, report, "a note".into()))
                    .child(view.figures(&theme, report, false));
                let top_height = view.top_height(&theme, report, false);
                view.stacked(ui, &theme, report, top, top_height, self.height)
                    .width(UiLength::Fill)
                    .height(UiLength::Fill)
            });
        view.update(&frame);
        frame
    }

    /// What shows once the last input has had its effect.
    fn show(&mut self, view: &mut ProfileView) -> UiFrame {
        self.frame(view, UiInput::default());
        self.frame(view, UiInput::default())
    }

    fn click(&mut self, view: &mut ProfileView, id: &str) {
        let at = rect(&self.show(view), id).unwrap().center();
        for pointer_down in [false, true, false] {
            let input = UiInput {
                pointer_position: Some(at),
                pointer_down,
                ..Default::default()
            };
            self.frame(view, input);
        }
    }
}

fn rect(frame: &UiFrame, id: &str) -> Option<UiRect> {
    Some(frame.layout.find(&id.into())?.rect)
}

/// The texts that `frame` paints and where, in order.
fn placed_texts(frame: &UiFrame) -> Vec<(&str, UiPoint)> {
    let commands = frame.paint_commands.iter();
    commands
        .filter_map(|command| match command {
            PaintCommand::Text(text) => Some((text.text.as_str(), text.position)),
            _ => None,
        })
        .collect()
}

fn texts(frame: &UiFrame) -> Vec<&str> {
    placed_texts(frame).iter().map(|(text, _)| *text).collect()
}

/// The texts in the element `id`.
fn texts_in<'a>(frame: &'a UiFrame, id: &str) -> Vec<&'a str> {
    let area = rect(frame, id).unwrap();
    let texts = placed_texts(frame).into_iter();
    texts
        .filter(|(_, position)| area.contains(*position))
        .map(|(text, _)| text)
        .collect()
}

#[test]
fn the_view_shows_the_summary_and_the_scopes() {
    let mut view = view(Some("the GPU device lacks a clock"));
    let mut host = TestHost::new(900.0);
    let frame = host.show(&mut view);
    let shown = texts(&frame);
    for expected in [
        "Frame (62 fps)",
        "16.00",
        "95th percentile 16.00 ms,",
        "99th 16.00 ms",
        "a note",
        "GPU timing: the GPU device lacks a clock",
        "CPU: main",
        "Panels",
        "4.000",
        "Console",
        "1.000",
        "Shadows",
        "2.000",
    ] {
        assert!(shown.contains(&expected), "no {expected} in {shown:?}");
    }

    let panels = format!("{SCOPE}cpu/main/Panels");
    host.click(&mut view, &panels);
    assert!(!texts(&host.show(&mut view)).contains(&"Console"));
    view.clear();
    assert!(view.report().is_none());
    view.report = super::tests::view(None).report;
    let shown = host.show(&mut view);
    assert!(!texts(&shown).contains(&"Console"), "it stays collapsed");
    host.click(&mut view, &panels);
    assert!(texts(&host.show(&mut view)).contains(&"Console"));
}

#[test]
fn a_low_space_scrolls_the_summary_away_and_leaves_its_room_to_the_scopes() {
    let mut view = view(None);
    let frame = TestHost::new(200.0).show(&mut view);
    let scopes = rect(&frame, SCOPES).unwrap();
    assert!(scopes.height() >= 6.0 * LINE_HEIGHT, "{scopes:?}");
    let area = frame.layout.find(&SUMMARY.into()).unwrap();
    let below = scopes.max.y - area.rect.max.y;
    let most = area.scroll.as_ref().unwrap().max_offset();
    assert!(most >= below - 0.5, "{below} of the scopes stays hidden");
}

#[test]
fn a_slow_frame_shows_its_scopes_until_the_averages_are_chosen_again() {
    let _capture = crate::profiler::CAPTURE.lock();
    let mut view = view(None);
    let mut host = TestHost::new(900.0);
    let row = format!("{SLOW_FRAME}3");
    let frame = host.show(&mut view);
    assert_eq!(texts_in(&frame, &row), ["Frame 3", "25.00", "21.00", "-"]);
    assert!(rect(&frame, AVERAGES).is_none());

    host.click(&mut view, &row);
    let frame = host.show(&mut view);
    let shown = texts(&frame);
    assert!(shown.contains(&"Frame 3: 25.00 ms"), "{shown:?}");
    let scopes = texts_in(&frame, SCOPES);
    assert_eq!(scopes, ["CPU: main", "Load sound", "21.000", "1.0"]);

    host.click(&mut view, AVERAGES);
    let frame = host.show(&mut view);
    assert!(texts_in(&frame, SCOPES).contains(&"Console"));
    assert!(rect(&frame, AVERAGES).is_none());

    host.click(&mut view, &row);
    view.slowest.clear();
    let frame = host.show(&mut view);
    assert!(texts_in(&frame, SCOPES).contains(&"Load sound"));
    host.click(&mut view, RESET);
    assert!(view.chosen.is_none() && view.slowest.is_empty());
}

#[test]
fn a_percentile_that_gains_a_digit_moves_nothing() {
    let place = |frame_ms: f64| {
        let mut view = view(None);
        let report = view.report.as_mut().unwrap();
        report.frame.p95_ms = frame_ms;
        report.frame.p99_ms = frame_ms;
        let frame = TestHost::new(900.0).show(&mut view);
        let texts = placed_texts(&frame);
        let found = texts.iter().find(|(text, _)| text.starts_with("99th"));
        found.unwrap().1
    };
    assert_eq!(place(9.99), place(88.88));
}

/// The texts and places of a view of one frame with `counters`.
fn shown_counters(counters: FrameCounters) -> Vec<(String, UiPoint)> {
    let mut view = view(None);
    let frame = FrameSample {
        counters: Some(counters),
        ..frame()
    };
    view.report = Some(ProfileReport::from_frames(&[&frame], Default::default()));
    let frame = TestHost::new(900.0).show(&mut view);
    let texts = placed_texts(&frame).into_iter();
    texts.map(|(text, at)| (text.to_owned(), at)).collect()
}

/// The number on the line of the counter `name`.
fn number_of<'a>(shown: &'a [(String, UiPoint)], name: &str) -> &'a str {
    let index = shown.iter().position(|(text, _)| text == name).unwrap();
    &shown[index + 1].0
}

#[test]
fn counters_show_short_numbers_and_a_dash_for_what_no_frame_counted() {
    let mut counters = FrameCounters {
        render: Some(RenderCounts {
            draw_calls: 9_999,
            triangles: 1_234_567,
            instances: 10_400,
            ..Default::default()
        }),
        texture_bytes: Some(512_400_000),
        objects: 1_320,
        ..Default::default()
    };
    let shown = shown_counters(counters);
    for (name, number) in [
        ("Draw calls", "9999"),
        ("Triangles", "1.2 M"),
        ("Instances", "10.4 k"),
        ("Shadow lights", "0"),
        ("Texture memory", "512 MB"),
        ("Buffer memory", "-"),
        ("Objects", "1320"),
    ] {
        assert_eq!(number_of(&shown, name), number, "{name}");
    }

    counters.render = None;
    let without_a_view = shown_counters(counters);
    for name in ["Draw calls", "Shadow lights"] {
        assert_eq!(number_of(&without_a_view, name), "-");
    }
    assert_eq!(shown.len(), without_a_view.len());
    let names = |shown: &[(String, UiPoint)]| -> Vec<UiPoint> {
        let is_name = |text: &str| text.contains(char::is_alphabetic) && !text.contains(' ');
        let shown = shown.iter().filter(|(text, _)| is_name(text));
        shown.map(|(_, at)| *at).collect()
    };
    assert_eq!(names(&shown), names(&without_a_view), "nothing moves");
}
