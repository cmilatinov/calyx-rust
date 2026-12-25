use super::*;
use crate::tests::hud::{focus, key, pointer, rect, shown_text, typed, Hud};
use crate::*;

const Y: f32 = 10.0;

fn hud() -> Hud {
    Hud::new(Theme::default(), UiSize::new(400.0, 300.0))
}

fn built(field: NumberField) -> Element {
    row()
        .child(field.build().width(UiLength::Px(100.0)))
        .child(button("Other").id("other"))
}

fn speed(value: f64) -> Element {
    built(NumberField::new("speed", value).range(0.0..=20.0).step(0.5))
}

fn shifted(x: f32) -> UiInput {
    UiInput {
        shift_down: true,
        ..pointer(x, Y, true)
    }
}

/// Edits the text of the number in `root`.
fn click(hud: &mut Hud, root: &Element) -> UiFrame {
    hud.click(root, 50.0, Y)
}

#[test]
fn a_number_shows_only_the_decimals_it_needs() {
    for (value, decimals, shown) in [
        (12.0, 2, "12"),
        (12.5, 2, "12.5"),
        (1.0 / 3.0, 3, "0.333"),
        (-0.001, 2, "0"),
        (1200.0, 0, "1200"),
        (100.0, 1, "100"),
    ] {
        assert_eq!(format_number(value, decimals), shown);
    }
}

#[test]
fn dragging_changes_the_number_by_steps_and_ends_at_the_release() {
    let mut hud = hud();
    let root = speed(5.0);
    let press = hud.point(&root, 50.0, Y, true);
    assert_eq!((press.number("speed"), press.focused()), (None, None));
    assert_eq!(
        hud.frame(&root, pointer(52.0, Y, true)).number("speed"),
        None
    );
    // Three points start the drag, and two are a step.
    let moved = hud.frame(&root, pointer(57.0, Y, true));
    assert_eq!(moved.number("speed"), Some(6.0));
    assert!(!moved.edit_ended("speed"));
    // The game stored it, and the pointer rests.
    let root = speed(6.0);
    assert_eq!(
        hud.frame(&root, pointer(57.0, Y, true)).number("speed"),
        None
    );
    let left = hud.frame(&root, pointer(45.0, Y, true));
    assert_eq!(left.number("speed"), Some(3.0));
    let root = speed(3.0);
    let released = hud.frame(&root, pointer(43.0, Y, false));
    assert_eq!(released.number("speed"), Some(2.5));
    assert!(released.edit_ended("speed"));
    assert_eq!(released.focused(), None);
    let after = hud.frame(&speed(2.5), pointer(90.0, Y, false));
    assert_eq!(after.number("speed"), None);
    assert!(!after.edit_ended("speed"));
}

#[test]
fn shift_makes_the_steps_ten_times_finer_from_where_the_number_is() {
    let mut hud = hud();
    let root = built(NumberField::new("speed", 5.0).step(0.5));
    hud.point(&root, 50.0, Y, true);
    let coarse = hud.frame(&root, pointer(57.0, Y, true));
    assert_eq!(coarse.number("speed"), Some(6.0));
    let root = built(NumberField::new("speed", 6.0).step(0.5));
    let fine = hud.frame(&root, shifted(61.0));
    assert_eq!(fine.number("speed"), Some(6.1));
}

#[test]
fn a_number_stops_at_its_limits_and_turns_back_at_once() {
    let mut hud = hud();
    let root = speed(19.0);
    hud.point(&root, 50.0, Y, true);
    let end = hud.frame(&root, pointer(300.0, Y, true));
    assert_eq!(end.number("speed"), Some(20.0));
    let back = hud.frame(&speed(20.0), pointer(298.0, Y, true));
    assert_eq!(back.number("speed"), Some(19.5));
}

