use crate::runtime::tests::{focused, form, key, text, Harness};
use crate::*;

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
fn a_field_that_keeps_focus_starts_over_from_the_game_s_value_after_enter() {
    fn chat(value: &str) -> Element {
        TextField::new("chat", value).keep_focus_on_submit().build()
    }
    let mut hud = Harness::new(|| chat(""));
    hud.focus("chat");
    let sent = hud.keys([text("hello"), key(UiKey::Enter)]);
    assert!(sent.submitted("chat"));
    assert_eq!(sent.text("chat"), Some("hello"));
    assert_eq!(focused(&sent), Some("chat"));

    let next = hud.keys([text("b")]);
    assert!(!next.submitted("chat"));
    assert_eq!(next.text("chat"), Some("b"));

    hud.keys([key(UiKey::Enter)]);
    hud.build = || chat("kept");
    assert_eq!(hud.keys([]).text("chat"), Some("kept"));
}

#[test]
fn a_submitted_field_that_keeps_focus_drops_its_selection() {
    fn chat(value: &str) -> Element {
        TextField::new("chat", value).keep_focus_on_submit().build()
    }
    let mut hud = Harness::new(|| chat("a long message"));
    hud.focus("chat");
    hud.keys([UiKeyboardEvent::SelectAll, key(UiKey::Enter)]);
    hud.build = || chat("é");
    let frame = hud.keys([UiKeyboardEvent::Cut, text("!")]);
    assert_eq!(frame.copied_text, None);
    assert_eq!(frame.text("chat"), Some("é!"));
}

const UNDO: UiKeyboardEvent = UiKeyboardEvent::Undo;
const REDO: UiKeyboardEvent = UiKeyboardEvent::Redo;

fn typed(value: &str) -> Vec<UiKeyboardEvent> {
    value.chars().map(|it| text(&it.to_string())).collect()
}

/// The values of the field "name", which starts as "Al", after each of `steps`.
fn values(steps: impl IntoIterator<Item = Vec<UiKeyboardEvent>>) -> Vec<String> {
    let mut hud = Harness::new(form);
    hud.focus("name");
    let steps = steps.into_iter();
    steps
        .map(|keys| hud.keys(keys).text("name").unwrap().to_owned())
        .collect()
}

#[test]
fn undo_takes_back_a_word_at_a_time_and_redo_makes_it_again() {
    let back_and_forth = [typed(" one two"), vec![UNDO], vec![UNDO], vec![UNDO]];
    let again = [vec![REDO], vec![REDO], vec![REDO]];
    assert_eq!(
        values(back_and_forth.into_iter().chain(again)),
        [
            "Al one two",
            "Al one ",
            "Al ",
            "Al",
            "Al ",
            "Al one ",
            "Al one two"
        ]
    );
}

#[test]
fn undo_takes_back_a_run_of_the_same_key_and_what_it_replaced() {
    let backspace = key(UiKey::Backspace);
    let steps = [
        typed("ice"),
        vec![backspace.clone(), backspace],
        vec![text("ex"), text("is")],
        vec![UiKeyboardEvent::SelectAll, text("B")],
        vec![UNDO],
        vec![UNDO],
        vec![UNDO],
        vec![UNDO],
        vec![UNDO],
    ];
    assert_eq!(
        values(steps),
        ["Alice", "Ali", "Aliexis", "B", "Aliexis", "Aliex", "Ali", "Alice", "Al"]
    );
}

#[test]
fn undo_puts_the_caret_and_the_selection_back() {
    let steps = [
        vec![key(UiKey::Home), key(UiKey::ShiftArrowRight), text("B")],
        vec![UNDO, text("C")],
    ];
    assert_eq!(values(steps), ["Bl", "Cl"]);
}

#[test]
fn an_edit_after_undo_forgets_what_was_undone() {
    let steps = [typed("ex"), vec![UNDO, text("i"), REDO], vec![UNDO]];
    assert_eq!(values(steps), ["Alex", "Ali", "Al"]);
}

#[test]
fn undo_reports_a_change_only_when_there_is_something_to_undo() {
    let mut hud = Harness::new(form);
    hud.focus("name");
    let nothing = hud.keys([UNDO]);
    assert!(!nothing.response("name").changed);
    // The shortcut is the field's all the same.
    assert!(nothing.captured_undo());
    hud.keys([text("i")]);
    assert!(hud.keys([UNDO]).response("name").changed);
    assert!(!hud.keys([text("i")]).captured_undo());
}

#[test]
fn undo_ends_with_the_focus_of_the_field() {
    let mut hud = Harness::new(form);
    hud.focus("name");
    hud.keys([text("i")]);
    let elsewhere = hud.focus("last");
    assert_eq!(focused(&elsewhere), Some("last"));
    // On a button the shortcut stays the host's.
    assert!(!hud.keys([UNDO]).captured_undo());
    hud.focus("name");
    assert_eq!(hud.keys([UNDO]).text("name"), Some("Al"));
}
