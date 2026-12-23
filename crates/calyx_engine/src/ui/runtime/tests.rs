use crate::ui::*;

const FOCUSED: UiColor = UiColor::rgba(7, 8, 9, 255);

fn viewport() -> UiRect {
    UiRect::from_min_size(UiPoint::ZERO, UiSize::new(640.0, 360.0))
}

fn key(key: UiKey) -> UiKeyboardEvent {
    UiKeyboardEvent::Key(key)
}

fn text(text: &str) -> UiKeyboardEvent {
    UiKeyboardEvent::Text(text.to_owned())
}

fn sized(ui: &mut UiArena, node: UiNodeHandle) -> UiNodeHandle {
    node.width(ui, UiLength::Px(100.0))
        .height(ui, UiLength::Px(40.0))
}

fn button(ui: &mut UiArena, id: &str) -> UiNodeHandle {
    let button = ui.button(id).id(ui, id);
    sized(ui, button)
}

/// From top to bottom, 40 points each: the button "one", a "label" that takes
/// no clicks, the button "skipped" that opted out of Tab, the text field
/// "name" and the button "last".
fn form(ui: &mut UiArena) -> UiNodeHandle {
    let one = button(ui, "one");
    let label = button(ui, "label").pointer_events(ui, PointerEvents::None);
    let skipped = button(ui, "skipped").tab_stop(ui, false);
    let field = ui.text_field("name", "Al");
    let field = sized(ui, field);
    let last = button(ui, "last");
    ui.column().children(ui, [one, label, skipped, field, last])
}

/// Drives a runtime over the tree `build` makes, as a host does each frame.
struct Harness {
    runtime: UiRuntime,
    build: fn(&mut UiArena) -> UiNodeHandle,
}

impl Harness {
    fn new(build: fn(&mut UiArena) -> UiNodeHandle) -> Self {
        Self {
            runtime: UiRuntime::default(),
            build,
        }
    }

    fn frame(&mut self, input: UiInput) -> UiFrame {
        let mut arena = UiArena::default();
        let root = (self.build)(&mut arena);
        self.runtime
            .frame(&arena, root, viewport(), input, &Theme::default())
    }

    fn keys(&mut self, keyboard: impl Into<Vec<UiKeyboardEvent>>) -> UiFrame {
        self.frame(UiInput {
            keyboard: keyboard.into(),
            ..Default::default()
        })
    }

    fn request(&mut self, request: FocusRequest, keyboard: Vec<UiKeyboardEvent>) -> UiFrame {
        self.frame(UiInput {
            keyboard,
            focus_request: Some(request),
            ..Default::default()
        })
    }

    fn focus(&mut self, id: &str) -> UiFrame {
        self.request(FocusRequest::Focus(id.into()), Vec::new())
    }

    fn click(&mut self, x: f32, y: f32) -> UiFrame {
        let [_, _, released] = [false, true, false].map(|pointer_down| {
            self.frame(UiInput {
                pointer_position: Some(UiPoint::new(x, y)),
                pointer_down,
                ..Default::default()
            })
        });
        released
    }
}

fn focused(frame: &UiFrame) -> Option<&str> {
    frame.focused().map(ElementId::as_str)
}

