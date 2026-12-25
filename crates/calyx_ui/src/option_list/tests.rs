use super::*;
use crate::gamepad::{GamepadButton, GamepadFrame, GamepadState};
use crate::tests::hud::{key, painted_text, pointer, rect, style, typed, Hud};
use crate::*;

const VIEW: UiSize = UiSize::new(600.0, 600.0);
const FRUIT: [&str; 7] = [
    "Apple",
    "Banana",
    "Blueberry",
    "Cherry",
    "Elderberry",
    "Fig",
    "Grape",
];

/// A button at the top of the view with a list of fruit.
struct Test {
    hud: Hud,
    options: Vec<&'static str>,
    chosen: Vec<&'static str>,
    multiple: bool,
    open: bool,
    /// Where the button is.
    top: f32,
}

impl Test {
    fn new(options: &[&'static str], chosen: &[&'static str]) -> Self {
        let mut test = Self {
            hud: Hud::new(Theme::default(), VIEW),
            options: options.to_vec(),
            chosen: chosen.to_vec(),
            multiple: false,
            open: false,
            top: 0.0,
        };
        let (x, y) = (20.0, 10.0);
        test.frame(pointer(x, y, false));
        test.frame(pointer(x, y, true));
        assert!(test.frame(pointer(x, y, false)).clicked("fruit"));
        test.open = true;
        test
    }

    /// The frame of a list that just opened.
    fn opened(options: &[&'static str], chosen: &[&'static str]) -> (Self, UiFrame) {
        let mut test = Self::new(options, chosen);
        let frame = test.frame(UiInput::default());
        (test, frame)
    }

    fn frame(&mut self, input: UiInput) -> UiFrame {
        let options = &self.options;
        let (chosen, multiple, open, top) = (&self.chosen, self.multiple, self.open, self.top);
        self.hud.build_frame(input, |ui| {
            let list = open.then(|| {
                let options = options.iter().map(|name| ListOption::new(*name, *name));
                OptionList::new("list")
                    .options(options)
                    .chosen(chosen.iter().copied())
                    .multiple(multiple)
                    .build(ui)
            });
            let button = Combobox::new("fruit", "Fruit").build();
            column()
                .padding(EdgeInsets {
                    top,
                    ..EdgeInsets::ZERO
                })
                .align_items(AlignItems::Start)
                .child(button.width(UiLength::Px(120.0)).children(list))
        })
    }

    fn press(&mut self, pressed: UiKey) -> UiFrame {
        self.frame(key(pressed))
    }

    fn marked(&self) -> Option<&str> {
        let marked = self.hud.runtime.state.marked_option.as_ref()?;
        marked.as_str().strip_prefix("list-option-")
    }
}

fn row_id(option: &str) -> String {
    format!("list-option-{option}")
}

fn rows(frame: &UiFrame) -> Vec<&'static str> {
    let shown = |name: &&&str| frame.layout.find(&row_id(name).into()).is_some();
    FRUIT.iter().filter(shown).copied().collect()
}

/// The texts painted in the row of `option`, from the left.
fn pieces(frame: &UiFrame, option: &str) -> Vec<(String, UiFont)> {
    let row = rect(frame, &row_id(option));
    let texts = frame.paint_commands.iter().filter_map(|it| match it {
        PaintCommand::Text(text) => Some(text),
        _ => None,
    });
    let texts = texts.filter(|text| row.contains(text.position));
    texts.map(|text| (text.text.clone(), text.font)).collect()
}

#[test]
fn text_is_found_anywhere_in_upper_or_lower_case() {
    for (label, query, found) in [
        ("Blueberry", "BERRY", Some("berry")),
        ("Rigid Body", " id b", Some("id B")),
        ("Straße", "ß", Some("ß")),
        ("ÉCLAIR", "éc", Some("ÉC")),
        ("İstanbul", "stan", Some("stan")),
        ("aab", "ab", Some("ab")),
        ("Fig", "figs", None),
        ("Fig", "", Some("")),
        ("", "a", None),
    ] {
        let range = find_ignoring_case(label, &folded(query));
        assert_eq!(range.map(|range| &label[range]), found, "{label} {query}");
    }
}

