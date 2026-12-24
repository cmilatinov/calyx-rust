use crate::ui::runtime::tests::{focused, key};
use crate::ui::tests::hud::{focus, painted_text, rect, style, Hud};
use crate::ui::*;

const VIEW: UiSize = UiSize::new(400.0, 300.0);
/// A point on the button "under", which no dialog here covers with its panel.
const UNDER: (f32, f32) = (20.0, 20.0);
/// A point where nothing is, but for the dimmed view.
const EMPTY: (f32, f32) = (20.0, 280.0);

fn hud() -> Hud {
    Hud::new(Theme::default(), VIEW)
}

fn sized(element: Element, width: f32, height: f32) -> Element {
    element
        .width(UiLength::Px(width))
        .height(UiLength::Px(height))
}

fn under() -> Element {
    sized(button("under").id("under"), 60.0, 40.0)
}

/// `dialog` with the buttons `{id}-yes` and `{id}-no`.
fn with_buttons(dialog: Element) -> Element {
    let id = dialog.id.clone().unwrap();
    dialog.children(["yes", "no"].map(|answer| {
        let id = format!("{}-{answer}", id.as_str());
        sized(button(id.clone()).id(id), 100.0, 40.0)
    }))
}

/// The button "under", and over it the dialogs of `open`.
fn with_dialogs(open: &[&str]) -> Element {
    let dialogs = open.iter().map(|id| with_buttons(Dialog::new(*id).build()));
    column().id("root").child(under()).children(dialogs)
}

fn keys(keys: &[UiKey]) -> UiInput {
    UiInput {
        keyboard: keys.iter().copied().map(key).collect(),
        ..Default::default()
    }
}

fn pointer((x, y): (f32, f32), pointer_down: bool) -> UiInput {
    UiInput {
        pointer_position: Some(UiPoint::new(x, y)),
        pointer_down,
        ..Default::default()
    }
}

/// The middle of the element `id`, in points of the view.
fn middle(frame: &UiFrame, id: &str) -> (f32, f32) {
    let node = frame.layout.find(&id.into()).unwrap();
    let UiRect { min, max } = node.rect.scaled(node.scale);
    ((min.x + max.x) * 0.5, (min.y + max.y) * 0.5)
}

fn text_index(frame: &UiFrame, value: &str) -> usize {
    let is_it =
        |command: &PaintCommand| matches!(command, PaintCommand::Text(text) if text.text == value);
    frame.paint_commands.iter().position(is_it).unwrap()
}

/// Where the frame dims the view, in the order it paints.
fn dims(frame: &UiFrame) -> Vec<usize> {
    let dim = Theme::default().dialog_dim;
    let view = UiRect::from_min_size(UiPoint::ZERO, VIEW);
    let is_dim = |command: &PaintCommand| matches!(command, PaintCommand::FillRect { rect, color, .. } if *color == dim && *rect == view);
    let commands = frame.paint_commands.iter().enumerate();
    commands
        .filter(|(_, command)| is_dim(command))
        .map(|(index, _)| index)
        .collect()
}

#[test]
fn a_dialog_lies_in_the_middle_of_the_view_over_everything_it_dims() {
    let open = with_buttons(Dialog::new("quit").build());
    let root = column()
        .gap(10.0)
        .children([under(), open, text("after").id("after")]);
    let frame = hud().frame(&root, UiInput::default());

    let panel = rect(&frame, "quit");
    // Two buttons, the gap between them and the padding.
    let size = UiSize::new(148.0, 144.0);
    assert_eq!(panel.size(), size);
    assert_eq!(panel.min, UiPoint::new(126.0, 78.0));
    let look = Theme::default().dialog;
    assert_eq!(style(&frame, "quit").background, look.background);
    assert_eq!(style(&frame, "quit").border.color, look.border);
    // It takes no space, and no gap, where it is in the tree.
    assert_eq!(rect(&frame, "after").min.y, 50.0);

    let dim = dims(&frame);
    assert_eq!(dim.len(), 1);
    assert!(text_index(&frame, "under") < dim[0]);
    assert!(text_index(&frame, "after") < dim[0]);
    assert!(dim[0] < text_index(&frame, "quit-yes"));
}

