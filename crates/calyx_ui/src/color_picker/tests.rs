use super::*;
use crate::gamepad::{GamepadButton, GamepadFrame, GamepadState};
use crate::tests::hud::{focus, key, pointer, rect, shown_text, typed, Hud};
use crate::*;

const RED: UiColor = UiColor::rgba(255, 0, 0, 255);
const GREY: UiColor = UiColor::rgba(128, 128, 128, 255);

fn hud() -> Hud {
    Hud::new(Theme::default(), UiSize::new(600.0, 500.0))
}

fn picker(color: UiColor) -> impl Fn(&UiContext) -> Element {
    move |ui| {
        container()
            .id("tint")
            .child(ColorPicker::new("picker", color).build(ui))
    }
}

/// The frame after a press at `x`, `y` of the part `id`, from 0 to 1.
fn press(hud: &mut Hud, color: UiColor, id: &str, x: f32, y: f32) -> UiFrame {
    let frame = hud.build_frame(UiInput::default(), picker(color));
    let part = rect(&frame, id);
    let x = part.min.x + x * part.width();
    let y = part.min.y + y * part.height();
    hud.build_frame(pointer(x, y, false), picker(color));
    hud.build_frame(pointer(x, y, true), picker(color))
}

#[test]
fn colors_survive_the_way_to_hue_and_back() {
    for color in [
        RED,
        GREY,
        UiColor::BLACK,
        UiColor::WHITE,
        UiColor::rgba(12, 200, 93, 7),
        UiColor::rgba(147, 207, 142, 255),
        UiColor::rgba(120, 3, 226, 255),
    ] {
        assert_eq!(Hsv::of(color, None).color(color.a), color);
    }
}

#[test]
fn hex_values_have_three_six_or_eight_digits() {
    for (text, color) in [
        ("#F00", Some(UiColor::rgba(255, 0, 0, 9))),
        (" 93cf8e ", Some(UiColor::rgba(147, 207, 142, 9))),
        ("#93CF8E80", Some(UiColor::rgba(147, 207, 142, 128))),
        ("#93CF8", None),
        ("+12345", None),
        ("green", None),
        ("", None),
        ("éé", None),
    ] {
        assert_eq!(parse_hex(text, 9), color, "{text}");
    }
    assert_eq!(format_hex(UiColor::rgba(1, 2, 255, 255)), "#0102FF");
    assert_eq!(format_hex(UiColor::rgba(1, 2, 255, 0)), "#0102FF00");
}

#[test]
fn the_area_sets_saturation_and_brightness() {
    let mut hud = hud();
    let frame = press(&mut hud, RED, "picker-area", 0.5, 0.5);
    let color = frame.color("picker").unwrap();
    assert!(color.r.abs_diff(128) <= 1 && color.g.abs_diff(64) <= 1 && color.g == color.b);
    assert!(!frame.edit_ended("picker"));
    let released = hud.build_frame(UiInput::default(), picker(color));
    assert_eq!(released.color("picker"), None);
    assert!(released.edit_ended("picker"));
}

#[test]
fn a_grey_keeps_the_hue_the_player_picked() {
    let mut hud = hud();
    // A third of the way is green. The grey itself does not change.
    let hue = press(&mut hud, GREY, "picker-hue", 1.0 / 3.0, 0.5);
    assert_eq!(hue.color("picker"), None);
    let released = hud.build_frame(UiInput::default(), picker(GREY));
    assert!(!released.edit_ended("picker"));
    // The game stores the change after the frame, which already shows the picked hue.
    let pressed = press(&mut hud, GREY, "picker-area", 0.0, 0.3);
    let color = pressed.color("picker");
    assert!(color.is_some_and(|color| color.r == color.g));
    let green = |frame: &UiFrame| {
        let is_green = |color: &UiColor| color.g > 250 && color.r < 20 && color.b < 20;
        let meshes = frame.paint_commands.iter();
        meshes
            .filter_map(|it| match it {
                PaintCommand::ColorMesh { colors, .. } => Some(colors),
                _ => None,
            })
            .next()
            .is_some_and(|area| area.iter().any(is_green))
    };
    assert!(green(&pressed));
    hud.build_frame(UiInput::default(), picker(GREY));
    let color = press(&mut hud, GREY, "picker-area", 0.999, 0.001).color("picker");
    let color = color.unwrap();
    assert!(color.g > 250 && color.r < 20 && color.b < 20, "{color:?}");
}