#[test]
fn a_click_selects_the_number_and_typing_replaces_it() {
    let mut hud = hud();
    let root = speed(5.0);
    let clicked = click(&mut hud, &root);
    assert_eq!(clicked.focused(), Some(&"speed".into()));
    assert!(clicked.captured_keyboard);
    hud.frame(&root, typed("7.25"));
    let entered = hud.frame(&root, key(UiKey::Enter));
    assert_eq!(entered.number("speed"), Some(7.25));
    assert!(entered.edit_ended("speed"));
    assert_eq!(entered.focused(), None);
}

#[test]
fn a_press_elsewhere_takes_the_typed_number_over_within_the_limits() {
    let mut hud = hud();
    let root = speed(5.0);
    click(&mut hud, &root);
    let typing = hud.frame(&root, typed("99"));
    assert_eq!(typing.number("speed"), None);
    let pressed = hud.point(&root, 390.0, 290.0, true);
    assert_eq!(pressed.number("speed"), Some(20.0));
    assert!(pressed.edit_ended("speed"));
}

#[test]
fn text_that_is_no_number_leaves_the_value() {
    for text in ["fast", "", "1.2.3", "inf", "NaN"] {
        let mut hud = hud();
        let root = speed(5.0);
        click(&mut hud, &root);
        hud.frame(&root, key(UiKey::Backspace));
        if !text.is_empty() {
            hud.frame(&root, typed(text));
        }
        let entered = hud.frame(&root, key(UiKey::Enter));
        assert_eq!(entered.number("speed"), None, "{text}");
        assert!(!entered.edit_ended("speed"));
        assert_eq!(shown_text(&entered, "speed"), "5");
    }
}

#[test]
fn an_edit_that_changes_nothing_reports_nothing() {
    let mut hud = hud();
    // The field shows less of the number than it has.
    let root = built(NumberField::new("speed", 1.23456));
    click(&mut hud, &root);
    let entered = hud.frame(&root, key(UiKey::Enter));
    assert_eq!(entered.number("speed"), None);
    assert!(!entered.edit_ended("speed"));
}

/// The frame with `input` of a list of number fields under `above` other rows. Every
/// field holds 1 but `first`, which holds `value`.
fn list_frame(runtime: &mut UiRuntime, above: usize, value: f64, input: UiInput) -> UiFrame {
    let view = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(200.0, 100.0));
    let (ui, theme) = (UiContext::default(), Theme::default());
    runtime.build_frame(&ui, view, input, &theme, |ui| {
        let rows = List::new("list", 25.0, above + 1_000);
        let rows = rows.build(ui, |index| match index.checked_sub(above) {
            None => text("other"),
            Some(0) => NumberField::new("first", value).build(),
            Some(field) => NumberField::new(format!("field-{field}"), 1.0).build(),
        });
        rows.width(UiLength::Fill).height(UiLength::Fill)
    })
}

#[test]
fn a_number_typed_in_a_list_counts_when_its_row_is_no_longer_built() {
    let scrolled = UiInput {
        pointer_position: Some(UiPoint::new(50.0, 80.0)),
        scroll: -5_000.0,
        ..Default::default()
    };
    // New rows push it away, or the player scrolls.
    for (above, input) in [(500, UiInput::default()), (0, scrolled)] {
        let mut runtime = UiRuntime::default();
        let mut frame = |above, input| list_frame(&mut runtime, above, 1.0, input);
        frame(0, UiInput::default());
        frame(0, focus("first"));
        frame(0, typed("25"));
        let left = frame(above, input);
        assert!(left.layout.find(&"first".into()).is_none());
        assert_eq!((left.number("first"), left.focused()), (Some(25.0), None));
        assert!(left.edit_ended("first"));
        let after = frame(above, UiInput::default());
        assert_eq!(
            (after.number("first"), after.edit_ended("first")),
            (None, false)
        );
    }
}

