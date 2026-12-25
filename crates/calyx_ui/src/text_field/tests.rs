use crate::runtime::tests::focused;
use crate::tests::hud::{focus, rect, Hud};
use crate::text as text_element;
use crate::*;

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

/// The text field of `frame` as the player sees it: the text, the selected part
/// and the caret.
fn shown(frame: &UiFrame) -> (String, String, Option<usize>) {
    let field = field_paint(frame);
    let selected = field.text.chars();
    let selected = selected
        .skip(field.selection.start)
        .take(field.selection.len())
        .collect();
    (field.text, selected, field.caret)
}

/// The middle of the field's character at `index`, in a field that shows
/// `value` from its start.
fn over(value: &str, index: usize) -> (f32, f32) {
    let mut hud = Harness::new(value);
    let field = field_paint(&hud.frame(None, false, Vec::new()));
    let ui = UiContext::default();
    let width = |count: usize| {
        let start: String = value.chars().take(count).collect();
        ui.measure_text(field.font, field.font_size, &start).width
    };
    let middle = (width(index) + width(index + 1)) * 0.5;
    (field.rect.min.x + middle, 20.0)
}

/// Just left of the middle of the character at `index`, where the caret goes
/// before it.
fn before(value: &str, index: usize) -> (f32, f32) {
    let (x, y) = over(value, index);
    (x - 1.5, y)
}

impl Harness {
    /// Focuses a new field with the caret at its end.
    fn focused(value: &str) -> Self {
        let mut hud = Self::new(value);
        hud.click(190.0, 20.0);
        hud
    }

    fn double_click(&mut self, (x, y): (f32, f32)) -> UiFrame {
        self.click(x, y);
        self.frame(Some((x, y)), true, Vec::new());
        self.frame_with(UiInput {
            pointer_position: Some(UiPoint::new(x, y)),
            double_clicked: true,
            ..Default::default()
        })
    }
}

#[test]
fn shift_with_the_movement_keys_selects() {
    use UiKey::*;
    let cases: [(&[UiKey], &str, usize); 9] = [
        (&[ShiftArrowLeft, ShiftArrowLeft], "日n", 2),
        (&[ShiftHome], "éa日n", 0),
        (&[Home, ShiftArrowRight, ShiftArrowRight], "éa", 2),
        (&[Home, ArrowRight, ShiftEnd], "a日n", 4),
        // The other end stays, also when the caret passes it.
        (&[ArrowLeft, ShiftArrowLeft, ShiftEnd], "n", 4),
        (&[ShiftHome, ShiftArrowLeft], "éa日n", 0),
        // Without Shift, a selection ends at the side the key points to.
        (&[ShiftArrowLeft, ShiftArrowLeft, ArrowLeft], "", 2),
        (&[Home, ShiftArrowRight, ShiftArrowRight, ArrowRight], "", 2),
        (&[ShiftHome, End], "", 4),
    ];
    for (keys, selected, caret) in cases {
        let mut hud = Harness::focused("éa日n");
        let frame = hud.type_keys(keys.iter().copied().map(key).collect());
        let expected = ("éa日n".to_owned(), selected.to_owned(), Some(caret));
        assert_eq!(shown(&frame), expected, "{keys:?}");
        assert!(!frame.response("name").changed);
    }
}

#[test]
fn select_all_selects_the_whole_value() {
    let mut hud = Harness::focused("éa 日n");
    let frame = hud.type_keys(vec![UiKeyboardEvent::SelectAll]);
    assert_eq!(shown(&frame), ("éa 日n".into(), "éa 日n".into(), Some(5)));
}