#[test]
fn the_alpha_changes_nothing_else() {
    let color = press(&mut hud(), RED, "picker-alpha", 0.5, 0.5).color("picker");
    let color = color.unwrap();
    assert!(color.a.abs_diff(128) <= 1);
    assert_eq!(UiColor { a: 255, ..color }, RED);
}

#[test]
fn a_picker_without_alpha_has_no_bar_for_it_and_keeps_it() {
    let see_through = UiColor { a: 40, ..RED };
    let build = |ui: &UiContext| {
        let picker = ColorPicker::new("picker", see_through);
        container().child(picker.alpha(false).build(ui))
    };
    let mut hud = hud();
    let frame = hud.build_frame(UiInput::default(), build);
    assert!(frame.layout.find(&"picker-alpha".into()).is_none());
    assert_eq!(shown_text(&frame, "picker-hex"), "#FF0000");
    hud.build_frame(focus("picker-hex"), build);
    hud.build_frame(typed("00FF0011"), build);
    let entered = hud.build_frame(key(UiKey::Enter), build);
    assert_eq!(entered.color("picker"), Some(UiColor::rgba(0, 255, 0, 40)));
}

#[test]
fn a_typed_hex_value_counts_when_it_is_one() {
    for (text, color) in [
        ("#0F0", Some(UiColor::rgba(0, 255, 0, 255))),
        ("grass", None),
    ] {
        let mut hud = hud();
        hud.build_frame(UiInput::default(), picker(RED));
        hud.build_frame(focus("picker-hex"), picker(RED));
        hud.build_frame(typed(text), picker(RED));
        let entered = hud.build_frame(key(UiKey::Enter), picker(RED));
        assert_eq!(entered.color("picker"), color);
        assert_eq!(entered.edit_ended("picker"), color.is_some());
        assert!(!entered.close_requested("picker"));
    }
}

#[test]
fn escape_first_drops_the_edit_and_then_closes() {
    let mut hud = hud();
    hud.build_frame(UiInput::default(), picker(RED));
    hud.build_frame(focus("picker-hex"), picker(RED));
    hud.build_frame(typed("00FF00"), picker(RED));
    let dropped = hud.build_frame(key(UiKey::Escape), picker(RED));
    assert_eq!(dropped.color("picker"), None);
    assert!(!dropped.close_requested("picker"));
    let closed = hud.build_frame(key(UiKey::Escape), picker(RED));
    assert!(closed.close_requested("picker"));
}

#[test]
fn a_typed_hex_value_of_the_same_color_has_no_end() {
    let mut hud = hud();
    let long = format_hex(RED);
    hud.build_frame(UiInput::default(), picker(RED));
    hud.build_frame(focus("picker-hex"), picker(RED));
    hud.build_frame(typed(&long.to_lowercase()), picker(RED));
    let entered = hud.build_frame(key(UiKey::Enter), picker(RED));
    assert_eq!(entered.color("picker"), None);
    assert!(!entered.edit_ended("picker"));
}

/// Two arrows in one frame, by the keyboard and as one key and the D-pad.
fn there_and_back(there: UiKey, back: UiKey, button: GamepadButton) -> [UiInput; 2] {
    let mut state = GamepadState::default();
    state.set_button(button, true);
    let mut gamepad = GamepadFrame::default();
    gamepad.advance(state);
    let keys = UiInput {
        keyboard: [there, back].map(UiKeyboardEvent::Key).into(),
        ..Default::default()
    };
    [
        keys,
        UiInput {
            gamepad,
            ..key(there)
        },
    ]
}

