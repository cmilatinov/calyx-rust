use crate::ui::*;

/// The ring of the default theme.
const FOCUS_COLOR: UiColor = UiColor::rgba(255, 255, 255, 220);

fn viewport() -> UiRect {
    UiRect::from_min_size(UiPoint::ZERO, UiSize::new(640.0, 360.0))
}

fn key(key: UiKey) -> UiKeyboardEvent {
    UiKeyboardEvent::Key(key)
}

fn text(text: &str) -> UiKeyboardEvent {
    UiKeyboardEvent::Text(text.to_owned())
}

/// A name field at the top left, a button below it and empty space below that.
fn build(name: &str) -> Element {
    let field = TextField::new("name", name)
        .placeholder("Your name")
        .max_chars(8)
        .build()
        .width(UiLength::Px(200.0))
        .height(UiLength::Px(40.0));
    let button = button("OK")
        .id("ok")
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(40.0));
    column().children([field, button])
}

/// Drives a runtime over the tree [`build`] makes, as a host does each frame.
struct Harness {
    runtime: UiRuntime,
    name: String,
}

impl Harness {
    fn new(name: &str) -> Self {
        Self {
            runtime: UiRuntime::default(),
            name: name.to_owned(),
        }
    }

    fn frame_with(&mut self, input: UiInput) -> UiFrame {
        let root = build(&self.name);
        self.runtime.frame(
            &root,
            &UiContext::default(),
            viewport(),
            input,
            &Theme::default(),
        )
    }

    fn frame(
        &mut self,
        pointer: Option<(f32, f32)>,
        down: bool,
        keys: Vec<UiKeyboardEvent>,
    ) -> UiFrame {
        self.frame_with(UiInput {
            pointer_position: pointer.map(|(x, y)| UiPoint::new(x, y)),
            pointer_down: down,
            delta_time: 0.0,
            keyboard: keys,
            ..Default::default()
        })
    }

    fn click(&mut self, x: f32, y: f32) -> UiFrame {
        self.frame(Some((x, y)), false, Vec::new());
        self.frame(Some((x, y)), true, Vec::new());
        self.frame(Some((x, y)), false, Vec::new())
    }

    fn type_keys(&mut self, keys: Vec<UiKeyboardEvent>) -> UiFrame {
        self.frame(Some((100.0, 20.0)), false, keys)
    }
}

fn field_paint(frame: &UiFrame) -> TextFieldText {
    frame
        .paint_commands
        .iter()
        .find_map(|command| match command {
            PaintCommand::TextField(field) => Some(field.clone()),
            _ => None,
        })
        .expect("the text field paints its text")
}

#[test]
fn editing_keys_move_the_caret_and_change_the_value() {
    let mut edit = TextEditState::new("ab");
    assert_eq!(edit.caret, 2);
    let outcome = edit.apply(
        &[
            key(UiKey::ArrowLeft),
            text("X"),
            key(UiKey::Home),
            key(UiKey::Delete),
            key(UiKey::End),
            key(UiKey::Backspace),
            text("é!"),
            key(UiKey::ArrowLeft),
            key(UiKey::ArrowLeft),
            key(UiKey::ArrowRight),
        ],
        None,
    );
    assert_eq!(edit.value, "Xé!");
    assert_eq!(edit.caret, 2);
    assert!(outcome.changed);
    assert!(!outcome.submitted && !outcome.ended);
}

#[test]
fn editing_stops_at_the_value_bounds_and_the_length_limit() {
    let mut edit = TextEditState::new("");
    let outcome = edit.apply(
        &[
            key(UiKey::Backspace),
            key(UiKey::Delete),
            key(UiKey::ArrowLeft),
            text("abc\tdef"),
            key(UiKey::ArrowRight),
        ],
        Some(4),
    );
    assert_eq!(edit.value, "abcd");
    assert_eq!(edit.caret, 4);
    assert!(outcome.changed);
}

#[test]
fn enter_submits_and_ends_the_frame_s_edits() {
    let mut edit = TextEditState::new("host");
    let outcome = edit.apply(&[key(UiKey::Enter), text("ignored")], None);
    assert_eq!(edit.value, "host");
    assert!(outcome.submitted && outcome.ended && !outcome.changed);
}

#[test]
fn a_click_focuses_the_field_and_typing_edits_it() {
    let mut hud = Harness::new("Al");
    let unfocused = hud.frame(Some((100.0, 20.0)), false, vec![text("ignored")]);
    assert_eq!(unfocused.text("name"), None);
    assert!(!unfocused.captured_keyboard);

    let focused = hud.click(100.0, 20.0);
    assert_eq!(focused.focused(), Some(&ElementId::from("name")));
    assert_eq!(focused.text("name"), Some("Al"));
    assert!(focused.captured_keyboard);
    assert_eq!(field_paint(&focused).caret, Some(2));

    let typed = hud.type_keys(vec![text("ice"), key(UiKey::Home), key(UiKey::Delete)]);
    assert_eq!(typed.text("name"), Some("lice"));
    assert!(typed.response("name").changed);
    assert_eq!(
        typed.response("name").keyboard,
        vec![text("ice"), key(UiKey::Home), key(UiKey::Delete)]
    );
    let painted = field_paint(&typed);
    assert_eq!((painted.text.as_str(), painted.caret), ("lice", Some(0)));

    // The runtime keeps the edited value while the field is focused, even
    // though the game still builds it with the old one.
    let idle = hud.type_keys(Vec::new());
    assert_eq!(idle.text("name"), Some("lice"));
    assert!(!idle.response("name").changed);
}

