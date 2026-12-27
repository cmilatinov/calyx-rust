use super::*;
use crate::gamepad::{GamepadButton, GamepadFrame, GamepadState, GamepadStickAxis};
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
    built(
        NumberField::new("speed", value)
            .range(0.0..=20.0)
            .step(0.25)
            .decimals(3),
    )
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
    for (value, decimals, min_decimals, shown) in [
        (12.0, 2, 0, "12"),
        (12.5, 2, 0, "12.5"),
        (1.0 / 3.0, 3, 0, "0.333"),
        (-0.001, 2, 0, "0"),
        (1200.0, 0, 0, "1200"),
        (100.0, 1, 0, "100"),
        (100.0, 2, 1, "100.0"),
        (4.25, 3, 1, "4.25"),
        (-0.001, 2, 2, "0.00"),
        (-0.25, 2, 1, "-0.25"),
    ] {
        let format = NumberFormat {
            decimals,
            min_decimals,
            unit: "",
        };
        assert_eq!(format.text(value), shown);
    }
}

#[test]
fn a_unit_shows_after_the_number_but_not_in_what_is_edited() {
    for (unit, shown) in [("°", "70°"), ("ms", "70 ms"), ("%", "70%")] {
        let mut hud = hud();
        let root = built(NumberField::new("speed", 70.0).unit(unit));
        let frame = hud.point(&root, 50.0, Y, false);
        assert_eq!(shown_text(&frame, "speed"), shown);
        let clicked = click(&mut hud, &root);
        assert_eq!(shown_text(&clicked, "speed"), "70");
    }
}