#[test]
fn typing_pasting_and_deleting_replace_the_selection() {
    let select = [key(UiKey::Home), key(UiKey::ArrowRight)];
    let select = select
        .into_iter()
        .chain([key(UiKey::ShiftArrowRight), key(UiKey::ShiftArrowRight)]);
    let cases = [
        (text("x"), "日xb", 2),
        // The field holds 8 characters, and the selection makes room.
        (text("ééé\nééééé"), "日ééééééb", 7),
        (key(UiKey::Backspace), "日b", 1),
        (key(UiKey::Delete), "日b", 1),
        // Nothing in this paste can go into a field.
        (text("\n"), "日éab", 3),
    ];
    for (event, value, caret) in cases {
        let mut hud = Harness::focused("日éab");
        let frame = hud.type_keys(select.clone().chain([event.clone()]).collect());
        let (shown, _, shown_caret) = shown(&frame);
        assert_eq!(
            (shown.as_str(), shown_caret),
            (value, Some(caret)),
            "{event:?}"
        );
        assert_eq!(frame.text("name"), Some(value));
    }
}

#[test]
fn copy_and_cut_hand_the_selection_to_the_host() {
    let mut hud = Harness::focused("日éab");
    let nothing = hud.type_keys(vec![UiKeyboardEvent::Copy, UiKeyboardEvent::Cut]);
    assert_eq!(nothing.copied_text, None);
    assert_eq!(nothing.text("name"), Some("日éab"));

    let select = [
        key(UiKey::Home),
        key(UiKey::ShiftArrowRight),
        key(UiKey::ShiftArrowRight),
    ];
    hud.type_keys(select.into());
    let copied = hud.type_keys(vec![UiKeyboardEvent::Copy]);
    assert_eq!(copied.copied_text.as_deref(), Some("日é"));
    assert_eq!(shown(&copied), ("日éab".into(), "日é".into(), Some(2)));

    let cut = hud.type_keys(vec![UiKeyboardEvent::Cut]);
    assert_eq!(cut.copied_text.as_deref(), Some("日é"));
    assert_eq!(shown(&cut), ("ab".into(), "".into(), Some(0)));
    assert!(cut.response("name").changed);
    assert_eq!(hud.type_keys(Vec::new()).copied_text, None);
}

#[test]
fn an_unfocused_field_copies_nothing() {
    let mut hud = Harness::new("Al");
    let frame = hud.type_keys(vec![UiKeyboardEvent::SelectAll, UiKeyboardEvent::Copy]);
    assert_eq!(frame.copied_text, None);
    assert_eq!(shown(&frame), ("Al".into(), "".into(), None));
}

#[test]
fn a_click_puts_the_caret_between_the_characters_it_lands_on() {
    let value = "Wi日éa";
    for index in 0..5 {
        let (x, y) = before(value, index);
        let mut hud = Harness::new(value);
        let frame = hud.click(x, y);
        assert_eq!(shown(&frame).2, Some(index), "before {index}");
        let frame = hud.click(x + 3.0, y);
        assert_eq!(shown(&frame), (value.into(), "".into(), Some(index + 1)));
    }
}

#[test]
fn dragging_selects_from_the_press_to_the_pointer() {
    let value = "Wi日éa";
    let mut hud = Harness::new(value);
    hud.frame(Some(before(value, 1)), true, Vec::new());
    let dragged = hud.frame(Some(before(value, 3)), true, Vec::new());
    assert_eq!(shown(&dragged), (value.into(), "i日".into(), Some(3)));
    // Outside the field the drag goes on, to either side.
    let left = hud.frame(Some((-50.0, 300.0)), true, Vec::new());
    assert_eq!(shown(&left), (value.into(), "W".into(), Some(0)));
    // The movement that comes with the release counts.
    let released = hud.frame(Some((400.0, 300.0)), false, Vec::new());
    assert_eq!(shown(&released), (value.into(), "i日éa".into(), Some(5)));
    let moved = hud.frame(Some((0.0, 20.0)), false, Vec::new());
    assert_eq!(shown(&moved), shown(&released));
    // A click selects nothing again.
    let (x, y) = before(value, 2);
    assert_eq!(shown(&hud.click(x, y)).1, "");
}

#[test]
fn a_drag_from_a_button_selects_nothing() {
    let mut hud = Harness::focused("Al");
    hud.frame(Some((50.0, 60.0)), true, Vec::new());
    let frame = hud.frame(Some((20.0, 20.0)), true, Vec::new());
    assert_eq!(shown(&frame), ("Al".into(), "".into(), None));
}

