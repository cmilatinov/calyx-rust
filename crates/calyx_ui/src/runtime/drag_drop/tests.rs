use crate::tests::{pointer, viewport};
use crate::*;

const HEIGHT: f32 = 40.0;

/// Rows "a", "b" and "c" of 200 by 40 points under each other, which carry and take
/// objects. "a" holds the button "inside". Under them is "assets", which takes only
/// assets, all of it in "all", which takes both.
#[derive(Default)]
struct Harness {
    runtime: UiRuntime,
    dialog: bool,
    without_a: bool,
}

impl Harness {
    fn frame(&mut self, input: UiInput) -> UiFrame {
        let sized = |element: Element| {
            element
                .width(UiLength::Px(200.0))
                .height(UiLength::Px(HEIGHT))
        };
        let object = |id: &str| {
            let row = sized(row().id(id).background(UiColor::WHITE));
            row.draggable("object", id).accept_drops(["object"])
        };
        let inside = button("").id("inside").width(UiLength::Px(20.0));
        let a = (!self.without_a).then(|| object("a").tooltip(text("tip")).child(inside));
        let assets = sized(row().id("assets").accept_drops(["asset"]));
        let dialog = self.dialog.then(|| Dialog::new("dialog").build());
        let root = column()
            .id("all")
            .height(UiLength::Px(250.0))
            .accept_drops(["object", "asset"])
            .children(a)
            .children([object("b"), object("c"), assets])
            .children(dialog);
        self.runtime.frame(
            &root,
            &UiContext::default(),
            viewport(400.0, 300.0),
            input,
            &Theme::default(),
        )
    }

    /// Presses "a" and drags it to `x` and `y`.
    fn drag_a(&mut self, x: f32, y: f32) -> UiFrame {
        self.frame(pointer(100.0, 20.0, false));
        self.frame(pointer(100.0, 20.0, true));
        self.frame(pointer(x, y, true))
    }
}

fn escape(mut input: UiInput) -> UiInput {
    input.keyboard.push(UiKeyboardEvent::Key(UiKey::Escape));
    input
}

/// The places of the white rows on screen.
fn rows(frame: &UiFrame) -> Vec<(UiPoint, u8)> {
    let fill = |command: &PaintCommand| match command {
        PaintCommand::FillRect { rect, color, .. } if color.r == 255 => Some((rect.min, color.a)),
        _ => None,
    };
    frame.paint_commands.iter().filter_map(fill).collect()
}

#[test]
fn the_target_learns_the_value_and_the_place_while_over_it_and_when_dropped() {
    let mut harness = Harness::default();
    let frame = harness.drag_a(50.0, 50.0);
    let (value, at) = frame.dragged_over("b").expect("a value over b");
    assert_eq!((value.kind.as_str(), value.value.as_str()), ("object", "a"));
    assert_eq!(at, UiPoint::new(0.25, 0.25));
    assert_eq!(frame.dropped_on("b"), None);
    assert_eq!(frame.hud_events().drag, frame.drag);

    let frame = harness.frame(pointer(50.0, 110.0, false));
    assert_eq!(frame.dragged_over("c"), None);
    let (value, at) = frame.dropped_on("c").expect("a value dropped on c");
    assert_eq!((value.value.as_str(), at), ("a", UiPoint::new(0.25, 0.75)));
    assert_eq!(frame.clicked_ids().count(), 0);
    assert_eq!(harness.frame(pointer(50.0, 110.0, false)).drag, None);
}

#[test]
fn an_element_of_another_kind_passes_the_value_to_the_one_around_it() {
    let mut harness = Harness::default();
    let frame = harness.drag_a(50.0, 130.0);
    assert_eq!(frame.dragged_over("assets"), None);
    assert!(frame.dragged_over("all").is_some());
}