#[test]
fn a_dialog_is_placed_by_its_anchor_and_stays_off_the_edges() {
    let high = sized(text("high"), 50.0, 900.0);
    let root = column().children([Dialog::new("log")
        .build()
        .anchor(Anchor::TopRight)
        .child(high)]);
    let frame = hud().frame(&root, UiInput::default());
    let panel = rect(&frame, "log");
    assert_eq!((panel.min.y, panel.max.x), (16.0, 384.0));
    assert_eq!(panel.max.y, 284.0);
}

#[test]
fn the_element_that_holds_a_dialog_does_not_clip_it_or_get_its_events() {
    let open = with_buttons(Dialog::new("quit").build());
    let holder = sized(container().id("holder").clip(true), 10.0, 10.0).child(open);
    let root = column().id("root").child(holder);
    let mut hud = hud();
    let (x, y) = middle(&hud.frame(&root, UiInput::default()), "quit-yes");
    let frame = hud.click(&root, x, y);
    assert!(frame.clicked("quit-yes"));
    let reached: Vec<_> = frame
        .events
        .iter()
        .map(|event| event.element_id.as_str())
        .collect();
    assert!(reached.contains(&"quit"));
    assert!(!reached.contains(&"holder") && !reached.contains(&"root"));
}

#[test]
fn the_pointer_reaches_only_the_dialog() {
    let list = |open: bool| {
        let list = ScrollArea::new("list").build();
        let list = sized(list, 100.0, 50.0).child(sized(sized_box(), 10.0, 500.0));
        let open = open.then(|| with_buttons(Dialog::new("quit").build()));
        column().children([under(), list]).children(open)
    };
    let mut hud = hud();
    let hovered = hud.point(&list(false), UNDER.0, UNDER.1, false);
    assert!(hovered.hovered("under") && !hovered.captured_wheel);

    let root = list(true);
    let frame = hud.frame(&root, pointer(UNDER, false));
    assert!(!frame.hovered("under"));
    assert!(frame.consumed_pointer && frame.captured_wheel);
    let left = |event: &UiEventRecord| event.kind == PointerEventKind::PointerLeave;
    assert!(frame.events.iter().any(left));
    let clicked = hud.click(&root, UNDER.0, UNDER.1);
    assert_eq!(clicked.clicked_ids().count(), 0);
    assert!(clicked.events.is_empty());

    let on_list = (50.0, 60.0);
    let scrolled = hud.frame(
        &root,
        UiInput {
            scroll: -40.0,
            ..pointer(on_list, false)
        },
    );
    let area = scrolled.layout.find(&"list".into()).unwrap();
    assert_eq!(area.scroll.as_ref().unwrap().offset, 0.0);
}

#[test]
fn focus_moves_only_inside_the_dialog() {
    let root = with_dialogs(&["quit"]);
    let mut hud = hud();
    hud.frame(&root, UiInput::default());
    let mut visited = Vec::new();
    for tab in [UiKey::Tab, UiKey::Tab, UiKey::Tab, UiKey::ShiftTab] {
        // Also in a game that binds Tab, as the dialog has the focus keys.
        let input = UiInput {
            game_binds_tab: true,
            ..keys(&[tab])
        };
        let frame = hud.frame(&root, input);
        visited.push(focused(&frame).unwrap().to_owned());
    }
    assert_eq!(visited, ["quit-yes", "quit-no", "quit-yes", "quit-no"]);
    assert_eq!(focused(&hud.frame(&root, focus("under"))), Some("quit-no"));
    assert_eq!(
        focused(&hud.frame(&root, focus("quit-yes"))),
        Some("quit-yes")
    );
    assert!(hud.frame(&root, keys(&[UiKey::Enter])).clicked("quit-yes"));
}