#[test]
fn steps_that_cancel_out_in_a_frame_have_no_end() {
    use GamepadButton::{DPadLeft, DPadRight, DPadUp};
    use UiKey::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp};
    for (part, there, back, button) in [
        ("picker-alpha", ArrowLeft, ArrowRight, DPadRight),
        ("picker-hue", ArrowRight, ArrowLeft, DPadLeft),
        ("picker-area", ArrowDown, ArrowUp, DPadUp),
    ] {
        for input in there_and_back(there, back, button) {
            let mut hud = hud();
            hud.build_frame(UiInput::default(), picker(RED));
            hud.build_frame(focus(part), picker(RED));
            let one = hud.build_frame(key(there), picker(RED));
            assert!(one.color("picker").is_some() && one.edit_ended("picker"));
            let both = hud.build_frame(input, picker(RED));
            assert_eq!(both.focused(), Some(&part.into()));
            assert_eq!(both.color("picker"), None, "{part}");
            assert!(!both.edit_ended("picker"), "{part}");
        }
    }
}

#[test]
fn a_drag_ends_also_when_steps_cancel_out_at_its_release() {
    let mut hud = hud();
    let color = press(&mut hud, RED, "picker-alpha", 0.5, 0.5).color("picker");
    let focused = UiInput {
        pointer_down: true,
        ..focus("picker-alpha")
    };
    hud.build_frame(focused, picker(color.unwrap()));
    let [release, _] = there_and_back(UiKey::ArrowLeft, UiKey::ArrowRight, GamepadButton::South);
    let released = hud.build_frame(release, picker(color.unwrap()));
    assert_eq!(released.color("picker"), None);
    assert!(released.edit_ended("picker"));
}

#[test]
fn a_drag_whose_only_change_an_arrow_takes_back_has_no_end() {
    let half = UiColor { a: 128, ..RED };
    // The change comes with the release, or while the button is still down.
    for down in [false, true] {
        let mut hud = hud();
        let bar = rect(
            &hud.build_frame(UiInput::default(), picker(half)),
            "picker-alpha",
        );
        let end = 0.5 * bar.height();
        let at = |alpha: f32, down| {
            let x = bar.min.x + end + alpha / 255.0 * (bar.width() - 2.0 * end);
            pointer(x, bar.center().y, down)
        };
        hud.build_frame(at(128.0, false), picker(half));
        hud.build_frame(at(128.0, true), picker(half));
        let focused = UiInput {
            focus_request: focus("picker-alpha").focus_request,
            ..at(128.0, true)
        };
        assert_eq!(hud.build_frame(focused, picker(half)).color("picker"), None);
        // An arrow moves the thumb by 5 of the 255 values.
        let and_back = UiInput {
            keyboard: key(UiKey::ArrowRight).keyboard,
            ..at(123.0, down)
        };
        let frame = hud.build_frame(and_back, picker(half));
        assert_eq!(frame.color("picker"), None, "{down}");
        assert!(!frame.edit_ended("picker"), "{down}");
        let released = hud.build_frame(at(123.0, false), picker(half));
        assert!(!released.edit_ended("picker"), "{down}");
    }
}

#[test]
fn escape_takes_a_drag_back() {
    let mut hud = hud();
    let changed = press(&mut hud, RED, "picker-area", 0.5, 0.5).color("picker");
    let input = UiInput {
        pointer_down: true,
        ..key(UiKey::Escape)
    };
    let escaped = hud.build_frame(input, picker(changed.unwrap()));
    assert_eq!(escaped.color("picker"), Some(RED));
    assert!(escaped.edit_ended("picker") && !escaped.close_requested("picker"));
}

#[test]
fn arrows_move_the_part_with_focus() {
    let mut hud = hud();
    hud.build_frame(UiInput::default(), picker(RED));
    hud.build_frame(focus("picker-area"), picker(RED));
    let down = hud.build_frame(key(UiKey::ArrowDown), picker(RED));
    assert_eq!(down.color("picker"), Some(UiColor::rgba(250, 0, 0, 255)));
    assert!(down.edit_ended("picker") && down.captured_keyboard);
    hud.build_frame(focus("picker-hue"), picker(RED));
    let right = hud.build_frame(key(UiKey::ArrowRight), picker(RED));
    assert!(right.color("picker").unwrap().g > 0);
    let end = hud.build_frame(key(UiKey::ArrowUp), picker(RED));
    assert_eq!(end.color("picker"), None);
}
