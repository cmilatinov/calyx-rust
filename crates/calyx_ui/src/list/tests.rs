use std::cell::RefCell;

use crate::tests::viewport;
use crate::*;

const ROW: f32 = 20.0;
const OVER_ROWS: UiPoint = UiPoint { x: 50.0, y: 50.0 };

/// A list or a grid of buttons "row-0" and on at the origin, over the field "name".
struct Harness {
    runtime: UiRuntime,
    /// What each row shows, from which it has its id.
    rows: Vec<usize>,
    size: UiSize,
    min_cell_width: Option<f32>,
    stick_to_end: bool,
    motion: bool,
    fields: bool,
    /// The rows built in each build of the last frame.
    builds: Vec<Vec<usize>>,
}

impl Harness {
    fn new(rows: usize) -> Self {
        Self {
            runtime: UiRuntime::default(),
            rows: (0..rows).collect(),
            size: UiSize::new(200.0, 100.0),
            min_cell_width: None,
            stick_to_end: false,
            motion: false,
            fields: false,
            builds: Vec::new(),
        }
    }

    fn row(&self, row: usize) -> Element {
        let id = format!("row-{row}");
        let element = if self.fields {
            TextField::new(id, "").build()
        } else {
            button("row").id(id).tooltip(text("tip"))
        };
        if self.motion {
            let motion = Motion::new(Transition::new(1.0, Easing::Linear)).opacity(0.0);
            element.enter(motion).leave(motion)
        } else {
            element
        }
    }

    fn frame(&mut self, input: UiInput) -> UiFrame {
        let mut runtime = std::mem::take(&mut self.runtime);
        let builds = RefCell::new(Vec::new());
        let frame = runtime.build_frame(
            &UiContext::default(),
            viewport(400.0, 300.0),
            input,
            &Theme::default(),
            |ui| {
                let mut built = Vec::new();
                let count = self.rows.len();
                let list = match self.min_cell_width {
                    Some(width) => List::grid("list", width, ROW, count),
                    None => List::new("list", ROW, count),
                };
                let list = if self.stick_to_end {
                    list.stick_to_end()
                } else {
                    list
                };
                let list = list.build(ui, |index| {
                    built.push(index);
                    self.row(self.rows[index])
                });
                builds.borrow_mut().push(built);
                let list = list
                    .width(UiLength::Px(self.size.width))
                    .height(UiLength::Px(self.size.height));
                column().children([list, TextField::new("name", "").build()])
            },
        );
        self.builds = builds.into_inner();
        self.runtime = runtime;
        self.check_rows_in_view(&frame);
        frame
    }

    /// Every place in the list shows the row that belongs there, in every frame.
    fn check_rows_in_view(&self, frame: &UiFrame) {
        if self.min_cell_width.is_some() {
            return;
        }
        let area = frame.layout.find(&"list".into()).expect("the list");
        let scroll = area.scroll.as_ref().expect("what it shows");
        for y in 0..self.size.height as usize {
            let y = y as f32 + 0.5;
            let expected = self.rows.get(((y + scroll.offset) / ROW) as usize);
            let shown = area
                .children
                .iter()
                .find(|row| row.id.is_some() && row.rect.min.y <= y && y < row.rect.max.y);
            let shown = shown.and_then(|row| row.id.clone());
            assert_eq!(shown, expected.map(|row| format!("row-{row}").into()));
        }
    }

    fn wheel(&mut self, scroll: f32) -> UiFrame {
        self.frame(UiInput {
            scroll,
            ..at(OVER_ROWS, false)
        })
    }

    fn show(&mut self, row: usize) -> UiFrame {
        self.frame(show_row(row))
    }
}

fn at(point: UiPoint, pointer_down: bool) -> UiInput {
    UiInput {
        pointer_position: Some(point),
        pointer_down,
        ..Default::default()
    }
}

fn show_row(row: usize) -> UiInput {
    UiInput {
        scroll_requests: vec![ScrollRequest {
            list: "list".into(),
            row,
        }],
        ..Default::default()
    }
}

