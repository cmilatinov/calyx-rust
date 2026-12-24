use crate::ui::runtime::tests::{button, focused, form, key, text, Harness};
use crate::ui::*;

/// The ring of the default theme.
const FOCUS_COLOR: UiColor = UiColor::rgba(255, 255, 255, 220);

const FOCUSED: UiColor = UiColor::rgba(7, 8, 9, 255);

/// The rects of the outlines the frame draws in the focus color.
fn focus_marks(frame: &UiFrame) -> Vec<UiRect> {
    frame
        .paint_commands
        .iter()
        .filter_map(|command| match command {
            PaintCommand::StrokeRect { rect, border, .. } if border.color == FOCUS_COLOR => {
                Some(*rect)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn tab_visits_the_elements_that_take_clicks_in_tree_order_and_wraps() {
    let mut hud = Harness::new(form);
    let mut visited = Vec::new();
    for _ in 0..4 {
        let frame = hud.keys([key(UiKey::Tab)]);
        visited.push(focused(&frame).unwrap().to_owned());
    }
    assert_eq!(visited, ["one", "name", "last", "one"]);

    let mut hud = Harness::new(form);
    let mut visited = Vec::new();
    for _ in 0..4 {
        let frame = hud.keys([key(UiKey::ShiftTab)]);
        visited.push(focused(&frame).unwrap().to_owned());
    }
    assert_eq!(visited, ["last", "name", "one", "last"]);
}

#[test]
fn tab_continues_from_an_element_that_is_no_tab_stop() {
    let mut hud = Harness::new(form);
    assert_eq!(focused(&hud.focus("skipped")), Some("skipped"));
    assert_eq!(focused(&hud.keys([key(UiKey::Tab)])), Some("name"));
    hud.focus("skipped");
    assert_eq!(focused(&hud.keys([key(UiKey::ShiftTab)])), Some("one"));
}

#[test]
fn tab_in_an_empty_tree_focuses_nothing() {
    let mut hud = Harness::new(column);
    assert_eq!(
        focused(&hud.keys([key(UiKey::Tab), key(UiKey::Enter)])),
        None
    );
}

#[test]
fn tab_skips_what_a_dialog_covers() {
    let mut hud = Harness::new(|| {
        let below = form();
        let ok = button("ok");
        let dialog = column()
            .id("dialog")
            .tab_stop(false)
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .child(ok);
        stack().children([below, dialog])
    });
    assert_eq!(focused(&hud.keys([key(UiKey::Tab)])), Some("ok"));
    assert_eq!(focused(&hud.keys([key(UiKey::Tab)])), Some("ok"));
    assert_eq!(focused(&hud.focus("one")), Some("ok"));
}

#[test]
fn enter_and_space_click_the_focused_element_like_the_pointer() {
    let mut hud = Harness::new(form);
    let by_pointer = hud.click(50.0, 20.0);
    let clicks = |frame: &UiFrame| {
        frame
            .events
            .iter()
            .filter(|event| event.kind == PointerEventKind::Click)
            .cloned()
            .collect::<Vec<_>>()
    };
    hud.focus("one");
    for activate in [UiKey::Enter, UiKey::Space] {
        let frame = hud.keys([key(activate), text(" ")]);
        assert!(frame.clicked("one"));
        assert_eq!(clicks(&frame), clicks(&by_pointer));
        assert_eq!(frame.hud_events().clicked, [ElementId::from("one")]);
        assert_eq!(focused(&frame), Some("one"));
        assert!(!frame.submitted("one"));
    }
    assert!(!hud.keys([]).clicked("one"));
}

#[test]
fn escape_releases_focus_and_the_focus_keys() {
    let mut hud = Harness::new(form);
    hud.focus("one");
    let escaped = hud.keys([key(UiKey::Escape), key(UiKey::Enter)]);
    assert_eq!(focused(&escaped), None);
    assert!(!escaped.clicked("one"));
    // The frame that let go of the keys still held them.
    assert!(escaped.captured_focus_keys);
    assert!(!hud.keys([]).captured_focus_keys);
}

#[test]
fn requesting_the_focused_element_again_keeps_its_keys() {
    let mut hud = Harness::new(form);
    hud.focus("name");
    let frame = hud.request(FocusRequest::Focus("name".into()), vec![text("t")]);
    assert_eq!(frame.text("name"), Some("Alt"));
}

#[test]
fn an_element_that_takes_no_clicks_cannot_be_focused() {
    let mut hud = Harness::new(form);
    hud.focus("one");
    assert_eq!(focused(&hud.focus("label")), Some("one"));
    assert_eq!(focused(&hud.focus("missing")), Some("one"));
}

#[test]
fn a_disabled_element_loses_focus() {
    let mut hud = Harness::new(|| button("one"));
    hud.focus("one");
    hud.build = || button("one").pointer_events(PointerEvents::None);
    let frame = hud.keys([key(UiKey::Enter)]);
    assert_eq!(focused(&frame), None);
    assert!(!frame.clicked("one"));
}

#[test]
fn a_game_that_binds_tab_keeps_it_until_an_element_shows_focus() {
    let mut hud = Harness::new(form);
    let tab = |hud: &mut Harness| {
        hud.frame(UiInput {
            keyboard: vec![key(UiKey::Tab)],
            game_binds_tab: true,
            ..Default::default()
        })
    };
    let ignored = tab(&mut hud);
    assert_eq!(focused(&ignored), None);
    assert!(!ignored.captured_focus_keys);

    // A press focuses the button, but nothing shows, so Tab stays the game's.
    hud.click(50.0, 20.0);
    assert_eq!(focused(&tab(&mut hud)), Some("one"));

    hud.focus("one");
    let moved = tab(&mut hud);
    assert_eq!(focused(&moved), Some("name"));
    assert!(moved.captured_focus_keys);
}

#[test]
fn a_pressed_button_has_focus_that_neither_shows_nor_uses_keys() {
    let mut hud = Harness::new(form);
    let pressed = hud.click(50.0, 20.0);
    assert_eq!(focused(&pressed), Some("one"));
    assert!(!pressed.response("one").focus_visible);
    assert!(focus_marks(&pressed).is_empty());

    let keys = hud.keys([key(UiKey::Enter), key(UiKey::Space)]);
    assert!(!keys.clicked("one"));
    assert!(!keys.captured_focus_keys);

    // Tab starts from it.
    assert_eq!(focused(&hud.keys([key(UiKey::Tab)])), Some("name"));
}

#[test]
fn visible_focus_draws_a_ring_unless_the_element_has_a_focus_style() {
    let mut hud = Harness::new(form);
    // Four points out, but not past the corner of the view.
    let ring = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(104.0, 44.0));
    assert_eq!(focus_marks(&hud.focus("one")), [ring]);
    // A press on the button hides the ring again.
    assert!(focus_marks(&hud.click(50.0, 20.0)).is_empty());

    // A text field marks its own border, however it got focus.
    let border = UiRect::from_min_size(UiPoint::new(0.0, 120.0), UiSize::new(100.0, 40.0));
    assert_eq!(focus_marks(&hud.focus("name")), [border]);
    hud.request(FocusRequest::Clear, Vec::new());
    assert_eq!(focus_marks(&hud.click(50.0, 140.0)), [border]);

    let mut styled =
        Harness::new(|| button("one").focus_style(StylePatch::default().background(FOCUSED)));
    let background = |frame: &UiFrame| frame.layout.style.background;
    assert_ne!(background(&styled.keys([])), FOCUSED);
    let frame = styled.focus("one");
    assert_eq!(background(&frame), FOCUSED);
    assert!(focus_marks(&frame).is_empty());
}