#[test]
fn an_opened_list_marks_the_chosen_option_and_searches_at_once() {
    let (test, frame) = Test::opened(&FRUIT, &["Cherry"]);
    assert_eq!(test.marked(), Some("Cherry"));
    assert_eq!(frame.focused(), Some(&"list-search".into()));
    assert!(frame.captured_keyboard);
    assert_eq!(rows(&frame), FRUIT);
}

#[test]
fn typing_filters_the_options_and_marks_the_first_match() {
    let (mut test, _) = Test::opened(&FRUIT, &["Cherry"]);
    // The same frame shows it.
    let frame = test.frame(typed("BERRY"));
    assert_eq!(rows(&frame), ["Blueberry", "Elderberry"]);
    assert_eq!(test.marked(), Some("Blueberry"));
    let regular = Theme::default().text.body.font;
    assert_eq!(
        pieces(&frame, "Blueberry"),
        [("Blue".into(), regular), ("berry".into(), UiFont::Bold)]
    );
    let frame = test.frame(typed("x"));
    assert_eq!(rows(&frame), [""; 0]);
    painted_text(&frame, "Nothing matches \"BERRYx\"");
    // Enter has nothing to pick.
    let entered = test.press(UiKey::Enter);
    assert_eq!(entered.picked("list"), None);
    assert!(!entered.close_requested("list"));
    let frame = test.press(UiKey::Backspace);
    assert_eq!(rows(&frame).len(), 2);
}

#[test]
fn arrows_move_the_mark_while_the_player_types() {
    let (mut test, _) = Test::opened(&FRUIT, &[]);
    assert_eq!(test.marked(), Some("Apple"));
    test.press(UiKey::ArrowUp);
    assert_eq!(test.marked(), Some("Grape"));
    test.press(UiKey::ArrowDown);
    let frame = test.press(UiKey::ArrowDown);
    assert_eq!(test.marked(), Some("Banana"));
    let hovered = Theme::default().option.hovered.background;
    assert_eq!(style(&frame, &row_id("Banana")).background, hovered);
    assert_eq!(frame.focused(), Some(&"list-search".into()));
    let picked = test.press(UiKey::Enter);
    assert_eq!(picked.picked("list"), Some("Banana"));
    assert!(picked.close_requested("list"));
}

#[test]
fn keys_of_one_frame_act_in_their_order() {
    let (mut test, _) = Test::opened(&FRUIT, &[]);
    let input = UiInput {
        keyboard: vec![
            UiKeyboardEvent::Text("berry".into()),
            UiKeyboardEvent::Key(UiKey::ArrowDown),
            UiKeyboardEvent::Key(UiKey::Enter),
        ],
        ..Default::default()
    };
    assert_eq!(test.frame(input).picked("list"), Some("Elderberry"));
}

#[test]
fn escape_closes_and_gives_focus_back_and_the_search_is_forgotten() {
    let (mut test, _) = Test::opened(&FRUIT, &[]);
    test.frame(typed("fig"));
    assert!(test.press(UiKey::Escape).close_requested("list"));
    test.open = false;
    assert_eq!(
        test.frame(UiInput::default()).focused(),
        Some(&"fruit".into())
    );
    test.open = true;
    assert_eq!(rows(&test.frame(UiInput::default())), FRUIT);
}

#[test]
fn a_click_picks_and_the_search_field_keeps_focus() {
    let (mut test, frame) = Test::opened(&FRUIT, &[]);
    let at = rect(&frame, &row_id("Fig")).center();
    test.frame(pointer(at.x, at.y, false));
    assert_eq!(test.marked(), Some("Fig"));
    let pressed = test.frame(pointer(at.x, at.y, true));
    assert_eq!(pressed.focused(), Some(&"list-search".into()));
    let clicked = test.frame(pointer(at.x, at.y, false));
    assert_eq!(clicked.picked("list"), Some("Fig"));
    assert!(clicked.close_requested("list"));
}