fn keys(keys: impl IntoIterator<Item = UiKey>) -> UiInput {
    UiInput {
        keyboard: keys.into_iter().map(UiKeyboardEvent::Key).collect(),
        ..Default::default()
    }
}

fn focus(id: &str) -> UiInput {
    UiInput {
        focus_request: Some(FocusRequest::Focus(id.into())),
        ..Default::default()
    }
}

fn offset(frame: &UiFrame) -> f32 {
    let list = frame.layout.find(&"list".into()).expect("the list");
    list.scroll.as_ref().expect("what it shows").offset
}

fn rect(frame: &UiFrame, id: &str) -> UiRect {
    let node = frame.layout.find(&id.into());
    node.unwrap_or_else(|| panic!("{id} is not built")).rect
}

#[test]
fn only_the_rows_in_view_and_two_at_each_end_are_built() {
    let mut harness = Harness::new(10_000);
    let first = harness.wheel(0.0);
    assert_eq!(harness.builds, [vec![], (0..7).collect()]);
    let list = first.layout.find(&"list".into()).unwrap();
    let scroll = list.scroll.as_ref().unwrap();
    assert_eq!(scroll.content_height, 200_000.0);

    harness.wheel(0.0);
    assert_eq!(harness.builds, [(0..7).collect::<Vec<_>>()]);

    harness.wheel(-1_010.0);
    assert_eq!(harness.builds[1], (48..58).collect::<Vec<_>>());
    harness.wheel(0.0);
    assert_eq!(harness.builds, [(48..58).collect::<Vec<_>>()]);
}

#[test]
fn a_short_scroll_needs_no_second_build() {
    let mut harness = Harness::new(100);
    harness.wheel(0.0);
    harness.wheel(-30.0);
    assert_eq!(harness.builds.len(), 1);
}

#[test]
fn a_list_that_resizes_shrinks_or_jumps_shows_the_right_rows_at_once() {
    let mut harness = Harness::new(10_000);
    harness.wheel(0.0);
    harness.size.height = 260.0;
    harness.wheel(0.0);
    harness.wheel(-1_000_000.0);
    harness.rows.truncate(30);
    assert_eq!(offset(&harness.wheel(0.0)), 340.0);
    harness.rows.truncate(3);
    assert_eq!(offset(&harness.wheel(0.0)), 0.0);
    harness.rows.clear();
    harness.wheel(0.0);
    harness.rows = (0..500).collect();
    harness.wheel(0.0);
    // The bar takes the list to its middle.
    harness.frame(at(UiPoint::new(198.0, 140.0), true));
    let frame = harness.frame(at(UiPoint::new(198.0, 141.0), true));
    assert!(offset(&frame) > 4_000.0);
}

#[test]
fn a_list_that_sticks_to_its_end_shows_the_last_rows() {
    let mut harness = Harness::new(1_000);
    harness.stick_to_end = true;
    assert_eq!(offset(&harness.wheel(0.0)), 19_900.0);
    harness.rows.extend(1_000..1_200);
    assert_eq!(offset(&harness.wheel(0.0)), 23_900.0);
    harness.wheel(50.0);
    harness.rows.push(1_200);
    assert_eq!(offset(&harness.wheel(0.0)), 23_850.0);
}

#[test]
fn a_grid_has_as_many_columns_as_fit() {
    let mut harness = Harness::new(1_000);
    harness.min_cell_width = Some(60.0);
    let frame = harness.wheel(0.0);
    // Three columns in five lines, and two lines below. The bar takes 10 points.
    assert_eq!(harness.builds.last().unwrap().len(), 21);
    assert_eq!(rect(&frame, "row-4").min, UiPoint::new(190.0 / 3.0, 20.0));

    harness.size.width = 130.0;
    let frame = harness.wheel(0.0);
    assert_eq!(rect(&frame, "row-3").min, UiPoint::new(60.0, 20.0));

    let frame = harness.show(999);
    assert_eq!(rect(&frame, "row-999").max.y, 100.0);

    // A line that is not full has cells as wide as the others.
    harness.rows.push(1_000);
    let frame = harness.show(1_000);
    assert_eq!(rect(&frame, "row-1000").width(), 60.0);

    harness.size.width = 20.0;
    let frame = harness.show(0);
    assert_eq!(rect(&frame, "row-0").width(), 10.0);
}