#[test]
fn a_drag_in_a_list_ends_when_its_row_is_scrolled_away() {
    let mut runtime = UiRuntime::default();
    let mut frame = |value, input| list_frame(&mut runtime, 0, value, input);
    frame(1.0, pointer(50.0, 10.0, false));
    frame(1.0, pointer(50.0, 10.0, true));
    let dragged = frame(1.0, pointer(73.0, 10.0, true)).number("first");
    assert_eq!(dragged, Some(2.0));
    let away = UiInput {
        scroll: -5_000.0,
        ..pointer(73.0, 10.0, true)
    };
    frame(2.0, away);
    let ended = frame(2.0, pointer(93.0, 10.0, true));
    assert!(ended.edit_ended("first"));
    // The field that is now under the pointer stays as it is.
    assert!(ended.responses.values().all(|it| it.number.is_none()));
    let released = frame(2.0, pointer(93.0, 10.0, false));
    assert!(!released.edit_ended("first"));
}

#[test]
fn escape_drops_the_typed_text() {
    let mut hud = hud();
    let root = speed(5.0);
    click(&mut hud, &root);
    hud.frame(&root, typed("9"));
    let escaped = hud.frame(&root, key(UiKey::Escape));
    assert_eq!((escaped.number("speed"), escaped.focused()), (None, None));
    assert_eq!(shown_text(&escaped, "speed"), "5");
}

#[test]
fn escape_takes_a_drag_back() {
    let mut hud = hud();
    let root = speed(5.0);
    hud.point(&root, 50.0, Y, true);
    hud.frame(&root, pointer(57.0, Y, true));
    let root = speed(6.0);
    let input = UiInput {
        pointer_position: Some(UiPoint::new(57.0, Y)),
        pointer_down: true,
        ..key(UiKey::Escape)
    };
    let escaped = hud.frame(&root, input);
    assert_eq!(escaped.number("speed"), Some(5.0));
    assert!(escaped.edit_ended("speed") && escaped.captured_focus_keys);
    let after = hud.frame(&speed(5.0), pointer(90.0, Y, true));
    assert_eq!(after.number("speed"), None);
}

#[test]
fn a_field_that_leaves_while_it_is_dragged_ends_its_edit() {
    let mut hud = hud();
    let root = speed(5.0);
    hud.point(&root, 50.0, Y, true);
    hud.frame(&root, pointer(57.0, Y, true));
    let gone = hud.frame(&container(), pointer(60.0, Y, true));
    assert!(gone.edit_ended("speed"));
    assert_eq!(gone.number("speed"), None);
}

#[test]
fn a_disabled_field_does_not_move() {
    let mut hud = hud();
    let root = container().child(NumberField::new("speed", 5.0).build().disabled(true));
    hud.point(&root, 10.0, Y, true);
    let frame = hud.frame(&root, pointer(50.0, Y, true));
    assert_eq!(frame.number("speed"), None);
}

#[test]
fn tab_selects_the_number_and_the_box_has_the_ring() {
    let mut hud = hud();
    let field = NumberField::new("speed", 5.0).leading(text("X"));
    let root = built(field);
    let frame = hud.frame(&root, focus("speed"));
    hud.frame(&root, typed("8"));
    let left = hud.frame(&root, key(UiKey::Tab));
    assert_eq!(left.number("speed"), Some(8.0));
    assert!(left.edit_ended("speed"));
    // One border goes around the letter and the number.
    let ring = hud.theme.colors.ring;
    let field = rect(&frame, "speed");
    let rings = frame
        .paint_commands
        .iter()
        .filter_map(|command| match command {
            PaintCommand::StrokeRect { rect, border, .. } if border.color == ring => Some(*rect),
            _ => None,
        });
    let rings: Vec<_> = rings.collect();
    assert!(!rings.is_empty() && rings.iter().all(|ring| ring.width() >= field.width()));
}

#[test]
fn the_pointer_shows_that_a_number_can_be_dragged_until_its_text_is_edited() {
    let mut hud = hud();
    let root = speed(5.0);
    let over = hud.point(&root, 50.0, Y, false);
    assert_eq!(over.cursor, Some(UiCursor::ResizeHorizontal));
    click(&mut hud, &root);
    let editing = hud.frame(&root, pointer(50.0, Y, false));
    assert_eq!(editing.cursor, Some(UiCursor::Text));
}