#[test]
fn a_resting_pointer_does_not_take_the_mark_back() {
    let (mut test, frame) = Test::opened(&FRUIT, &[]);
    let at = rect(&frame, &row_id("Fig")).center();
    test.frame(pointer(at.x, at.y, false));
    let input = UiInput {
        pointer_position: Some(at),
        ..key(UiKey::ArrowUp)
    };
    test.frame(input);
    test.frame(pointer(at.x, at.y, false));
    assert_eq!(test.marked(), Some("Elderberry"));
}

#[test]
fn a_list_with_multiple_choices_stays_open() {
    let mut test = Test::new(&FRUIT, &["Apple", "Fig"]);
    test.multiple = true;
    let frame = test.frame(UiInput::default());
    let look = Theme::default().option;
    assert_eq!(
        style(&frame, &row_id("Fig")).background,
        look.selected.background
    );
    // The first chosen one is marked too.
    let marked = style(&frame, &row_id("Apple")).background;
    assert_eq!(marked, look.selected_and_marked().background);
    assert_ne!(look.selected.background, look.hovered.background);
    let picked = test.press(UiKey::Enter);
    assert_eq!(picked.picked("list"), Some("Apple"));
    assert!(!picked.close_requested("list"));
}

#[test]
fn a_short_list_has_no_search_field_and_takes_the_keys() {
    let (mut test, frame) = Test::opened(&FRUIT[..5], &["Banana"]);
    assert!(frame.layout.find(&"list-search".into()).is_none());
    assert!(frame.captured_keyboard);
    test.press(UiKey::ArrowDown);
    let picked = test.press(UiKey::Space);
    assert_eq!(picked.picked("list"), Some("Blueberry"));
}

#[test]
fn a_gamepad_marks_and_picks() {
    let (mut test, _) = Test::opened(&FRUIT[..5], &[]);
    let mut press = |button| {
        let mut state = GamepadState::default();
        state.set_button(button, true);
        let mut gamepad = GamepadFrame::default();
        gamepad.advance(state);
        let input = UiInput {
            gamepad,
            ..Default::default()
        };
        test.frame(input)
    };
    press(GamepadButton::DPadDown);
    let picked = press(GamepadButton::South);
    assert_eq!(picked.picked("list"), Some("Banana"));
}

/// Eighty options whose ids and labels are numbers.
fn numbers() -> Vec<&'static str> {
    (0..80).map(|n| &*format!("n{n:02}").leak()).collect()
}

#[test]
fn a_long_list_opens_at_the_chosen_option_and_scrolls_with_the_mark() {
    let (mut test, frame) = Test::opened(&numbers(), &["n40"]);
    let view = |frame: &UiFrame| rect(frame, "list-rows");
    let row = |frame: &UiFrame, name: &str| rect(frame, &row_id(name));
    let middle = row(&frame, "n40").center().y - view(&frame).center().y;
    assert!(middle.abs() < row(&frame, "n40").height(), "{middle}");
    // No row is cut at the top.
    let hidden = (row(&frame, "n40").min.y - view(&frame).min.y) / (16.0 * ROW_HEIGHT + 1.0);
    assert!((hidden - hidden.round()).abs() < 0.01, "{hidden}");
    for _ in 0..20 {
        test.press(UiKey::ArrowDown);
    }
    let frame = test.frame(UiInput::default());
    assert!((row(&frame, "n60").max.y - view(&frame).max.y).abs() < 0.1);
    // Typing starts at the top again.
    let frame = test.frame(typed("n"));
    assert!((row(&frame, "n00").min.y - view(&frame).min.y).abs() < 0.1);
}