#[test]
fn rows_end_before_the_bar_while_it_shows() {
    let mut harness = Harness::new(1_000);
    for scroll in [0.0, -30.0, -5_000.0, -1_000_000.0] {
        let frame = harness.wheel(scroll);
        let row = (offset(&frame) / ROW) as usize;
        assert_eq!(rect(&frame, &format!("row-{row}")).width(), 190.0);
    }
    harness.rows.truncate(5);
    assert_eq!(rect(&harness.wheel(0.0), "row-0").width(), 200.0);

    // Two columns fit where no bar shows, and one beside a bar.
    let mut harness = Harness::new(10);
    harness.min_cell_width = Some(98.0);
    assert_eq!(rect(&harness.wheel(0.0), "row-0").width(), 100.0);
    harness.rows.push(10);
    assert_eq!(rect(&harness.wheel(0.0), "row-0").width(), 190.0);
}

#[test]
fn a_list_in_a_dialog_builds_its_rows() {
    let mut runtime = UiRuntime::default();
    let (ui, theme) = (UiContext::default(), Theme::default());
    let input = UiInput::default();
    let frame = runtime.build_frame(&ui, viewport(400.0, 300.0), input, &theme, |ui| {
        let list =
            List::new("list", ROW, 100).build(ui, |index| button("row").id(format!("row-{index}")));
        let list = list.width(UiLength::Px(100.0)).height(UiLength::Px(100.0));
        column().child(Dialog::new("dialog").build().child(list))
    });
    assert!(frame.layout.find(&"row-4".into()).is_some());
}

#[test]
fn gaps_lie_between_rows_and_not_after_the_last() {
    let ui = UiContext::default();
    let mut runtime = UiRuntime::default();
    let mut frame = |input| {
        let theme = Theme::default();
        runtime.build_frame(&ui, viewport(400.0, 300.0), input, &theme, |ui| {
            let list = List::new("list", ROW, 50).gap(5.0);
            let list = list.build(ui, |index| button("row").id(format!("row-{index}")));
            list.width(UiLength::Px(200.0)).height(UiLength::Px(100.0))
        })
    };
    assert_eq!(rect(&frame(UiInput::default()), "row-1").min.y, 25.0);
    let last = frame(show_row(49));
    assert_eq!(rect(&last, "row-49").max.y, 100.0);
    assert_eq!(offset(&last), 50.0 * 25.0 - 5.0 - 100.0);
}

#[test]
fn the_game_brings_a_row_into_view_and_can_focus_it_at_once() {
    let mut harness = Harness::new(10_000);
    harness.wheel(0.0);
    let frame = harness.show(5_000);
    assert_eq!(rect(&frame, "row-5000").max.y, 100.0);
    // One in view stays where it is, and one above comes to the top.
    let before = offset(&frame);
    assert_eq!(offset(&harness.show(4_998)), before);
    assert_eq!(rect(&harness.show(4_000), "row-4000").min.y, 0.0);

    let frame = harness.frame(UiInput {
        focus_request: Some(FocusRequest::Focus("row-9000".into())),
        ..show_row(9_000)
    });
    assert_eq!(frame.focused(), Some(&"row-9000".into()));

    let frame = harness.show(1_000_000);
    assert_eq!(rect(&frame, "row-9999").max.y, 100.0);
    // Also in the first frame of the list.
    let frame = Harness::new(10_000).show(700);
    assert_eq!(rect(&frame, "row-700").max.y, 100.0);
}