#[test]
fn a_drop_on_the_source_or_outside_every_target_reaches_nothing() {
    let mut harness = Harness::default();
    harness.drag_a(50.0, 50.0);
    let frame = harness.frame(pointer(100.0, 30.0, true));
    assert_eq!(frame.drag.expect("a drag").target, None);
    let frame = harness.frame(pointer(100.0, 30.0, false));
    assert!(!frame.clicked("a"));
    assert_eq!(frame.drag.expect("a drag").target, None);

    harness.drag_a(50.0, 50.0);
    let frame = harness.frame(pointer(50.0, 280.0, false));
    let drag = frame.drag.expect("a drag");
    assert_eq!((drag.phase, drag.target), (DragPhase::Dropped, None));
}

#[test]
fn a_press_that_moves_less_than_four_points_is_a_click() {
    let mut harness = Harness::default();
    assert_eq!(harness.drag_a(102.0, 22.0).drag, None);
    let frame = harness.frame(pointer(102.0, 22.0, false));
    assert!(frame.clicked("a"));
    assert_eq!(frame.drag, None);
}

#[test]
fn a_slow_frame_can_hold_the_whole_drag() {
    let mut harness = Harness::default();
    let mut drag_a = |last: UiInput| {
        harness.frame(pointer(100.0, 20.0, false));
        harness.frame(pointer(100.0, 20.0, true));
        let frame = harness.frame(last);
        assert_eq!(harness.frame(pointer(100.0, 20.0, false)).drag, None);
        frame
    };
    let frame = drag_a(pointer(50.0, 50.0, false));
    let (value, at) = frame.dropped_on("b").expect("a value dropped on b");
    assert_eq!((value.value.as_str(), at), ("a", UiPoint::new(0.25, 0.25)));
    assert_eq!(frame.clicked_ids().count(), 0);
    assert_eq!(rows(&frame).len(), 3);

    // Over its source it goes nowhere, and that is no click either.
    let frame = drag_a(pointer(110.0, 20.0, false));
    let drag = frame.drag.as_ref().expect("a drag");
    assert_eq!((drag.phase, &drag.target), (DragPhase::Dropped, &None));
    assert_eq!(frame.clicked_ids().count(), 0);

    let frame = drag_a(pointer(102.0, 22.0, false));
    assert!(frame.clicked("a"));
    assert_eq!(frame.drag, None);

    let frame = drag_a(escape(pointer(50.0, 50.0, false)));
    let drag = frame.drag.as_ref().expect("a drag");
    assert_eq!((drag.phase, &drag.target), (DragPhase::Cancelled, &None));
    assert_eq!(frame.clicked_ids().count(), 0);
    assert!(frame.captured_focus_keys);
}

#[test]
fn escape_cancels_the_drag_also_in_the_frame_of_the_release() {
    let mut harness = Harness::default();
    harness.drag_a(50.0, 50.0);
    let frame = harness.frame(escape(pointer(50.0, 50.0, false)));
    let drag = frame.drag.as_ref().expect("a drag");
    assert_eq!((drag.phase, &drag.target), (DragPhase::Cancelled, &None));
    assert_eq!(frame.clicked_ids().count(), 0);
}

#[test]
fn a_press_on_a_button_inside_starts_no_drag() {
    let mut harness = Harness::default();
    harness.frame(pointer(10.0, 5.0, true));
    assert_eq!(harness.frame(pointer(50.0, 50.0, true)).drag, None);
}

#[test]
fn a_picture_follows_the_pointer_over_everything_else() {
    let mut harness = Harness::default();
    assert_eq!(rows(&harness.drag_a(102.0, 22.0)).len(), 3);
    let frame = harness.frame(pointer(150.0, 65.0, true));
    let rows_shown = rows(&frame);
    assert_eq!(rows_shown[3], (UiPoint::new(162.0, 87.0), 230));
    // The source may be gone by now, such as a row that was scrolled away.
    harness.without_a = true;
    let frame = harness.frame(pointer(160.0, 65.0, true));
    assert_eq!(rows(&frame)[2], (UiPoint::new(172.0, 87.0), 230));
    let frame = harness.frame(pointer(100.0, 60.0, false));
    assert_eq!(rows(&frame).len(), 2);
    assert!(frame.dropped_on("c").is_some());
}