#[test]
fn the_list_opens_upward_and_stays_there_without_room_below() {
    let mut test = Test::new(&FRUIT, &[]);
    test.top = 540.0;
    let frame = test.frame(UiInput::default());
    let (button, list) = (rect(&frame, "fruit"), rect(&frame, "list"));
    assert!(list.max.y <= button.min.y);
    let frame = test.frame(typed("fig"));
    let shorter = rect(&frame, "list");
    assert!((shorter.max.y - list.max.y).abs() < 0.01);
    assert!(shorter.height() < list.height());
}

#[test]
fn a_list_without_enough_room_on_either_side_is_lower() {
    let mut test = Test::new(&numbers(), &[]);
    test.hud.view.height = 300.0;
    test.top = 100.0;
    let frame = test.frame(UiInput::default());
    let (button, list) = (rect(&frame, "fruit"), rect(&frame, "list"));
    assert!(list.min.y >= button.max.y && list.max.y <= 300.0);
    let rows = rect(&frame, "list-rows");
    assert!(rows.height() > 0.0 && rows.max.y <= list.max.y);
    let search = rect(&frame, "list-search");
    assert!(search.height() >= 16.0 * ROW_HEIGHT);
}

fn list_of(option: ListOption, width: f32) -> UiFrame {
    let mut hud = Hud::new(Theme::default(), VIEW);
    let mut option = Some(option);
    hud.build_frame(UiInput::default(), |ui| {
        let list = OptionList::new("list").options(option.take()).build(ui);
        let button = button("Add").id("add").width(UiLength::Px(width));
        column()
            .align_items(AlignItems::Start)
            .child(button.children([list]))
    })
}

#[test]
fn a_list_is_as_wide_as_its_button_or_its_labels() {
    let wide = list_of(ListOption::new("a", "Short"), 500.0);
    assert_eq!(rect(&wide, "list").width(), 500.0);
    let label = "a label of forty letters and some spaces";
    let long = list_of(ListOption::new("a", label), 40.0);
    // A letter is half a font size wide in tests.
    assert!(rect(&long, "list").width() > 40.0 * 8.0);
}

#[test]
fn a_label_with_too_little_space_is_cut_and_its_hint_hidden() {
    let label = "x".repeat(200);
    let frame = list_of(ListOption::new("a", label.as_str()).hint("folder"), 40.0);
    let texts = pieces(&frame, "a");
    assert_eq!(texts.len(), 1);
    let row = rect(&frame, &row_id("a"));
    let text = painted_text(&frame, &label);
    let end = text.position.x + text.max_width.unwrap();
    assert!(end <= row.max.x && rect(&frame, "list").width() < VIEW.width);
}

#[test]
fn groups_have_their_name_over_their_first_option() {
    let mut hud = Hud::new(Theme::default(), VIEW);
    let mut frame = |query: &str| {
        let input = if query.is_empty() {
            UiInput::default()
        } else {
            typed(query)
        };
        hud.build_frame(input, |ui| {
            let options = [
                ("Camera", "Rendering"),
                ("Light", "Rendering"),
                ("Collider", "Physics"),
                ("Joint", "Physics"),
                ("Rigid body", "Physics"),
                ("Script", "Game"),
            ];
            let options = options.map(|(name, group)| ListOption::new(name, name).group(group));
            let list = OptionList::new("list").options(options).build(ui);
            container().child(button("Add").id("add").children([list]))
        })
    };
    let all = frame("");
    for group in ["Rendering", "Physics", "Game"] {
        painted_text(&all, group);
    }
    let light = rect(&all, &row_id("Light"));
    let collider = rect(&all, &row_id("Collider"));
    // One pixel lies between rows, and one row between the groups.
    assert!((collider.min.y - light.max.y - light.height() - 2.0).abs() < 0.01);
    let some = frame("joint");
    let shows = |name: &str| {
        let is_name = |it: &PaintCommand| matches!(it, PaintCommand::Text(it) if it.text == name);
        some.paint_commands.iter().any(is_name)
    };
    assert!(shows("Physics") && !shows("Rendering"));
}