#[test]
fn tab_goes_on_past_the_last_row_in_view() {
    let mut harness = Harness::new(1_000);
    harness.frame(UiInput::default());
    for row in 0..40 {
        let frame = harness.frame(keys([UiKey::Tab]));
        assert_eq!(frame.focused(), Some(&format!("row-{row}").into()));
        let row = rect(&frame, &format!("row-{row}"));
        assert!(row.min.y >= 0.0 && row.max.y <= 100.0, "{row:?}");
    }
    // Two in one frame.
    let frame = harness.frame(keys([UiKey::Tab, UiKey::Tab]));
    assert_eq!(frame.focused(), Some(&"row-41".into()));
    for row in (30..41).rev() {
        let frame = harness.frame(keys([UiKey::ShiftTab]));
        assert_eq!(frame.focused(), Some(&format!("row-{row}").into()));
    }
}

#[test]
fn tab_from_outside_goes_to_the_nearest_built_row() {
    let mut harness = Harness::new(1_000);
    harness.wheel(-1_000.0);
    // The rows 50 to 54 are in view.
    harness.frame(focus("name"));
    let frame = harness.frame(keys([UiKey::ShiftTab]));
    assert_eq!(frame.focused(), Some(&"row-56".into()));
    harness.show(50);
    harness.frame(focus("name"));
    // With nothing before the list, Tab wraps around to it.
    let frame = harness.frame(keys([UiKey::Tab]));
    assert_eq!(frame.focused(), Some(&"row-48".into()));
}

#[test]
fn a_gamepad_goes_on_past_the_last_row_in_view() {
    use crate::gamepad::{GamepadButton, GamepadFrame, GamepadState};
    let mut harness = Harness::new(1_000);
    harness.frame(focus("row-0"));
    let mut gamepad = GamepadFrame::default();
    for row in 1..20 {
        for pressed in [true, false] {
            let mut state = GamepadState::default();
            state.set_button(GamepadButton::DPadDown, pressed);
            gamepad.advance(state);
            harness.frame(UiInput {
                gamepad,
                ..Default::default()
            });
        }
        let focused = harness.runtime.state.focused.clone();
        assert_eq!(focused, Some(format!("row-{row}").into()));
    }
}

#[test]
fn rows_take_clicks_right_clicks_and_tooltips_where_they_show() {
    let mut harness = Harness::new(1_000);
    harness.wheel(-2_000.0);
    harness.frame(at(OVER_ROWS, true));
    assert!(harness.frame(at(OVER_ROWS, false)).clicked("row-102"));

    let mut right = at(OVER_ROWS, false);
    right.secondary_down = true;
    harness.frame(right);
    let frame = harness.frame(at(OVER_ROWS, false));
    assert_eq!(frame.right_clicked("row-102"), Some(OVER_ROWS));

    let frame = harness.frame(UiInput {
        delta_time: 1.0,
        ..at(OVER_ROWS, false)
    });
    let row = frame.layout.find(&"row-102".into()).unwrap();
    assert!(row.tooltip.is_some());
}

#[test]
fn a_field_scrolled_out_of_view_reports_its_text_and_gives_up_focus() {
    let mut harness = Harness::new(1_000);
    harness.fields = true;
    let type_a = |harness: &mut Harness| {
        harness.frame(focus("row-1"));
        harness.frame(UiInput {
            keyboard: vec![UiKeyboardEvent::Text("a".into())],
            ..Default::default()
        });
    };
    type_a(&mut harness);
    // Half of the row still shows.
    let frame = harness.wheel(-25.0);
    assert_eq!(frame.focused(), Some(&"row-1".into()));
    let frame = harness.wheel(-500.0);
    assert_eq!(frame.focused(), None);
    assert_eq!(frame.text("row-1"), Some("a"));
    assert_eq!(harness.wheel(0.0).text("row-1"), None);

    harness.show(0);
    type_a(&mut harness);
    let frame = harness.show(500);
    assert_eq!(frame.focused(), None);
    assert_eq!(frame.text("row-1"), Some("a"));
}

