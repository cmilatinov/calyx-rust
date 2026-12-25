use crate::*;

const AREA_HEIGHT: f32 = 100.0;
const LINE_HEIGHT: f32 = 20.0;
const OVER_LINES: UiPoint = UiPoint { x: 50.0, y: 50.0 };

/// An area of 200 by 100 points at the origin with 20 point high lines
/// "line-0" and on, over the field "name".
struct Harness {
    runtime: UiRuntime,
    lines: usize,
    stick_to_end: bool,
    /// Makes this line a text field.
    field: Option<usize>,
}

impl Harness {
    fn new(lines: usize) -> Self {
        Self {
            runtime: UiRuntime::default(),
            lines,
            stick_to_end: false,
            field: None,
        }
    }

    fn chat(lines: usize) -> Self {
        Self {
            stick_to_end: true,
            ..Self::new(lines)
        }
    }

    fn frame(&mut self, input: UiInput) -> UiFrame {
        let lines: Vec<_> = (0..self.lines)
            .map(|line| {
                let id = format!("line-{line}");
                let element = if self.field == Some(line) {
                    TextField::new(id, "").build()
                } else {
                    button("line").id(id)
                };
                element
                    .height(UiLength::Px(LINE_HEIGHT))
                    .width(UiLength::Fill)
            })
            .collect();
        let area = ScrollArea::new("area").bar_width(10.0);
        let area = if self.stick_to_end {
            area.stick_to_end()
        } else {
            area
        };
        let area = area
            .build()
            .width(UiLength::Px(200.0))
            .height(UiLength::Px(AREA_HEIGHT))
            .children(lines);
        let field = TextField::new("name", "").build();
        let root = column().children([area, field]);
        let viewport = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(400.0, 300.0));
        self.runtime.frame(
            &root,
            &UiContext::default(),
            viewport,
            input,
            &Theme::default(),
        )
    }

    fn wheel(&mut self, scroll: f32) -> UiFrame {
        self.frame(UiInput {
            scroll,
            ..at(OVER_LINES, false)
        })
    }
}

fn at(point: UiPoint, pointer_down: bool) -> UiInput {
    UiInput {
        pointer_position: Some(point),
        pointer_down,
        ..Default::default()
    }
}

fn shown(frame: &UiFrame) -> &ScrollLayout {
    let area = frame.layout.find(&"area".into()).expect("the area");
    area.scroll.as_ref().expect("what it shows")
}

fn top_of(frame: &UiFrame, line: usize) -> f32 {
    let line = format!("line-{line}");
    frame.layout.find(&line.into()).expect("a line").rect.min.y
}

#[test]
fn the_wheel_scrolls_the_area_under_the_pointer_within_its_content() {
    let mut harness = Harness::new(10);
    assert_eq!(top_of(&harness.wheel(0.0), 0), 0.0);
    let frame = harness.wheel(-30.0);
    assert_eq!(top_of(&frame, 0), -30.0);
    assert_eq!(top_of(&frame, 9), 150.0);
    assert_eq!(shown(&harness.wheel(-500.0)).offset, 100.0);
    assert_eq!(shown(&harness.wheel(500.0)).offset, 0.0);

    let beside = UiInput {
        scroll: -30.0,
        ..at(UiPoint::new(300.0, 50.0), false)
    };
    let frame = harness.frame(beside);
    assert_eq!(shown(&frame).offset, 0.0);
    assert!(!frame.captured_wheel);
}

#[test]
fn the_area_takes_the_wheel_also_when_all_its_content_shows() {
    let mut harness = Harness::new(2);
    let frame = harness.wheel(-30.0);
    assert!(frame.captured_wheel);
    assert!(frame.hud_events().wheel_captured);
    assert_eq!(top_of(&frame, 0), 0.0);
    assert_eq!(shown(&frame).thumb(), None);
}

#[test]
fn a_line_scrolled_out_of_the_area_takes_no_clicks() {
    let mut harness = Harness::new(10);
    harness.wheel(-40.0);
    harness.frame(at(UiPoint::new(50.0, 10.0), true));
    let frame = harness.frame(at(UiPoint::new(50.0, 10.0), false));
    assert!(frame.clicked("line-2"));
    let below = UiPoint::new(50.0, AREA_HEIGHT + 10.0);
    assert_eq!(
        hit_test_path(&frame.layout, below).and_then(|path| path.last().cloned()),
        Some("name".into())
    );
}