#[test]
fn a_number_is_typed_with_and_without_its_unit() {
    let field = |unit| built(NumberField::new("speed", 5.0).unit(unit));
    for (unit, text, number) in [
        ("°", "90", Some(90.0)),
        ("°", "90°", Some(90.0)),
        ("ms", " 90 ms ", Some(90.0)),
        ("ms", "90ms", Some(90.0)),
        ("ms", "90°", None),
        ("ms", "ms", None),
    ] {
        let mut hud = hud();
        click(&mut hud, &field(unit));
        hud.frame(&field(unit), typed(text));
        let entered = hud.frame(&field(unit), key(UiKey::Enter));
        assert_eq!(entered.number("speed"), number, "{text} in {unit}");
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
    // Three points start the drag, and each one after that is a step.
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
    let root = built(NumberField::new("speed", 5.0).step(0.25));
    hud.point(&root, 50.0, Y, true);
    let coarse = hud.frame(&root, pointer(57.0, Y, true));
    assert_eq!(coarse.number("speed"), Some(6.0));
    let root = built(NumberField::new("speed", 6.0).step(0.25));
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

#[test]
fn a_drag_against_a_limit_has_no_end() {
    let mut hud = hud();
    let root = speed(20.0);
    hud.point(&root, 50.0, Y, true);
    assert_eq!(
        hud.frame(&root, pointer(90.0, Y, true)).number("speed"),
        None
    );
    let released = hud.frame(&root, pointer(95.0, Y, false));
    assert!(!released.edit_ended("speed"));
    assert_eq!(released.focused(), None);
    hud.point(&root, 50.0, Y, true);
    hud.frame(&root, pointer(90.0, Y, true));
    let escape = UiInput {
        pointer_position: Some(UiPoint::new(90.0, Y)),
        pointer_down: true,
        ..key(UiKey::Escape)
    };
    assert!(!hud.frame(&root, escape).edit_ended("speed"));
}

#[test]
fn a_drag_that_comes_back_to_its_start_ends() {
    let mut hud = hud();
    let root = speed(5.0);
    hud.point(&root, 50.0, Y, true);
    let away = hud.frame(&root, pointer(57.0, Y, true));
    assert_eq!(away.number("speed"), Some(6.0));
    let back = hud.frame(&speed(6.0), pointer(53.0, Y, true));
    assert_eq!(back.number("speed"), Some(5.0));
    assert!(hud
        .frame(&root, pointer(53.0, Y, false))
        .edit_ended("speed"));
}

#[test]
fn a_typed_number_that_is_the_same_has_no_end() {
    for (value, text) in [(20.0, "99"), (5.0, "5.0")] {
        let mut hud = hud();
        let root = speed(value);
        click(&mut hud, &root);
        hud.frame(&root, typed(text));
        let entered = hud.frame(&root, key(UiKey::Enter));
        assert_eq!(entered.number("speed"), None, "{text}");
        assert!(!entered.edit_ended("speed"), "{text}");
    }
}

#[test]
fn steps_that_change_nothing_have_no_end() {
    let mut hud = hud();
    let root = speed(20.0);
    hud.frame(&root, focus("speed"));
    let up = hud.frame(&root, key(UiKey::ArrowUp));
    assert_eq!((up.number("speed"), up.edit_ended("speed")), (None, false));
    let there_and_back = UiInput {
        keyboard: [UiKey::ArrowDown, UiKey::ArrowUp]
            .map(UiKeyboardEvent::Key)
            .into(),
        ..Default::default()
    };
    let back = hud.frame(&root, there_and_back);
    assert_eq!(back.number("speed"), None);
    assert!(!back.edit_ended("speed"));
    hud.frame(&root, stick(1.0, false));
    assert!(!hud.frame(&root, stick(0.0, false)).edit_ended("speed"));
    // The stick takes three steps up after the keys took three down.
    let against = UiInput {
        keyboard: [UiKey::ArrowDown; 3].map(UiKeyboardEvent::Key).into(),
        ..stick(1.0, false)
    };
    let both = hud.frame(&root, against);
    assert_eq!(both.number("speed"), None);
    assert!(!both.edit_ended("speed"));
    assert!(!hud.frame(&root, stick(0.0, false)).edit_ended("speed"));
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
    let dragged = frame(1.0, pointer(63.0, 10.0, true)).number("first");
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
fn up_and_down_step_the_number_and_what_was_typed() {
    let mut hud = hud();
    let root = speed(5.0);
    hud.frame(&root, focus("speed"));
    let up = hud.frame(&root, key(UiKey::ArrowUp));
    assert_eq!(up.number("speed"), Some(5.25));
    assert_eq!(up.number_change("speed"), Some(NumberChange::By(0.25)));
    assert!(up.edit_ended("speed"));
    assert_eq!(shown_text(&up, "speed"), "5.25");
    let root = speed(5.25);
    let fine = UiInput {
        shift_down: true,
        ..key(UiKey::ArrowDown)
    };
    let down = hud.frame(&root, fine);
    assert_eq!(down.number("speed"), Some(5.225));
    let root = speed(5.225);
    hud.frame(&root, typed("8"));
    let up = hud.frame(&root, key(UiKey::ArrowUp));
    assert_eq!(up.number_change("speed"), Some(NumberChange::To(8.25)));
    let left = hud.frame(&speed(8.25), key(UiKey::Tab));
    assert_eq!(left.number("speed"), None);
}

/// A frame in which the right stick is at `push` for a tenth of a second.
fn stick(push: f32, trigger: bool) -> UiInput {
    let mut state = GamepadState::default();
    state.set_stick(GamepadStickAxis::RightX, push);
    state.set_button(GamepadButton::RightTrigger, trigger);
    let mut gamepad = GamepadFrame::default();
    gamepad.advance(state);
    UiInput {
        gamepad,
        delta_time: 0.1,
        ..Default::default()
    }
}

#[test]
fn the_right_stick_changes_the_number_with_focus_until_it_rests() {
    let mut hud = hud();
    let root = speed(5.0);
    let unfocused = hud.frame(&root, stick(1.0, false));
    assert_eq!(unfocused.number("speed"), None);
    assert!(!unfocused.captured_right_stick);
    hud.frame(&root, focus("speed"));
    // Thirty steps a second.
    let turned = hud.frame(&root, stick(1.0, false));
    assert_eq!(turned.number("speed"), Some(5.75));
    assert!(turned.captured_right_stick && !turned.edit_ended("speed"));
    let root = speed(5.75);
    let fine = hud.frame(&root, stick(-1.0, true));
    assert_eq!(fine.number("speed"), Some(5.675));
    let root = speed(5.675);
    let rests = hud.frame(&root, stick(0.1, false));
    assert_eq!(rests.number("speed"), None);
    assert!(rests.edit_ended("speed"));
    assert!(!hud.frame(&root, stick(0.1, false)).edit_ended("speed"));
}

fn lives(value: f64) -> Element {
    built(NumberField::new("speed", value).decimals(0))
}

#[test]
fn a_fine_turn_of_the_stick_adds_up_in_a_whole_number() {
    let mut hud = hud();
    let mut value = 5.0;
    hud.frame(&lives(value), focus("speed"));
    // Each frame turns it by three tenths.
    let mut turn = |push| {
        let frame = hud.frame(&lives(value), stick(push, true));
        value = frame.number("speed").unwrap_or(value);
        value
    };
    assert_eq!([1.0; 4].map(&mut turn), [5.0, 6.0, 6.0, 6.0]);
    assert_eq!([-1.0; 4].map(turn), [6.0, 6.0, 5.0, 5.0]);
}

#[test]
fn a_turn_goes_on_from_a_step_of_the_keyboard() {
    let mut hud = hud();
    hud.frame(&lives(5.0), focus("speed"));
    hud.frame(&lives(5.0), stick(1.0, false));
    // The stick has not gone a step further in this frame.
    let up = UiInput {
        delta_time: 0.0,
        keyboard: key(UiKey::ArrowUp).keyboard,
        ..stick(1.0, false)
    };
    assert_eq!(hud.frame(&lives(8.0), up).number("speed"), Some(9.0));
    let turned = hud.frame(&lives(9.0), stick(1.0, false));
    assert_eq!(turned.number("speed"), Some(12.0));
}

#[test]
fn a_fine_step_of_a_key_is_at_least_one_in_the_last_decimal() {
    let fine = |arrow| UiInput {
        shift_down: true,
        ..key(arrow)
    };
    let field = |decimals| built(NumberField::new("speed", 5.0).decimals(decimals));
    for (decimals, up, down) in [(0, 6.0, 4.0), (1, 5.1, 4.9), (2, 5.01, 4.99)] {
        for (arrow, value) in [(UiKey::ArrowUp, up), (UiKey::ArrowDown, down)] {
            let mut hud = hud();
            hud.frame(&field(decimals), focus("speed"));
            let stepped = hud.frame(&field(decimals), fine(arrow));
            assert_eq!(stepped.number("speed"), Some(value));
        }
    }
}

#[test]
fn a_mixed_field_says_how_to_change_the_other_numbers() {
    let mut hud = hud();
    let mixed = |value| built(NumberField::new("speed", value).step(0.25).mixed(true));
    let root = mixed(5.0);
    let frame = hud.point(&root, 50.0, Y, true);
    assert_eq!(shown_text(&frame, "speed"), "-");
    let dragged = hud.frame(&root, pointer(57.0, Y, true));
    assert_eq!(dragged.number_change("speed"), Some(NumberChange::By(1.0)));
    let root = mixed(6.0);
    hud.frame(&root, pointer(57.0, Y, false));
    // The number it holds replaces the others when it is typed.
    let clicked = click(&mut hud, &root);
    assert_eq!(shown_text(&clicked, "speed"), "");
    let left = hud.frame(&root, key(UiKey::Enter));
    assert_eq!(left.number_change("speed"), None);
    click(&mut hud, &root);
    hud.frame(&root, typed("6"));
    let entered = hud.frame(&root, key(UiKey::Enter));
    assert_eq!(entered.number_change("speed"), Some(NumberChange::To(6.0)));
}

#[test]
fn steps_after_a_typed_number_replace_the_other_numbers() {
    let mut hud = hud();
    let root = built(NumberField::new("speed", 5.0).step(0.25).mixed(true));
    click(&mut hud, &root);
    let input = UiInput {
        keyboard: vec![
            UiKeyboardEvent::Text("8".into()),
            UiKeyboardEvent::Key(UiKey::ArrowUp),
            UiKeyboardEvent::Key(UiKey::ArrowUp),
        ],
        ..Default::default()
    };
    let stepped = hud.frame(&root, input);
    assert_eq!(stepped.number_change("speed"), Some(NumberChange::To(8.5)));
}

#[test]
fn a_look_without_a_mark_for_focus_leaves_it_to_the_ring() {
    let mut hud = hud();
    hud.theme.text_field.focused = hud.theme.text_field.resting;
    let frame = hud.frame(&speed(5.0), focus("speed"));
    let field = frame.layout.find(&"speed".into()).unwrap();
    assert!(field.focus_ring.is_some());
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