/// How opaque the button `row` is on screen, with anything it is still fading in or
/// out.
fn opacity(frame: &UiFrame, row: &str) -> Option<u8> {
    fill_at(frame, rect(frame, row))
}

/// How opaque what fills exactly `place` is.
fn fill_at(frame: &UiFrame, place: UiRect) -> Option<u8> {
    let fill = |command: &PaintCommand| match command {
        PaintCommand::FillRect { rect, color, .. } => Some((*rect, color.a)),
        _ => None,
    };
    let mut fills = frame.paint_commands.iter().filter_map(fill);
    let found = fills.find(|(rect, _)| *rect == place);
    found.map(|(_, alpha)| alpha)
}

fn step(delta_time: f32) -> UiInput {
    UiInput {
        delta_time,
        ..Default::default()
    }
}

#[test]
fn rows_scrolled_into_view_do_not_play_their_way_in() {
    let mut harness = Harness::new(100);
    harness.motion = true;
    // The list itself just entered.
    assert_eq!(opacity(&harness.frame(step(0.0)), "row-1"), Some(0));
    assert_eq!(opacity(&harness.frame(step(2.0)), "row-1"), Some(255));
    let frame = harness.wheel(-1_000.0);
    assert_eq!(opacity(&frame, "row-52"), Some(255));
    // A new row between others does enter.
    harness.rows.insert(52, 500);
    assert_eq!(opacity(&harness.frame(step(0.0)), "row-500"), Some(0));
    assert_eq!(opacity(&harness.frame(step(0.0)), "row-51"), Some(255));
}

#[test]
fn a_row_scrolled_away_and_back_shows_at_rest_at_once() {
    let mut harness = Harness::new(100);
    harness.motion = true;
    harness.frame(step(0.0));
    harness.frame(step(2.0));
    harness.wheel(-1_000.0);
    harness.frame(step(0.5));
    let frame = harness.wheel(1_000.0);
    assert_eq!(opacity(&frame, "row-1"), Some(255));

    // Rows that others pushed out of view leave, as removed ones do, until they are
    // scrolled into view.
    harness.rows.splice(0..0, 500..510);
    harness.frame(step(0.5));
    let frame = harness.show(12);
    assert_eq!(opacity(&frame, "row-1"), Some(255));
}

#[test]
fn a_removed_row_plays_its_way_out_and_one_scrolled_away_does_not() {
    let mut harness = Harness::new(5);
    harness.motion = true;
    harness.frame(step(0.0));
    let place = rect(&harness.frame(step(2.0)), "row-4");
    harness.rows.truncate(4);
    let half = fill_at(&harness.frame(step(0.5)), place).expect("the removed row");
    assert!((120..135).contains(&half), "{half}");

    // What is in a row leaves by itself when the row does not, over the whole HUD.
    let mut runtime = UiRuntime::default();
    let mut icons = |input| {
        let (ui, theme) = (UiContext::default(), Theme::default());
        let frame = runtime.build_frame(&ui, viewport(400.0, 300.0), input, &theme, |ui| {
            let list = List::new("list", ROW, 1_000).build(ui, |index| {
                let fade = Motion::new(Transition::new(1.0, Easing::Linear)).opacity(0.0);
                let icon = sized_box().background(UiColor::WHITE).leave(fade);
                let icon = icon.width(UiLength::Px(20.0)).height(UiLength::Px(ROW));
                let icon = icon.id(format!("icon-{index}"));
                row().id(format!("row-{index}")).child(icon)
            });
            list.width(UiLength::Px(200.0)).height(UiLength::Px(100.0))
        });
        let is_icon = |command: &&PaintCommand| {
            matches!(command, PaintCommand::FillRect { color, .. }
                if (color.r, color.g, color.b) == (255, 255, 255))
        };
        frame.paint_commands.iter().filter(is_icon).count()
    };
    icons(step(0.0));
    let after_jump = icons(show_row(500));
    assert_eq!(after_jump, icons(step(2.0)));
}