/// The rectangle of the picture, which lies over everything else.
fn picture(frame: &UiFrame) -> UiRect {
    let mut commands = frame.paint_commands.iter();
    let clip = commands.find_map(|command| match command {
        PaintCommand::PushClip(rect) => Some(*rect),
        _ => None,
    });
    clip.expect("a picture")
}

#[test]
fn the_picture_is_as_wide_as_its_content_and_stays_in_the_view() {
    let mut runtime = UiRuntime::default();
    let mut frame = |id: &str, input| {
        let small = text("Rock").id("small").draggable("object", "");
        let large = text("Rock".repeat(50)).id("large").draggable("object", "");
        let sized = |element: Element| {
            let element = element.width(UiLength::Fill).height(UiLength::Px(20.0));
            element.padding(EdgeInsets::symmetric(8.0, 0.0))
        };
        let shown = if id == "small" { small } else { large };
        let (ui, theme) = (UiContext::default(), Theme::default());
        let root = column().width(UiLength::Px(400.0)).child(sized(shown));
        runtime.frame(&root, &ui, viewport(400.0, 300.0), input, &theme)
    };
    frame("small", pointer(50.0, 10.0, false));
    frame("small", pointer(50.0, 10.0, true));
    let shown = picture(&frame("small", pointer(100.0, 100.0, true)));
    assert_eq!(shown.min, UiPoint::new(112.0, 122.0));
    assert!(shown.width() > 16.0 && shown.width() < 100.0, "{shown:?}");
    assert_eq!(shown.height(), 20.0);
    // In the corner it moves left, and above the pointer.
    let corner = picture(&frame("small", pointer(395.0, 290.0, true)));
    assert_eq!(corner.max, UiPoint::new(400.0, 282.0));

    frame("large", pointer(50.0, 10.0, false));
    frame("large", pointer(50.0, 10.0, true));
    let shown = picture(&frame("large", pointer(100.0, 100.0, true)));
    assert_eq!(shown.width(), 240.0);
}

#[test]
fn an_element_can_give_another_picture_of_itself() {
    let mut runtime = UiRuntime::default();
    let mut frame = |input| {
        let element = text("Rock and its buttons").id("rock");
        let element = element.draggable("object", "").drag_picture(text("Rock"));
        let (ui, theme) = (UiContext::default(), Theme::default());
        runtime.frame(&element, &ui, viewport(400.0, 300.0), input, &theme)
    };
    frame(pointer(50.0, 10.0, false));
    frame(pointer(50.0, 10.0, true));
    let dragged = frame(pointer(100.0, 100.0, true));
    let texts = dragged.paint_commands.iter().filter_map(|it| match it {
        PaintCommand::Text(text) => Some(text.text.as_str()),
        _ => None,
    });
    assert_eq!(texts.collect::<Vec<_>>(), ["Rock and its buttons", "Rock"]);
}

#[test]
fn the_cursor_is_a_closed_hand_only_while_the_element_is_dragged() {
    let mut harness = Harness::default();
    assert_eq!(harness.drag_a(102.0, 22.0).cursor, None);
    let over_nothing = harness.frame(pointer(350.0, 280.0, true));
    assert_eq!(over_nothing.cursor, Some(UiCursor::Grabbing));
    let dropped = harness.frame(pointer(50.0, 50.0, false));
    assert_eq!(dropped.cursor, None);
}

