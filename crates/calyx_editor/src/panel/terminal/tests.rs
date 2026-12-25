use super::*;
use crate::ui::test_screen::{empty_project, rect, texts_in, TestScreen};

/// A console whose lines come from the test alone.
struct TestConsole(Console);

impl Screen for TestConsole {
    fn prepare(&mut self, input: &mut UiInput, held: Held, state: &mut EditorAppState) {
        // Past every line that other tests log.
        let next = std::mem::replace(&mut self.0.next, u64::MAX);
        self.0.prepare(input, held, state);
        self.0.next = next;
    }

    fn build(&self, ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element {
        self.0.build(ui, theme, state)
    }

    fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        self.0.update(frame, state);
    }
}

impl TestConsole {
    fn new() -> Self {
        Self(Console::default())
    }

    fn log(&mut self, level: Level, message: &str) {
        let entry = LogEntry {
            timestamp: "2026-12-24 12:41:07.250".into(),
            level,
            target: "calyx_editor::session".into(),
            message: message.into(),
        };
        let number = self.0.next;
        self.0.add([(number, entry)]);
    }
}

/// The messages of the lines in view.
fn messages(frame: &UiFrame) -> Vec<&str> {
    let texts = texts_in(frame, LINES);
    texts.chunks(3).map(|line| line[2]).collect()
}

fn scroll(screen: &mut TestScreen, console: &mut TestConsole, state: &mut EditorAppState, by: f32) {
    let list = rect(&screen.show(console, state), LINES).unwrap();
    let input = UiInput {
        pointer_position: Some(list.center()),
        scroll: by,
        ..Default::default()
    };
    screen.frame(console, state, input, Held::default());
}

#[test]
fn the_console_shows_the_lines_that_pass_the_level_and_the_text() {
    let (_project, mut state) = empty_project();
    let state = &mut *state;
    let screen = &mut TestScreen::new(600.0, 300.0);
    let console = &mut TestConsole::new();
    console.log(Level::Error, "No assembly");
    console.log(Level::Warn, "Slow frame");
    console.log(Level::Info, "Opened the arena");
    console.log(Level::Debug, "Frame 12");
    assert_eq!(
        messages(&screen.show(console, state)),
        ["No assembly", "Slow frame", "Opened the arena"]
    );

    screen.type_into(console, state, SEARCH, "FRAME");
    assert_eq!(messages(&screen.show(console, state)), ["Slow frame"]);
    // The search also finds what only the whole line shows.
    screen.click(console, state, &format!("{SEARCH}/clear"));
    screen.type_into(console, state, SEARCH, "editor::session");
    assert_eq!(messages(&screen.show(console, state)).len(), 3);
    screen.click(console, state, &format!("{SEARCH}/clear"));

    screen.click(console, state, LEVEL);
    screen.show(console, state);
    // The first level, which the open list marks after two steps up from Info.
    for key in [UiKey::ArrowUp, UiKey::ArrowUp, UiKey::Enter] {
        screen.key(console, state, key);
    }
    assert_eq!(messages(&screen.show(console, state)), ["No assembly"]);
}

#[test]
fn the_console_follows_new_lines_unless_it_is_scrolled_away() {
    let (_project, mut state) = empty_project();
    let state = &mut *state;
    let screen = &mut TestScreen::new(600.0, 300.0);
    let console = &mut TestConsole::new();
    for index in 0..HISTORY {
        console.log(Level::Info, &format!("line {index}"));
    }
    let last = |frame: &UiFrame| messages(frame).last().map(|it| it.to_string());
    assert_eq!(last(&screen.show(console, state)).unwrap(), "line 999");
    console.log(Level::Info, "new");
    assert_eq!(last(&screen.show(console, state)).unwrap(), "new");

    scroll(screen, console, state, 2200.0);
    let frame = screen.show(console, state);
    let before: Vec<_> = messages(&frame).iter().map(|it| it.to_string()).collect();
    assert!(!before.contains(&"new".to_string()));
    for _ in 0..HISTORY / 2 {
        console.log(Level::Info, "later");
    }
    assert_eq!(messages(&screen.show(console, state)), before);

    scroll(screen, console, state, -1e6);
    assert_eq!(last(&screen.show(console, state)).unwrap(), "later");
    console.log(Level::Info, "last");
    assert_eq!(last(&screen.show(console, state)).unwrap(), "last");
    assert_eq!(console.0.lines.len(), HISTORY);
}

#[test]
fn a_selected_line_shows_its_whole_text_and_can_be_copied() {
    let (_project, mut state) = empty_project();
    let state = &mut *state;
    let screen = &mut TestScreen::new(400.0, 300.0);
    let console = &mut TestConsole::new();
    let long = format!("It broke\n{}", "a long reason ".repeat(20));
    console.log(Level::Error, &long);
    console.log(Level::Info, "Next");
    assert_eq!(messages(&screen.show(console, state)), ["It broke", "Next"]);

    screen.click(console, state, &line_id(0));
    let frame = screen.show(console, state);
    assert_eq!(texts_in(&frame, WHOLE), [long.as_str()]);

    let line = format!("2026-12-24 12:41:07.250 ERROR calyx_editor::session - {long}");
    screen.click(console, state, COPY);
    let copied = [EditorAction::CopyText(line)];
    assert_eq!(std::mem::take(&mut state.requested_actions), copied);

    // Ctrl+C copies the line that was clicked, and the arrows go on from it.
    screen.click(console, state, &line_id(1));
    screen.key(console, state, UiKey::ArrowUp);
    assert_eq!(console.0.selected, Some(0));
    screen.keyboard(console, state, UiKeyboardEvent::Copy, Held::default());
    assert_eq!(state.requested_actions, copied);

    screen.click(console, state, CLOSE);
    let frame = screen.show(console, state);
    assert!(rect(&frame, WHOLE).is_none());
}

#[test]
fn a_line_after_missing_ones_can_be_selected_and_copied() {
    let (_project, mut state) = empty_project();
    let state = &mut *state;
    let screen = &mut TestScreen::new(400.0, 300.0);
    let console = &mut TestConsole::new();
    console.log(Level::Info, "Before");
    // These lines were dropped by the engine before the console read them.
    console.0.next += 2;
    for message in ["After", "Later", "Last"] {
        console.log(Level::Info, message);
    }

    screen.click(console, state, &line_id(3));
    let frame = screen.show(console, state);
    assert_eq!(texts_in(&frame, WHOLE), ["After"]);
    screen.click(console, state, COPY);
    let line = "2026-12-24 12:41:07.250 INFO  calyx_editor::session - After".into();
    assert_eq!(state.requested_actions, [EditorAction::CopyText(line)]);
}

#[test]
fn the_log_stays_in_view_beside_a_long_line_in_a_low_panel() {
    let (_project, mut state) = empty_project();
    let state = &mut *state;
    let screen = &mut TestScreen::new(400.0, 170.0);
    let console = &mut TestConsole::new();
    console.log(Level::Error, &"a long reason ".repeat(100));
    screen.click(console, state, &line_id(0));
    let frame = screen.show(console, state);
    let log = rect(&frame, LINES).unwrap();
    assert!(log.height() >= 2.0 * LINE_HEIGHT, "{log:?}");
    let whole = rect(&frame, WHOLE).unwrap();
    assert!(
        whole.height() >= LINE_HEIGHT && whole.max.y <= 170.0,
        "{whole:?}"
    );
}