#[test]
fn a_field_reports_its_text_whatever_takes_its_row_out_of_view() {
    // Types "a" into the field of `row`, and returns the frame after `change`.
    let after = |row: &str, change: &dyn Fn(&mut Harness) -> UiInput| {
        let mut harness = Harness::new(1_000);
        harness.fields = true;
        harness.stick_to_end = row == "row-999";
        harness.frame(focus(row));
        harness.frame(UiInput {
            keyboard: vec![UiKeyboardEvent::Text("a".into())],
            ..Default::default()
        });
        let input = change(&mut harness);
        let frame = harness.frame(input);
        assert_eq!(frame.focused(), None);
        assert_eq!(frame.text(row), Some("a"));
        assert_eq!(harness.frame(UiInput::default()).text(row), None);
    };
    // One new row at the end hides the first row in view, and many leave none of the
    // old ones built.
    for new in [6, 500] {
        after("row-999", &move |harness| {
            harness.rows.extend(1_000..1_000 + new);
            UiInput::default()
        });
    }
    // Others come before it.
    after("row-4", &|harness| {
        harness.rows.splice(0..0, 2_000..2_001);
        UiInput::default()
    });
    after("row-4", &|harness| {
        harness.rows.splice(0..0, 2_000..2_100);
        UiInput::default()
    });
    after("row-4", &|harness| {
        harness.rows.truncate(4);
        UiInput::default()
    });
    for height in [70.0, 20.0, 0.0] {
        after("row-4", &move |harness| {
            harness.size.height = height;
            UiInput::default()
        });
    }
    after("row-4", &|_| show_row(500));
    after("row-4", &|_| show_row(10));
}

#[test]
fn a_field_in_a_list_that_follows_its_end_keeps_focus_while_another_area_scrolls() {
    let mut runtime = UiRuntime::default();
    let mut frame = |rows: usize, input| {
        let (ui, theme) = (UiContext::default(), Theme::default());
        runtime.build_frame(&ui, viewport(400.0, 300.0), input, &theme, |ui| {
            let sized = |list: Element| list.width(UiLength::Px(200.0)).height(UiLength::Px(100.0));
            let fields = List::new("fields", ROW, rows).stick_to_end();
            // The last row is always the field.
            let fields = fields.build(ui, |index| {
                let id = format!("field-{}", rows - 1 - index);
                TextField::new(id, "").build()
            });
            let other = List::new("list", ROW, 100).build(ui, |_| text("row"));
            column().children([sized(other), sized(fields)])
        })
    };
    frame(100, UiInput::default());
    // The list is now at a place the player scrolled it to.
    let over_fields = UiPoint::new(50.0, 150.0);
    for scroll in [50.0, -50.0] {
        frame(
            100,
            UiInput {
                scroll,
                ..at(over_fields, false)
            },
        );
    }
    frame(100, focus("field-0"));
    frame(200, UiInput::default());
    let scrolled = frame(
        200,
        UiInput {
            scroll: -50.0,
            ..at(OVER_ROWS, false)
        },
    );
    assert_eq!(offset(&scrolled), 50.0);
    assert_eq!(scrolled.focused(), Some(&"field-0".into()));
}

#[test]
fn a_field_the_game_removes_with_its_list_reports_nothing() {
    let mut runtime = UiRuntime::default();
    let mut frame = |shown: bool, input| {
        let (ui, theme) = (UiContext::default(), Theme::default());
        runtime.build_frame(&ui, viewport(400.0, 300.0), input, &theme, |ui| {
            let list = List::new("list", ROW, 3).build(ui, |index| {
                TextField::new(format!("row-{index}"), "").build()
            });
            let list = list.width(UiLength::Px(200.0)).height(UiLength::Px(100.0));
            column().children(shown.then_some(list))
        })
    };
    frame(true, UiInput::default());
    assert_eq!(frame(true, focus("row-1")).text("row-1"), Some(""));
    assert_eq!(frame(false, UiInput::default()).text("row-1"), None);
}
