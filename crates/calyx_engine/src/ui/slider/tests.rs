use crate::ui::tests::hud::{focus, rect, style, Hud};
use crate::ui::*;

const VIEW: UiSize = UiSize::new(400.0, 300.0);
/// The side of the thumb at the default font size.
const THUMB: f32 = 19.2;
/// A slider this wide moves its thumb over 200 points.
const WIDTH: f32 = 200.0 + THUMB;
const Y: f32 = 10.0;

fn hud() -> Hud {
    Hud::new(Theme::default(), VIEW)
}

fn volume(value: f32) -> Element {
    built(Slider::new("volume", value, 0.0..=100.0))
}

fn stepped(value: f32, step: f32) -> Element {
    built(Slider::new("volume", value, 0.0..=100.0).step(step))
}

fn built(slider: Slider) -> Element {
    slider.build().width(UiLength::Px(WIDTH))
}

/// Where the pointer is over the middle of the thumb at `fraction`.
fn x_at(fraction: f32) -> f32 {
    THUMB * 0.5 + 200.0 * fraction
}

fn pointer(x: f32, y: f32, down: bool) -> UiInput {
    UiInput {
        pointer_position: Some(UiPoint::new(x, y)),
        pointer_down: down,
        ..Default::default()
    }
}

fn keys(keys: &[UiKey]) -> UiInput {
    UiInput {
        keyboard: keys.iter().copied().map(UiKeyboardEvent::Key).collect(),
        ..Default::default()
    }
}

/// The track, the part of it before the thumb, and the thumb, with their colors.
fn painted(frame: &UiFrame) -> [(UiRect, UiColor); 3] {
    let fills = frame
        .paint_commands
        .iter()
        .filter_map(|command| match command {
            PaintCommand::FillRect { rect, color, .. } => Some((*rect, *color)),
            _ => None,
        });
    fills.collect::<Vec<_>>().try_into().unwrap()
}

fn assert_near(value: Option<f32>, expected: f32) {
    let value = value.expect("the slider reports a value");
    assert!((value - expected).abs() < 0.01, "{value} is not {expected}");
}

#[test]
fn the_thumb_stands_at_the_value_the_game_passes() {
    for (value, fraction) in [
        (0.0, 0.0),
        (25.0, 0.25),
        (100.0, 1.0),
        (-5.0, 0.0),
        (130.0, 1.0),
    ] {
        let frame = hud().frame(&volume(value), UiInput::default());
        let [(track, _), (filled, _), (thumb, _)] = painted(&frame);
        assert_eq!(track.width(), WIDTH);
        assert!((filled.max.x - x_at(fraction)).abs() < 0.01);
        assert!((thumb.min.x - 200.0 * fraction).abs() < 0.01);
        assert_eq!(frame.slider("volume"), None);
    }
}

#[test]
fn a_range_without_a_length_stays_at_its_value() {
    let root = built(Slider::new("volume", 7.0, 3.0..=3.0).step(1.0));
    let mut hud = hud();
    assert_eq!(hud.point(&root, x_at(0.5), Y, true).slider("volume"), None);
    hud.frame(&root, focus("volume"));
    let frame = hud.frame(&root, keys(&[UiKey::ArrowRight]));
    assert_eq!(frame.slider("volume"), None);
    assert_eq!(painted(&frame)[2].0.min.x, 0.0);
}

#[test]
fn a_press_on_the_track_and_a_drag_from_there_follow_the_pointer() {
    let mut hud = hud();
    let root = volume(10.0);
    assert_near(hud.point(&root, x_at(0.6), Y, true).slider("volume"), 60.0);
    // The game stores it, and the slider then has nothing new to report.
    let root = volume(60.0);
    let held = hud.frame(&root, pointer(x_at(0.6), Y, true));
    assert_eq!(held.slider("volume"), None);
    // Off the track and past its ends, the thumb goes as far as it can.
    for (x, y, value) in [
        (x_at(0.3), 200.0, 30.0),
        (-50.0, 200.0, 0.0),
        (390.0, 0.0, 100.0),
    ] {
        let frame = hud.frame(&root, pointer(x, y, true));
        assert_near(frame.slider("volume"), value);
    }
    // The movement that comes with the release counts, and later ones do not.
    let released = hud.frame(&root, pointer(x_at(0.45), 200.0, false));
    assert_near(released.slider("volume"), 45.0);
    let after = hud.frame(&root, pointer(x_at(0.8), Y, false));
    assert_eq!(after.slider("volume"), None);
}

#[test]
fn a_thumb_held_beside_its_middle_does_not_jump() {
    let mut hud = hud();
    let root = volume(50.0);
    let x = x_at(0.5) + 8.0;
    assert_eq!(hud.point(&root, x, Y, true).slider("volume"), None);
    let moved = hud.frame(&root, pointer(x + 20.0, Y, true));
    assert_near(moved.slider("volume"), 60.0);
}

#[test]
fn a_press_that_starts_elsewhere_moves_no_slider() {
    let mut hud = hud();
    let root = volume(50.0);
    hud.point(&root, x_at(0.2), 200.0, true);
    let frame = hud.frame(&root, pointer(x_at(0.2), Y, true));
    assert_eq!(frame.slider("volume"), None);
}

#[test]
fn a_slider_with_steps_stops_only_at_them_and_at_the_ends() {
    let mut hud = hud();
    let root = stepped(0.0, 30.0);
    hud.point(&root, x_at(0.0), Y, true);
    for (fraction, value) in [(0.4, 30.0), (0.5, 60.0), (0.93, 90.0), (1.0, 100.0)] {
        let frame = hud.frame(&root, pointer(x_at(fraction), Y, true));
        assert_eq!(frame.slider("volume"), Some(value));
    }
}