#[test]
fn a_drag_brings_up_no_tooltip() {
    let mut harness = Harness::default();
    let mut resting = pointer(100.0, 20.0, false);
    resting.delta_time = 1.0;
    harness.frame(resting);
    harness.drag_a(110.0, 20.0);
    let mut resting = pointer(110.0, 20.0, true);
    resting.delta_time = 1.0;
    let frame = harness.frame(resting);
    assert!(frame.layout.find(&"a".into()).unwrap().tooltip.is_none());
}

#[test]
fn escape_cancels_the_drag_and_does_nothing_else() {
    let mut harness = Harness::default();
    harness.drag_a(50.0, 50.0);
    let frame = harness.frame(escape(pointer(50.0, 50.0, true)));
    let drag = frame.drag.as_ref().expect("a drag");
    assert_eq!((drag.phase, &drag.target), (DragPhase::Cancelled, &None));
    assert_eq!(rows(&frame).len(), 3);
    assert!(frame.captured_focus_keys);
    // Moving on with the button down starts nothing, and letting go neither clicks
    // nor drops.
    assert_eq!(harness.frame(pointer(100.0, 20.0, true)).drag, None);
    let frame = harness.frame(pointer(100.0, 20.0, false));
    assert_eq!((frame.clicked_ids().count(), frame.drag), (0, None));
    assert!(harness.drag_a(50.0, 50.0).dragged_over("b").is_some());
}

#[test]
fn a_dialog_that_opens_cancels_the_drag() {
    let mut harness = Harness::default();
    harness.drag_a(50.0, 50.0);
    harness.dialog = true;
    let frame = harness.frame(pointer(50.0, 50.0, false));
    let phase = frame.drag.expect("a drag").phase;
    assert_eq!(phase, DragPhase::Cancelled);
}

#[test]
fn a_drag_near_the_edge_of_a_list_scrolls_it() {
    let mut runtime = UiRuntime::default();
    let mut frame = |y: f32, down: bool| {
        let input = UiInput {
            delta_time: 0.1,
            ..pointer(50.0, y, down)
        };
        let (ui, theme) = (UiContext::default(), Theme::default());
        runtime.build_frame(&ui, viewport(400.0, 300.0), input, &theme, |ui| {
            let list = List::new("list", 20.0, 1_000).build(ui, |index| {
                let id = format!("row-{index}");
                let row = row().draggable("object", &id).accept_drops(["object"]);
                row.id(id)
            });
            list.width(UiLength::Px(200.0)).height(UiLength::Px(200.0))
        })
    };
    let offset = |frame: &UiFrame| frame.layout.scroll.as_ref().unwrap().offset;
    frame(10.0, false);
    frame(10.0, true);
    assert_eq!(offset(&frame(100.0, true)), 0.0);
    assert_eq!(offset(&frame(188.0, true)), 30.0);
    for _ in 0..50 {
        frame(200.0, true);
    }
    let scrolled = frame(100.0, true);
    assert_eq!(offset(&scrolled), 30.0 + 50.0 * 60.0);
    // The source is far out of view by now.
    assert!(scrolled.layout.find(&"row-0".into()).is_none());
    let dropped = frame(100.0, false);
    let (value, _) = dropped.dropped_on("row-156").expect("a drop");
    assert_eq!(value.value, "row-0");
    frame(100.0, true);
    frame(12.0, true);
    assert_eq!(offset(&frame(100.0, true)), 3_000.0);
}

#[test]
fn a_drag_is_cancelled_when_the_window_loses_the_focus() {
    let mut harness = Harness::default();
    assert!(harness.drag_a(50.0, 50.0).dragged_over("b").is_some());
    let frame = harness.frame(UiInput {
        pointer_cancelled: true,
        ..pointer(50.0, 50.0, false)
    });
    assert_eq!(frame.dropped_on("b"), None);
    let drag = frame.drag.expect("a drag");
    assert_eq!((drag.phase, drag.target), (DragPhase::Cancelled, None));
    assert_eq!(harness.frame(pointer(50.0, 50.0, false)).drag, None);
}