#[test]
fn a_double_click_selects_the_word_under_it() {
    let value = "né 日本_1, x";
    let cases = [(0, "né"), (1, "né"), (4, "日本_1"), (6, "日本_1"), (9, "x")];
    for (index, word) in cases {
        let frame = Harness::new(value).double_click(over(value, index));
        assert_eq!(shown(&frame).1, word, "over {index}");
    }
    let frame = Harness::new("a --  b").double_click(before("a --  b", 3));
    assert_eq!(shown(&frame).1, "--");
    let frame = Harness::new("").double_click((20.0, 20.0));
    assert_eq!(shown(&frame), ("Your name".into(), "".into(), Some(0)));
}

#[test]
fn a_long_value_scrolls_only_as_far_as_the_caret_needs() {
    let value = "The quick brown fox jumps over the lazy dog";
    let mut hud = Harness::new(value);
    let scrolled = field_paint(&hud.click(190.0, 20.0));
    let end = field_paint(&hud.type_keys(vec![key(UiKey::End)]));
    assert!(end.scroll > scrolled.scroll);

    // A click on scrolled text puts the caret under the pointer and leaves the
    // text where it is.
    let clicked = field_paint(&hud.click(100.0, 20.0));
    assert_eq!(clicked.scroll, end.scroll);
    let caret = clicked.caret.unwrap();
    let start: String = value.chars().take(caret).collect();
    let width = UiContext::default().measure_text(clicked.font, clicked.font_size, &start);
    let caret_x = clicked.rect.min.x + width.width - clicked.scroll;
    assert!((caret_x - 100.0).abs() < 8.0, "the caret is at {caret_x}");

    let home = field_paint(&hud.type_keys(vec![key(UiKey::Home)]));
    assert_eq!((home.scroll, home.caret), (0.0, Some(0)));
}

#[test]
fn a_value_the_game_changes_leaves_the_selection_of_a_focused_field() {
    let mut hud = Harness::focused("日éab");
    hud.type_keys(vec![UiKeyboardEvent::SelectAll]);
    hud.name = "x".to_owned();
    let frame = hud.type_keys(vec![UiKeyboardEvent::Copy]);
    assert_eq!(shown(&frame), ("日éab".into(), "日éab".into(), Some(4)));
    assert_eq!(frame.copied_text.as_deref(), Some("日éab"));

    // Focused again, the field starts from the game's value.
    hud.type_keys(vec![key(UiKey::Escape)]);
    let frame = hud.click(190.0, 20.0);
    assert_eq!(shown(&frame), ("x".into(), "".into(), Some(1)));
}

/// A field 200 wide with a 16 wide icon, a gap of 8 on both sides of its text and
/// a button of 24.
fn search_field() -> Element {
    let sized =
        |element: Element, side: f32| element.width(UiLength::Px(side)).height(UiLength::Px(side));
    let field = TextField::new("search", "abc")
        .leading(sized(image("icon"), 16.0))
        .trailing(sized(button("x").id("clear"), 24.0))
        .build()
        .width(UiLength::Px(200.0));
    column().child(field)
}

fn hud() -> Hud {
    Hud::new(Theme::default(), UiSize::new(640.0, 360.0))
}

#[test]
fn a_field_lays_its_parts_out_around_its_text_in_one_box() {
    let frame = hud().frame(&search_field(), UiInput::default());
    let field = rect(&frame, "search");
    // As high as the button and the padding.
    assert_eq!(field.size(), UiSize::new(200.0, 32.0));
    let text = field_paint(&frame).rect;
    assert_eq!(
        (text.min.x, text.max.x),
        (8.0 + 16.0 + 8.0, 192.0 - 24.0 - 8.0)
    );
    assert_eq!(rect(&frame, "clear").max.x, 192.0);
}