#[test]
fn left_and_right_move_a_focused_slider_within_its_range() {
    use UiKey::{ArrowLeft as Left, ArrowRight as Right};
    let moved = |root: Element, pressed: &[UiKey]| {
        let mut hud = hud();
        hud.frame(&root, focus("volume"));
        hud.frame(&root, keys(pressed)).slider("volume")
    };
    assert_near(moved(volume(50.0), &[Right]), 55.0);
    assert_near(moved(volume(50.0), &[Left, Left]), 40.0);
    assert_near(moved(volume(98.0), &[Right]), 100.0);
    assert_eq!(moved(volume(100.0), &[Right]), None);
    assert_eq!(moved(volume(50.0), &[Right, Left]), None);

    assert_eq!(moved(stepped(30.0, 10.0), &[Right, Right]), Some(50.0));
    assert_eq!(moved(stepped(30.0, 10.0), &[Left]), Some(20.0));
    // From between two steps to the next one, and to an end off the steps.
    assert_eq!(moved(stepped(34.0, 10.0), &[Right]), Some(40.0));
    assert_eq!(moved(stepped(34.0, 10.0), &[Left]), Some(30.0));
    assert_eq!(moved(stepped(90.0, 30.0), &[Right]), Some(100.0));
    assert_eq!(moved(stepped(100.0, 30.0), &[Left]), Some(90.0));
}

#[test]
fn every_step_can_be_reached_with_the_keyboard() {
    let slider = |value| built(Slider::new("volume", value, 0.0..=1.0).step(0.01));
    let mut hud = hud();
    hud.frame(&slider(0.0), focus("volume"));
    for (key, end) in [(UiKey::ArrowRight, 1.0), (UiKey::ArrowLeft, 0.0)] {
        let mut value = 1.0 - end;
        for _ in 0..100 {
            let frame = hud.frame(&slider(value), keys(&[key]));
            value = frame.slider("volume").expect("each press moves it");
        }
        assert_eq!(value, end);
    }
}

#[test]
fn left_and_right_are_the_hud_s_only_while_a_slider_shows_focus() {
    let mut hud = hud();
    let root = volume(50.0);
    let right = || keys(&[UiKey::ArrowRight]);
    // Focus from a press does not show, so the keys stay the game's.
    hud.click(&root, x_at(0.5), Y);
    let clicked = hud.frame(&root, right());
    assert!(clicked.response("volume").focused);
    assert!(!clicked.captured_slider_keys);
    assert_eq!(clicked.slider("volume"), None);

    hud.frame(&root, focus("volume"));
    let focused = hud.frame(&root, right());
    assert!(focused.captured_slider_keys && focused.response("volume").focused);
    assert!(
        hud.frame(&root, keys(&[UiKey::Escape]))
            .captured_slider_keys
    );
    assert!(!hud.frame(&root, right()).captured_slider_keys);
}

#[test]
fn a_disabled_slider_cannot_be_moved() {
    let mut hud = hud();
    let root = volume(50.0).disabled(true);
    assert_eq!(hud.point(&root, x_at(0.2), Y, true).slider("volume"), None);
    let dragged = hud.frame(&root, pointer(x_at(0.4), Y, true));
    assert_eq!(dragged.slider("volume"), None);
    hud.frame(&root, focus("volume"));
    let frame = hud.frame(&root, keys(&[UiKey::Tab, UiKey::ArrowRight]));
    assert_eq!(frame.slider("volume"), None);
    assert!(!frame.captured_slider_keys);
}

#[test]
fn a_slider_disabled_while_it_is_dragged_stays_where_it_is() {
    let mut hud = hud();
    hud.point(&volume(50.0), x_at(0.5), Y, true);
    let root = volume(50.0).disabled(true);
    let frame = hud.frame(&root, pointer(x_at(0.8), Y, true));
    assert_eq!(frame.slider("volume"), None);
}

#[test]
fn a_slider_in_a_scaled_hud_follows_the_pointer() {
    let theme = Theme::default().scaled_to(UiSize::new(200.0, 150.0), 1.0);
    let mut hud = Hud::new(theme, UiSize::new(500.0, 375.0));
    let root = container().padding(EdgeInsets::all(20.0)).child(
        Slider::new("volume", 0.0, 0.0..=100.0).build().width(
            // The thumb moves over 100 units of the HUD, which are 250 points.
            UiLength::Px(100.0 + THUMB),
        ),
    );
    let x = |fraction: f32| (20.0 + THUMB * 0.5 + 100.0 * fraction) * 2.5;
    assert_near(hud.point(&root, x(0.25), 70.0, true).slider("volume"), 25.0);
    let dragged = hud.frame(&root, pointer(x(0.75), 300.0, true));
    assert_near(dragged.slider("volume"), 75.0);
}

#[test]
fn the_theme_colors_a_slider_in_each_state() {
    let look = Theme::default().slider;
    let root = volume(50.0);
    let disabled = volume(50.0).disabled(true);
    let mut pointed = hud();
    let frames = [
        (hud().frame(&root, UiInput::default()), look.resting),
        (pointed.point(&root, x_at(0.5), Y, false), look.hovered),
        (pointed.point(&root, x_at(0.5), Y, true), look.pressed),
        (hud().frame(&root, focus("volume")), look.focused),
        (hud().frame(&disabled, UiInput::default()), look.disabled),
    ];
    for (frame, look) in frames {
        let [track, filled, thumb] = painted(&frame).map(|(_, color)| color);
        assert_eq!(
            [track, filled, thumb],
            [look.background, look.text, look.text]
        );
        assert_eq!(rect(&frame, "volume").height(), THUMB);
        assert_eq!(style(&frame, "volume").border.color, look.border);
    }
}