#[test]
fn an_area_that_sticks_to_its_end_follows_new_content_until_scrolled_away() {
    let mut harness = Harness::chat(10);
    assert_eq!(shown(&harness.wheel(0.0)).offset, 100.0);
    harness.lines = 11;
    assert_eq!(shown(&harness.wheel(0.0)).offset, 120.0);

    harness.wheel(50.0);
    harness.lines = 12;
    assert_eq!(shown(&harness.wheel(0.0)).offset, 70.0);

    harness.wheel(-500.0);
    harness.lines = 13;
    assert_eq!(shown(&harness.wheel(0.0)).offset, 160.0);
}

#[test]
fn an_area_that_left_the_tree_starts_over() {
    let mut harness = Harness::new(10);
    harness.wheel(-30.0);
    let empty = column();
    let viewport = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(400.0, 300.0));
    let theme = Theme::default();
    harness.runtime.frame(
        &empty,
        &UiContext::default(),
        viewport,
        UiInput::default(),
        &theme,
    );
    assert_eq!(shown(&harness.wheel(0.0)).offset, 0.0);
}

#[test]
fn the_thumb_shows_the_part_in_view() {
    let mut harness = Harness::new(10);
    let thumb = |frame: &UiFrame| shown(frame).thumb().expect("a thumb");
    let start = thumb(&harness.wheel(0.0));
    assert_eq!((start.min.y, start.max.y), (0.0, 50.0));
    assert_eq!((start.min.x, start.max.x), (190.0, 200.0));
    let frame = harness.wheel(-500.0);
    let end = thumb(&frame);
    assert_eq!((end.min.y, end.max.y), (50.0, 100.0));
    let painted = |command: &PaintCommand| matches!(command, PaintCommand::FillRect { rect, .. } if *rect == end);
    assert!(frame.paint_commands.iter().any(painted));

    harness.lines = 1000;
    let short = thumb(&harness.wheel(0.0));
    assert!((short.height() - 30.0).abs() < 0.01);
}

#[test]
fn the_bar_is_dragged_also_when_the_pointer_leaves_it() {
    let mut harness = Harness::new(10);
    harness.wheel(0.0);
    let frame = harness.frame(at(UiPoint::new(195.0, 10.0), true));
    assert_eq!(shown(&frame).offset, 0.0);
    assert!(shown(&frame).bar_lit);
    let frame = harness.frame(at(UiPoint::new(350.0, 35.0), true));
    assert_eq!(shown(&frame).offset, 50.0);
    assert!(frame.consumed_pointer && frame.captured_wheel);
    let frame = harness.frame(at(UiPoint::new(350.0, 35.0), false));
    assert!(!shown(&frame).bar_lit);
    assert_eq!(frame.clicked_ids().count(), 0);
    let frame = harness.frame(at(UiPoint::new(350.0, 90.0), false));
    assert_eq!(shown(&frame).offset, 50.0);
}

#[test]
fn a_press_on_the_track_brings_the_thumb_there() {
    let mut harness = Harness::new(10);
    harness.wheel(0.0);
    let frame = harness.frame(at(UiPoint::new(195.0, 90.0), true));
    assert_eq!(shown(&frame).offset, 100.0);
}

#[test]
fn using_the_bar_leaves_focus_where_it_is() {
    let mut harness = Harness::new(10);
    let frame = harness.frame(UiInput {
        focus_request: Some(FocusRequest::Focus("name".into())),
        ..Default::default()
    });
    assert_eq!(frame.focused(), Some(&"name".into()));
    harness.frame(at(UiPoint::new(195.0, 10.0), true));
    harness.frame(at(UiPoint::new(195.0, 30.0), true));
    let frame = harness.frame(at(UiPoint::new(195.0, 30.0), false));
    assert_eq!(frame.focused(), Some(&"name".into()));
}

#[test]
fn a_field_that_new_lines_scroll_out_of_view_reports_its_text() {
    let mut harness = Harness::chat(10);
    harness.field = Some(9);
    harness.frame(UiInput {
        focus_request: Some(FocusRequest::Focus("line-9".into())),
        ..Default::default()
    });
    let frame = harness.frame(UiInput {
        keyboard: vec![UiKeyboardEvent::Text("a".into())],
        ..Default::default()
    });
    assert_eq!(frame.focused(), Some(&"line-9".into()));
    harness.lines = 20;
    let frame = harness.frame(UiInput::default());
    assert_eq!(frame.focused(), None);
    assert_eq!(frame.text("line-9"), Some("a"));
}