#[test]
fn a_slider_and_a_text_field_work_in_a_dialog() {
    let open = Dialog::new("settings").build().children([
        Slider::new("volume", 0.5, 0.0..=1.0).step(0.25).build(),
        TextField::new("name", "Al").build(),
    ]);
    let root = column().children([under(), open]);
    let mut hud = hud();
    hud.frame(&root, UiInput::default());
    hud.frame(&root, focus("volume"));
    let right = hud.frame(&root, keys(&[UiKey::ArrowRight]));
    assert_eq!(right.slider("volume"), Some(0.75));
    assert!(right.captured_slider_keys);
    let left = hud.frame(&root, keys(&[UiKey::ArrowLeft]));
    assert_eq!(left.slider("volume"), Some(0.25));

    let (x, y) = middle(&left, "name");
    hud.click(&root, x, y);
    let typed = UiInput {
        keyboard: vec![UiKeyboardEvent::Text("ex".into())],
        ..Default::default()
    };
    assert_eq!(hud.frame(&root, typed).text("name"), Some("Alex"));
    // Escape is the dialog's, and the field keeps its text and focus.
    let escaped = hud.frame(&root, keys(&[UiKey::Escape]));
    assert!(escaped.close_requested("settings"));
    assert_eq!(focused(&escaped), Some("name"));
}

#[test]
fn escape_and_a_click_outside_ask_to_close() {
    let root = with_dialogs(&["quit"]);
    let mut hud = hud();
    let quiet = hud.frame(&root, UiInput::default());
    assert!(!quiet.close_requested("quit"));
    assert!(quiet.captured_focus_keys);

    hud.frame(&root, focus("quit-yes"));
    let escaped = hud.frame(&root, keys(&[UiKey::Escape, UiKey::Enter]));
    assert!(escaped.close_requested("quit"));
    assert!(!escaped.clicked("quit-yes"));
    assert!(!hud.frame(&root, UiInput::default()).close_requested("quit"));

    for outside in [UNDER, EMPTY] {
        assert!(!hud
            .point(&root, outside.0, outside.1, true)
            .close_requested("quit"));
        let released = hud.frame(&root, pointer(outside, false));
        assert!(released.close_requested("quit"));
    }
}

#[test]
fn only_a_whole_click_outside_and_in_the_view_asks_to_close() {
    let root = with_dialogs(&["quit"]);
    let mut hud = hud();
    let first = hud.frame(&root, UiInput::default());
    let yes = middle(&first, "quit-yes");
    // The space between the panel and its buttons.
    let panel = rect(&first, "quit").min;
    let padding = (panel.x + 5.0, panel.y + 5.0);
    let off_view = (VIEW.width + 50.0, 20.0);
    let drags = [
        (EMPTY, yes),
        (yes, EMPTY),
        (padding, padding),
        (off_view, off_view),
        (EMPTY, off_view),
    ];
    for (from, to) in drags {
        hud.point(&root, from.0, from.1, true);
        let released = hud.frame(&root, pointer(to, false));
        assert!(!released.close_requested("quit"), "{from:?} to {to:?}");
    }
}

#[test]
fn a_dialog_can_turn_closing_off() {
    let open = with_buttons(Dialog::new("quit").closable(false).build());
    let root = column().children([under(), open]);
    let mut hud = hud();
    hud.frame(&root, UiInput::default());
    assert!(!hud.click(&root, EMPTY.0, EMPTY.1).close_requested("quit"));
    hud.frame(&root, focus("quit-yes"));
    let escaped = hud.frame(&root, keys(&[UiKey::Escape]));
    assert!(!escaped.close_requested("quit"));
    assert_eq!(focused(&escaped), None);
    // It still keeps the key from the game and input from what is under it.
    assert!(escaped.captured_focus_keys);
    assert_eq!(hud.click(&root, UNDER.0, UNDER.1).clicked_ids().count(), 0);
}

#[test]
fn input_of_the_frame_a_dialog_opens_in_does_nothing_to_it() {
    let (closed, open) = (with_dialogs(&[]), with_dialogs(&["quit"]));
    let mut hud = hud();
    hud.frame(&closed, focus("under"));
    let input = UiInput {
        keyboard: vec![key(UiKey::Enter), key(UiKey::Escape)],
        ..pointer(EMPTY, true)
    };
    let opened = hud.frame(&open, input);
    assert!(!opened.close_requested("quit"));
    assert_eq!(opened.clicked_ids().count(), 0);
    // Focus showed, so it shows on the first button of the dialog.
    assert_eq!(focused(&opened), Some("quit-yes"));
    assert!(opened.response("quit-yes").focus_visible);
    // The release of a press made before the dialog opened is no click.
    assert!(!hud
        .frame(&open, pointer(EMPTY, false))
        .close_requested("quit"));

    // Nor does the press reach a button of the dialog.
    hud.frame(&closed, UiInput::default());
    let on_button = middle(&opened, "quit-yes");
    hud.frame(&open, pointer(on_button, true));
    assert!(!hud
        .frame(&open, pointer(on_button, false))
        .clicked("quit-yes"));
}