/// The rects of the outlines the frame draws in the focus color.
fn focus_marks(frame: &UiFrame) -> Vec<UiRect> {
    frame
        .paint_commands
        .iter()
        .filter_map(|command| match command {
            PaintCommand::StrokeRect { rect, border, .. }
                if border.color == super::super::paint::FOCUS_COLOR =>
            {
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
    let mut hud = Harness::new(|ui| ui.column());
    assert_eq!(
        focused(&hud.keys([key(UiKey::Tab), key(UiKey::Enter)])),
        None
    );
}

#[test]
fn tab_skips_what_a_dialog_covers() {
    let mut hud = Harness::new(|ui| {
        let below = form(ui);
        let ok = button(ui, "ok");
        let dialog = ui.column().id(ui, "dialog").tab_stop(ui, false);
        let dialog = dialog.child(ui, ok);
        ui.stack().children(ui, [below, dialog])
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
fn a_focus_request_takes_effect_in_the_frame_the_element_appears_in() {
    let mut hud = Harness::new(|ui| ui.column());
    hud.keys([]);
    hud.build = form;
    let frame = hud.request(
        FocusRequest::Focus("name".into()),
        vec![text("t"), key(UiKey::Enter)],
    );
    assert_eq!(focused(&frame), Some("name"));
    assert!(frame.captured_keyboard);
    // The key press that opened the field is not the field's.
    assert_eq!(frame.text("name"), Some("Al"));
    assert!(!frame.submitted("name"));
    assert_eq!(hud.keys([text("t")]).text("name"), Some("Alt"));
}

#[test]
fn requesting_the_focused_element_again_keeps_its_keys() {
    let mut hud = Harness::new(form);
    hud.focus("name");
    let frame = hud.request(FocusRequest::Focus("name".into()), vec![text("t")]);
    assert_eq!(frame.text("name"), Some("Alt"));
}

#[test]
fn a_focus_request_wins_over_the_press_of_its_frame() {
    let mut hud = Harness::new(form);
    let frame = hud.frame(UiInput {
        pointer_position: Some(UiPoint::new(500.0, 300.0)),
        pointer_down: true,
        focus_request: Some(FocusRequest::Focus("name".into())),
        ..Default::default()
    });
    assert_eq!(focused(&frame), Some("name"));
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
    let mut hud = Harness::new(|ui| button(ui, "one"));
    hud.focus("one");
    hud.build = |ui| button(ui, "one").pointer_events(ui, PointerEvents::None);
    let frame = hud.keys([key(UiKey::Enter)]);
    assert_eq!(focused(&frame), None);
    assert!(!frame.clicked("one"));
}

#[test]
fn clearing_focus_reports_the_text_the_field_was_left_with() {
    let mut hud = Harness::new(form);
    hud.focus("name");
    hud.keys([text("i")]);
    let frame = hud.request(FocusRequest::Clear, Vec::new());
    assert_eq!(focused(&frame), None);
    assert_eq!(frame.text("name"), Some("Ali"));
}

#[test]
fn tab_leaves_a_text_field_with_its_edits() {
    let mut hud = Harness::new(form);
    hud.focus("name");
    let frame = hud.keys([text("i"), key(UiKey::Tab), text("x"), key(UiKey::Space)]);
    assert_eq!(frame.text("name"), Some("Ali"));
    assert!(frame.response("name").changed);
    assert_eq!(focused(&frame), Some("last"));
    // The keys after Tab are the next element's.
    assert!(frame.clicked("last"));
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
    let ring = UiRect::from_min_size(UiPoint::new(-3.0, -3.0), UiSize::new(106.0, 46.0));
    assert_eq!(focus_marks(&hud.focus("one")), [ring]);
    // A press on the button hides the ring again.
    assert!(focus_marks(&hud.click(50.0, 20.0)).is_empty());

    // A text field marks its own border, however it got focus.
    let border = UiRect::from_min_size(UiPoint::new(0.0, 120.0), UiSize::new(100.0, 40.0));
    assert_eq!(focus_marks(&hud.focus("name")), [border]);
    hud.request(FocusRequest::Clear, Vec::new());
    assert_eq!(focus_marks(&hud.click(50.0, 140.0)), [border]);

    let mut styled = Harness::new(|ui| {
        button(ui, "one").focus_style(ui, StylePatch::default().background(FOCUSED))
    });
    let background = |frame: &UiFrame| frame.layout.style.background;
    assert_ne!(background(&styled.keys([])), FOCUSED);
    let frame = styled.focus("one");
    assert_eq!(background(&frame), FOCUSED);
    assert!(focus_marks(&frame).is_empty());
}

#[test]
fn a_field_that_keeps_focus_starts_over_from_the_game_s_value_after_enter() {
    fn chat(ui: &mut UiArena, value: &str) -> UiNodeHandle {
        ui.build(TextField::new("chat", value).keep_focus_on_submit())
    }
    let mut hud = Harness::new(|ui| chat(ui, ""));
    hud.focus("chat");
    let sent = hud.keys([text("hello"), key(UiKey::Enter)]);
    assert!(sent.submitted("chat"));
    assert_eq!(sent.text("chat"), Some("hello"));
    assert_eq!(focused(&sent), Some("chat"));

    let next = hud.keys([text("b")]);
    assert!(!next.submitted("chat"));
    assert_eq!(next.text("chat"), Some("b"));

    hud.keys([key(UiKey::Enter)]);
    hud.build = |ui| chat(ui, "kept");
    assert_eq!(hud.keys([]).text("chat"), Some("kept"));
}