#[test]
fn a_press_on_the_box_outside_a_button_focuses_the_text() {
    let root = search_field();
    // The padding, the icon, the text, and the gap before the button.
    for x in [2.0, 15.0, 100.0, 164.0] {
        let mut hud = hud();
        let frame = hud.click(&root, x, 14.0);
        assert_eq!(focused(&frame), Some("search"), "at {x}");
        // Before the text the caret goes to its start, and after it to its end.
        let caret = if x < 30.0 { 0 } else { 3 };
        assert_eq!(field_paint(&frame).caret, Some(caret), "at {x}");
    }
    let mut hud = hud();
    let frame = hud.click(&root, 180.0, 14.0);
    assert!(frame.clicked("clear"));
    assert!(!frame.response("search").focused);
}

#[test]
fn a_press_on_the_padding_of_a_field_without_parts_focuses_it() {
    let mut hud = Harness::new("Al");
    assert!(hud.click(3.0, 2.0).response("name").focused);
}

#[test]
fn the_focus_mark_goes_around_the_box_and_nothing_inside_it() {
    let with_border = |field: Element| field.border(Border::solid(UiColor::BLACK, 1.0));
    for own_border in [false, true] {
        let mut root = search_field();
        if own_border {
            root = column().child(with_border(root.children.remove(0)));
        }
        let frame = hud().frame(&root, focus("search"));
        let field = rect(&frame, "search");
        let marks: Vec<_> = frame
            .paint_commands
            .iter()
            .filter_map(|command| match command {
                PaintCommand::StrokeRect { rect, border, .. } if border.color == FOCUS_COLOR => {
                    Some(*rect)
                }
                _ => None,
            })
            .collect();
        assert_eq!(marks.len(), 1);
        assert!(marks[0].min.x <= field.min.x && marks[0].max.x >= field.max.x);
        assert!(marks[0].min.y <= field.min.y && marks[0].max.y >= field.max.y);
    }
}

#[test]
fn the_text_of_a_field_with_parts_scrolls_and_is_cut_in_its_own_space() {
    let long = "a".repeat(60);
    let field = TextField::new("search", &long)
        .leading(text_element("X"))
        .build()
        .width(UiLength::Px(100.0));
    let root = column().child(field);
    let frame = hud().frame(&root, focus("search"));
    let paint = field_paint(&frame);
    // 60 letters of 8, less the space for them, and room for the caret.
    assert_eq!(paint.scroll, 480.0 - paint.rect.width() + 1.0);
    let clips = frame.paint_commands.iter();
    assert!(clips
        .into_iter()
        .any(|command| *command == PaintCommand::PushClip(paint.rect)));
}

#[test]
fn ctrl_moves_and_deletes_by_words() {
    let value = "let höhe = a_b(c);  x";
    let starts = |key: UiKey, from: usize| {
        let mut edit = TextEditState::new(value);
        edit.place_caret(from);
        let mut stops = Vec::new();
        for _ in 0..20 {
            edit.apply(&[UiKeyboardEvent::Key(key)], None);
            stops.push(edit.caret);
        }
        stops.dedup();
        stops
    };
    assert_eq!(
        starts(UiKey::CtrlArrowRight, 0),
        [4, 9, 11, 14, 15, 16, 20, 21]
    );
    assert_eq!(
        starts(UiKey::CtrlArrowLeft, 21),
        [20, 16, 15, 14, 11, 9, 4, 0]
    );

    let edited = |keys: &[UiKey]| {
        let mut edit = TextEditState::new("one two  three");
        edit.place_caret(9);
        let keys: Vec<_> = keys.iter().copied().map(key).collect();
        edit.apply(&keys, None);
        (edit.value, edit.caret)
    };
    assert_eq!(edited(&[UiKey::CtrlBackspace]), ("one three".into(), 4));
    assert_eq!(edited(&[UiKey::CtrlDelete]), ("one two  ".into(), 9));
    // They remove a selection as the plain keys do.
    let selected = [UiKey::CtrlShiftArrowLeft, UiKey::CtrlBackspace];
    assert_eq!(edited(&selected), ("one three".into(), 4));
    let selected = [UiKey::CtrlShiftArrowRight, UiKey::Backspace];
    assert_eq!(edited(&selected), ("one two  ".into(), 9));
}