#[test]
fn a_dialog_opened_with_the_pointer_shows_no_focus() {
    let (closed, open) = (with_dialogs(&[]), with_dialogs(&["quit"]));
    let mut hud = hud();
    hud.click(&closed, UNDER.0, UNDER.1);
    assert_eq!(focused(&hud.frame(&open, UiInput::default())), None);
    // The game can choose what has focus in the frame the dialog opens in.
    hud.frame(&closed, UiInput::default());
    assert_eq!(
        focused(&hud.frame(&open, focus("quit-no"))),
        Some("quit-no")
    );
}

#[test]
fn an_opening_dialog_takes_the_pointer_from_what_held_it() {
    let tree = |open: &[&str]| {
        let slider = Slider::new("volume", 0.0, 0.0..=1.0).build();
        with_dialogs(open).child(slider.width(UiLength::Px(200.0)))
    };
    let mut hud = hud();
    hud.point(&tree(&[]), UNDER.0, UNDER.1, true);
    let opened = hud.frame(&tree(&["quit"]), pointer(UNDER, true));
    let kinds = |frame: &UiFrame| {
        let events = frame.events.iter();
        let events = events.filter(|event| event.element_id.as_str() == "under");
        events.map(|event| event.kind).collect::<Vec<_>>()
    };
    let let_go = [PointerEventKind::PointerUp, PointerEventKind::PointerLeave];
    assert_eq!(kinds(&opened), let_go);
    let released = hud.frame(&tree(&["quit"]), pointer(UNDER, false));
    assert!(!released.clicked("under") && !released.close_requested("quit"));

    let slider = rect(&opened, "volume");
    let on_slider = (slider.min.x + 5.0, slider.min.y + 2.0);
    hud.frame(&tree(&[]), UiInput::default());
    hud.point(&tree(&[]), on_slider.0, on_slider.1, true);
    let moved = pointer((on_slider.0 + 100.0, on_slider.1), true);
    assert!(hud
        .frame(&tree(&[]), moved.clone())
        .slider("volume")
        .is_some());
    hud.frame(&tree(&["quit"]), moved);
    let further = pointer((on_slider.0 + 150.0, on_slider.1), true);
    assert_eq!(hud.frame(&tree(&["quit"]), further).slider("volume"), None);
}

#[test]
fn closing_a_dialog_returns_focus_to_where_it_was() {
    let (closed, open) = (with_dialogs(&[]), with_dialogs(&["quit"]));
    let mut hud = hud();
    hud.frame(&closed, focus("under"));
    hud.frame(&open, UiInput::default());
    hud.frame(&open, keys(&[UiKey::Tab]));
    // The key and the press of the frame it closes in were meant for the dialog.
    let input = UiInput {
        keyboard: vec![key(UiKey::Enter)],
        ..pointer(UNDER, true)
    };
    let shut = hud.frame(&closed, input);
    assert_eq!(focused(&shut), Some("under"));
    assert!(shut.response("under").focus_visible);
    assert!(!shut.clicked("under"));
    assert!(!hud.frame(&closed, pointer(UNDER, false)).clicked("under"));
    assert!(hud.frame(&closed, keys(&[UiKey::Enter])).clicked("under"));

    // Focus that did not show does not show again.
    hud.click(&closed, UNDER.0, UNDER.1);
    hud.frame(&open, UiInput::default());
    hud.frame(&open, keys(&[UiKey::Tab]));
    let shut = hud.frame(&closed, UiInput::default());
    assert_eq!(focused(&shut), Some("under"));
    assert!(!shut.response("under").focus_visible);
    // Focus showed in the dialog when this frame started.
    assert!(shut.captured_focus_keys);
    assert!(!hud.frame(&closed, UiInput::default()).captured_focus_keys);
}