#[test]
fn escape_and_a_click_elsewhere_take_focus_away() {
    let mut hud = Harness::new("");
    hud.click(100.0, 20.0);
    let escaped = hud.type_keys(vec![text("Bo"), key(UiKey::Escape), text("x")]);
    assert_eq!(escaped.text("name"), Some("Bo"));
    assert_eq!(escaped.focused(), None);
    // The frame that let go of the keyboard still held it.
    assert!(escaped.captured_keyboard);
    let after = hud.type_keys(vec![text("x")]);
    assert_eq!(after.text("name"), None);
    assert!(!after.captured_keyboard);
    // Unfocused, the field shows what the game builds it with: here the
    // placeholder, as the game kept no value.
    let painted = field_paint(&after);
    assert_eq!((painted.text.as_str(), painted.caret), ("Your name", None));

    hud.name = "Bo".to_owned();
    hud.click(100.0, 20.0);
    hud.frame(Some((300.0, 300.0)), false, Vec::new());
    let elsewhere = hud.frame(Some((300.0, 300.0)), true, Vec::new());
    assert_eq!(elsewhere.text("name"), Some("Bo"));
    assert_eq!(elsewhere.focused(), None);
}

#[test]
fn enter_submits_the_value_and_releases_the_keyboard() {
    let mut hud = Harness::new("");
    hud.click(100.0, 20.0);
    let submitted = hud.type_keys(vec![text("Cy"), key(UiKey::Enter)]);
    assert!(submitted.submitted("name"));
    assert_eq!(submitted.text("name"), Some("Cy"));
    assert_eq!(submitted.focused(), None);
    let events = submitted.hud_events();
    assert_eq!(events.submitted, vec![ElementId::from("name")]);
    assert_eq!(
        events
            .text
            .get(&ElementId::from("name"))
            .map(String::as_str),
        Some("Cy")
    );
    assert!(events.keyboard_captured);
    assert!(!hud.type_keys(Vec::new()).captured_keyboard);
}

#[test]
fn a_focused_button_gets_the_keys_but_does_not_capture_the_keyboard() {
    let mut hud = Harness::new("");
    hud.click(50.0, 60.0);
    let frame = hud.type_keys(vec![key(UiKey::Enter)]);
    assert_eq!(frame.focused(), Some(&ElementId::from("ok")));
    assert_eq!(frame.response("ok").keyboard, vec![key(UiKey::Enter)]);
    assert!(!frame.captured_keyboard);
    assert!(!frame.submitted("ok"));
}

#[test]
fn a_field_that_leaves_the_tree_loses_focus() {
    let mut runtime = UiRuntime::default();
    let theme = Theme::default();
    let input = |down| UiInput {
        pointer_position: Some(UiPoint::new(100.0, 20.0)),
        pointer_down: down,
        ..Default::default()
    };
    for down in [false, true, false] {
        let root = build("");
        runtime.frame(
            &root,
            &UiContext::default(),
            viewport(),
            input(down),
            &theme,
        );
    }
    let root = column();
    let frame = runtime.frame(
        &root,
        &UiContext::default(),
        viewport(),
        UiInput {
            keyboard: vec![text("x")],
            ..input(false)
        },
        &theme,
    );
    assert_eq!(frame.focused(), None);
    assert!(frame.captured_keyboard);
    let root = column();
    let frame = runtime.frame(
        &root,
        &UiContext::default(),
        viewport(),
        input(false),
        &theme,
    );
    assert!(!frame.captured_keyboard);
}

#[test]
fn the_recording_backend_keeps_the_text_field_and_its_caret() {
    let mut hud = Harness::new("Di");
    let frame = hud.click(100.0, 20.0);
    let mut backend = RecordingBackend::<String>::default();
    render_commands(
        &mut backend,
        viewport(),
        1.0,
        &frame.paint_commands,
        str::to_owned,
    );
    assert!(backend.ops.iter().any(|op| matches!(
        op,
        BackendOp::TextField(TextFieldText { text, caret: Some(2), .. }) if text == "Di"
    )));
}

#[test]
fn a_field_paints_its_text_in_the_font_it_was_built_with() {
    let paint = |field: TextField| {
        let root = field.build();
        let mut runtime = UiRuntime::default();
        let input = UiInput::default();
        field_paint(&runtime.frame(
            &root,
            &UiContext::default(),
            viewport(),
            input,
            &Theme::default(),
        ))
        .font
    };
    assert_eq!(paint(TextField::new("name", "Al")), UiFont::Regular);
    let medium = TextField::new("name", "Al").font(UiFont::Medium);
    assert_eq!(paint(medium), UiFont::Medium);
}

/// The borders drawn round the field, each with whether a clip was cutting it.
fn field_borders(frame: &UiFrame) -> Vec<(UiColor, bool)> {
    let field = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(200.0, 40.0));
    let mut clips = 0;
    let mut borders = Vec::new();
    for command in &frame.paint_commands {
        match command {
            PaintCommand::PushClip(_) => clips += 1,
            PaintCommand::PopClip => clips -= 1,
            PaintCommand::StrokeRect { rect, border, .. } if *rect == field => {
                borders.push((border.color, clips > 0));
            }
            _ => {}
        }
    }
    borders
}

#[test]
fn a_focused_field_draws_its_focus_border_outside_its_clip() {
    let mut hud = Harness::new("Al");
    let resting = field_borders(&hud.frame(None, false, Vec::new()));
    assert!(!resting.iter().any(|(color, _)| *color == FOCUS_COLOR));

    let focused = field_borders(&hud.click(100.0, 20.0));
    assert_eq!(focused, [(FOCUS_COLOR, false)]);
}
