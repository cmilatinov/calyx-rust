use crate::ui::runtime::tests::{focused, form, key, text, Harness};
use crate::ui::*;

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