#[test]
fn closing_a_dialog_focuses_nothing_when_the_element_is_gone_or_the_game_chose() {
    let (closed, open) = (with_dialogs(&[]), with_dialogs(&["quit"]));
    let other = column().child(sized(button("other").id("other"), 60.0, 40.0));
    let mut hud = hud();
    hud.frame(&closed, focus("under"));
    hud.frame(&open, UiInput::default());
    assert_eq!(focused(&hud.frame(&other, UiInput::default())), None);

    hud.frame(&closed, focus("under"));
    hud.frame(&open, UiInput::default());
    let clear = UiInput {
        focus_request: Some(FocusRequest::Clear),
        ..Default::default()
    };
    assert_eq!(focused(&hud.frame(&closed, clear)), None);
}

#[test]
fn a_dialog_opened_later_lies_in_front_wherever_it_is_in_the_tree() {
    let mut hud = hud();
    hud.frame(&with_dialogs(&[]), focus("under"));
    hud.frame(&with_dialogs(&["second"]), UiInput::default());
    let both = with_dialogs(&["first", "second"]);
    let frame = hud.frame(&both, UiInput::default());
    assert_eq!(focused(&frame), Some("first-yes"));
    let dim = dims(&frame);
    let (first, second) = (
        text_index(&frame, "first-yes"),
        text_index(&frame, "second-yes"),
    );
    assert!(dim[0] < second && second < dim[1] && dim[1] < first);
    let escaped = hud.frame(&both, keys(&[UiKey::Escape]));
    assert!(escaped.close_requested("first") && !escaped.close_requested("second"));

    // Closing gives focus back step by step.
    let second = hud.frame(&with_dialogs(&["second"]), UiInput::default());
    assert_eq!(focused(&second), Some("second-yes"));
    let none = hud.frame(&with_dialogs(&[]), UiInput::default());
    assert_eq!(focused(&none), Some("under"));
}

#[test]
fn focus_survives_dialogs_that_close_out_of_order_or_replace_each_other() {
    let mut hud = hud();
    hud.frame(&with_dialogs(&[]), focus("under"));
    hud.frame(&with_dialogs(&["a"]), UiInput::default());
    hud.frame(&with_dialogs(&["a", "b"]), UiInput::default());
    hud.frame(&with_dialogs(&["a", "b"]), focus("b-no"));
    // The one behind closes, and the one in front does not notice.
    let frame = hud.frame(&with_dialogs(&["b"]), UiInput::default());
    assert_eq!(focused(&frame), Some("b-no"));
    let frame = hud.frame(&with_dialogs(&["c"]), UiInput::default());
    assert_eq!(focused(&frame), Some("c-yes"));
    let frame = hud.frame(&with_dialogs(&[]), UiInput::default());
    assert_eq!(focused(&frame), Some("under"));
}

#[test]
fn a_dialog_can_hold_a_dialog() {
    let outer = with_buttons(Dialog::new("outer").build());
    let inner = with_buttons(Dialog::new("inner").build());
    let root = column().child(outer.child(inner));
    let mut hud = hud();
    let frame = hud.frame(&root, UiInput::default());
    assert!(text_index(&frame, "outer-yes") < text_index(&frame, "inner-yes"));
    let (x, y) = middle(&frame, "inner-yes");
    assert!(hud.click(&root, x, y).clicked("inner-yes"));
}

#[test]
fn a_dialog_in_a_scaled_hud_covers_the_view() {
    let theme = Theme::default().scaled_to(UiSize::new(200.0, 150.0), 1.0);
    let mut hud = Hud::new(theme, VIEW);
    let root = with_dialogs(&["quit"]);
    let frame = hud.frame(&root, UiInput::default());
    assert_eq!(dims(&frame).len(), 1);
    assert_eq!(painted_text(&frame, "quit-yes").font_size, 32.0);
    let (x, y) = middle(&frame, "quit-yes");
    assert!((x - 200.0).abs() < 0.01);
    assert!(hud.click(&root, x, y).clicked("quit-yes"));
    assert!(hud.click(&root, 5.0, 5.0).close_requested("quit"));
}
