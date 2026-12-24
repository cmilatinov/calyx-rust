use crate::input::{GamepadButton, GamepadFrame, GamepadState, GamepadStickAxis};
use crate::ui::runtime::tests::{button, focused, form, key};
use crate::ui::*;

use GamepadButton::{DPadDown, DPadLeft, DPadRight, DPadUp, East, South};

const VIEW: UiSize = UiSize::new(640.0, 360.0);
const FRAME_TIME: f32 = 0.05;

/// Drives a runtime with a fake gamepad over the tree `build` makes.
struct Pad<F> {
    build: F,
    runtime: UiRuntime,
    state: GamepadState,
    frame: GamepadFrame,
    game_binds_dpad: bool,
    game_binds_left_stick: bool,
}

impl<F: FnMut() -> Element> Pad<F> {
    fn new(build: F) -> Self {
        Self {
            build,
            runtime: UiRuntime::default(),
            state: GamepadState::default(),
            frame: GamepadFrame::default(),
            game_binds_dpad: false,
            game_binds_left_stick: false,
        }
    }

    fn input(&mut self, input: UiInput) -> UiFrame {
        self.frame.advance(self.state);
        let input = UiInput {
            gamepad: self.frame,
            game_binds_dpad: self.game_binds_dpad,
            game_binds_left_stick: self.game_binds_left_stick,
            delta_time: FRAME_TIME,
            ..input
        };
        let viewport = UiRect::from_min_size(UiPoint::ZERO, VIEW);
        let root = (self.build)();
        let ui = UiContext::default();
        self.runtime
            .frame(&root, &ui, viewport, input, &Theme::default())
    }

    fn step(&mut self) -> UiFrame {
        self.input(UiInput::default())
    }

    fn hold(&mut self, button: GamepadButton) -> UiFrame {
        self.state.set_button(button, true);
        self.step()
    }

    fn let_go(&mut self, button: GamepadButton) -> UiFrame {
        self.state.set_button(button, false);
        self.step()
    }

    /// Presses and releases `button`, and returns the frame of the press.
    fn tap(&mut self, button: GamepadButton) -> UiFrame {
        let pressed = self.hold(button);
        self.let_go(button);
        pressed
    }

    /// Pushes the left stick to `x` and `y`, up being positive.
    fn stick(&mut self, x: f32, y: f32) -> UiFrame {
        self.state.set_stick(GamepadStickAxis::LeftX, x);
        self.state.set_stick(GamepadStickAxis::LeftY, y);
        self.step()
    }

    fn focus(&mut self, id: &str) -> UiFrame {
        self.input(UiInput {
            focus_request: Some(FocusRequest::Focus(id.into())),
            ..Default::default()
        })
    }

    /// Where focus is after a tap on `button` while `from` has it.
    fn from(&mut self, from: &str, button: GamepadButton) -> String {
        self.focus(from);
        focused(&self.tap(button)).unwrap_or("nothing").to_owned()
    }
}

/// A button of 100 by 40 points at `x` and `y`.
fn placed(id: &str, x: f32, y: f32) -> Element {
    button(id)
        .anchor(Anchor::TopLeft)
        .offset(UiPoint::new(x, y))
}

fn cells(columns: usize, count: usize) -> Element {
    grid(vec![UiLength::Px(100.0); columns])
        .gap(10.0)
        .line_gap(10.0)
        .children((0..count).map(|cell| button(&format!("cell-{cell}"))))
}

fn list(id: &str, lines: usize) -> Element {
    ScrollArea::new(id)
        .build()
        .width(UiLength::Px(200.0))
        .height(UiLength::Px(100.0))
        .gap(8.0)
        .children((0..lines).map(|line| button(&format!("{id}-{line}"))))
}

/// Whether the element `id` lies inside the area `area` in `frame`.
fn shows_in(frame: &UiFrame, id: &str, area: &str) -> bool {
    let rect = |id: &str| frame.layout.find(&id.into()).unwrap().rect;
    let (rect, area) = (rect(id), rect(area));
    rect.min.y >= area.min.y && rect.max.y <= area.max.y
}

#[test]
fn the_first_direction_focuses_the_first_tab_stop() {
    for button in [DPadUp, DPadDown, DPadLeft, DPadRight] {
        let mut pad = Pad::new(form);
        let frame = pad.tap(button);
        assert_eq!(focused(&frame), Some("one"));
        assert!(frame.response("one").focus_visible);
        assert!(frame.captured_focus_keys);
    }
    let mut pad = Pad::new(column);
    assert_eq!(focused(&pad.tap(DPadDown)), None);
}

#[test]
fn directions_move_through_a_grid_and_stop_at_its_edges() {
    let mut pad = Pad::new(|| cells(3, 8));
    for (from, button, to) in [
        ("cell-4", DPadUp, "cell-1"),
        ("cell-4", DPadDown, "cell-7"),
        ("cell-4", DPadLeft, "cell-3"),
        ("cell-4", DPadRight, "cell-5"),
        ("cell-0", DPadUp, "cell-0"),
        ("cell-0", DPadLeft, "cell-0"),
        ("cell-2", DPadRight, "cell-2"),
        ("cell-7", DPadDown, "cell-7"),
        // Beside it is nothing, and the line above is as far to the side.
        ("cell-7", DPadRight, "cell-7"),
        // The last line has no third cell.
        ("cell-5", DPadDown, "cell-7"),
    ] {
        assert_eq!(pad.from(from, button), to, "{button:?} from {from}");
    }
}

#[test]
fn an_element_straight_ahead_wins_over_a_closer_one_to_the_side() {
    let mut pad = Pad::new(|| {
        let view = stack().width(UiLength::Fill).height(UiLength::Fill);
        view.children([
            placed("from", 0.0, 0.0),
            placed("aside", 160.0, 50.0),
            placed("ahead", 0.0, 120.0),
            placed("far", 400.0, 300.0),
        ])
    });
    assert_eq!(pad.from("from", DPadDown), "ahead");
    assert_eq!(pad.from("from", DPadRight), "aside");
    assert_eq!(pad.from("ahead", DPadRight), "aside");
    // Down reaches also what lies far to the side, and Right does not.
    assert_eq!(pad.from("ahead", DPadDown), "far");
    assert_eq!(pad.from("far", DPadLeft), "ahead");
}

#[test]
fn directions_skip_what_takes_no_focus() {
    let mut pad = Pad::new(|| {
        let clipped = stack()
            .width(UiLength::Px(100.0))
            .height(UiLength::Px(10.0))
            .clip(true)
            .child(placed("clipped", 0.0, 8.0));
        column().children([
            button("first"),
            button("disabled").disabled(true),
            button("label").pointer_events(PointerEvents::None),
            button("skipped").tab_stop(false),
            clipped,
            button("last"),
        ])
    });
    assert_eq!(pad.from("first", DPadDown), "last");
    assert_eq!(pad.from("last", DPadUp), "first");
}

#[test]
fn a_row_and_the_buttons_in_it_can_all_be_reached() {
    let row = |name: &str| {
        let buttons = ["join", "ping"].map(|it| button(&format!("{it}-{name}")));
        row()
            .id(format!("row-{name}"))
            .width(UiLength::Px(500.0))
            .padding(EdgeInsets::all(10.0))
            .gap(10.0)
            .justify_content(JustifyContent::End)
            .children(buttons)
    };
    let mut pad = Pad::new(|| column().children([row("a"), row("b")]));
    assert_eq!(pad.from("row-a", DPadDown), "row-b");
    assert_eq!(pad.from("row-a", DPadRight), "join-a");
    assert_eq!(pad.from("join-a", DPadRight), "ping-a");
    assert_eq!(pad.from("ping-a", DPadLeft), "join-a");
    assert_eq!(pad.from("join-a", DPadLeft), "row-a");
    assert_eq!(pad.from("row-b", DPadUp), "row-a");
}

#[test]
fn left_and_right_enter_an_element_with_a_button_in_its_middle() {
    let card = |name: &str| {
        column()
            .id(format!("card-{name}"))
            .padding(EdgeInsets::all(10.0))
            .child(button(&format!("ok-{name}")))
    };
    let mut pad = Pad::new(|| column().children([card("a"), card("b")]));
    assert_eq!(pad.from("card-a", DPadDown), "card-b");
    for (button, name) in [(DPadLeft, "a"), (DPadRight, "b")] {
        let (card, ok) = (format!("card-{name}"), format!("ok-{name}"));
        assert_eq!(pad.from(&card, button), ok);
        assert_eq!(pad.from(&ok, button), ok);
    }
    assert_eq!(pad.from("ok-a", DPadDown), "card-b");
}

#[test]
fn a_direction_starts_from_focus_that_does_not_show() {
    let mut pad = Pad::new(form);
    for pointer_down in [true, false] {
        pad.input(UiInput {
            pointer_position: Some(UiPoint::new(50.0, 20.0)),
            pointer_down,
            ..Default::default()
        });
    }
    let frame = pad.tap(DPadDown);
    assert_eq!(focused(&frame), Some("name"));
    let mut pad = Pad::new(|| button("only"));
    pad.runtime.state.focused = Some("only".into());
    assert!(pad.tap(DPadDown).response("only").focus_visible);
}

#[test]
fn a_held_direction_acts_again_after_a_wait_and_then_at_a_steady_pace() {
    let mut pad = Pad::new(|| cells(1, 7));
    pad.focus("cell-0");
    let mut moves = Vec::new();
    let mut last = Some("cell-0".to_owned());
    for frame in 0..15 {
        let now = focused(&pad.hold(DPadDown)).map(str::to_owned);
        if now != last {
            moves.push(frame);
        }
        last = now;
    }
    // Frames of 0.05 seconds: 0.4 seconds, and then every 0.1.
    assert_eq!(moves, [0, 8, 10, 12, 14]);
    pad.let_go(DPadDown);
    assert_eq!(focused(&pad.step()), Some("cell-5"));
    // Another direction acts at once.
    assert_eq!(focused(&pad.hold(DPadUp)), Some("cell-4"));
    pad.state.set_button(DPadUp, false);
    assert_eq!(focused(&pad.hold(DPadDown)), Some("cell-5"));
}

#[test]
fn the_stick_moves_once_past_its_dead_zone_and_again_from_its_center() {
    let mut pad = Pad::new(|| cells(1, 7));
    pad.focus("cell-0");
    let on = |frame: UiFrame| focused(&frame).unwrap().to_owned();
    assert_eq!(on(pad.stick(0.0, -0.45)), "cell-0");
    assert_eq!(on(pad.stick(0.0, -0.55)), "cell-1");
    // A stick trembling at the edge does not move on.
    for y in [-0.45, -0.55, -0.4, -0.6] {
        assert_eq!(on(pad.stick(0.0, y)), "cell-1");
    }
    pad.stick(0.0, -0.2);
    assert_eq!(on(pad.stick(0.0, -1.0)), "cell-2");
    assert_eq!(on(pad.stick(0.0, 1.0)), "cell-1");
}

#[test]
fn a_diagonal_stick_keeps_the_direction_it_had() {
    let mut pad = Pad::new(|| cells(3, 9));
    let on = |frame: UiFrame| focused(&frame).unwrap().to_owned();
    pad.focus("cell-0");
    assert_eq!(on(pad.stick(0.72, -0.70)), "cell-1");
    for (x, y) in [(0.70, -0.72), (0.72, -0.70), (0.65, -0.75)] {
        assert_eq!(on(pad.stick(x, y)), "cell-1");
    }
    // Far enough round, it points the other way.
    assert_eq!(on(pad.stick(0.3, -0.95)), "cell-4");
}

#[test]
fn a_clicks_the_focused_element_once() {
    let mut pad = Pad::new(form);
    assert_eq!(pad.tap(South).clicked_ids().count(), 0);
    pad.focus("one");
    let pressed = pad.hold(South);
    assert_eq!(pressed.hud_events().clicked, [ElementId::from("one")]);
    assert_eq!(pad.step().clicked_ids().count(), 0);
    assert_eq!(pad.let_go(South).clicked_ids().count(), 0);
}

#[test]
fn b_releases_focus_and_a_direction_still_held_does_not_bring_it_back() {
    let mut pad = Pad::new(form);
    pad.focus("one");
    pad.hold(DPadDown);
    let released = pad.hold(East);
    assert_eq!(focused(&released), None);
    assert!(released.captured_focus_keys);
    for _ in 0..20 {
        assert_eq!(focused(&pad.step()), None);
    }
    pad.let_go(DPadDown);
    assert_eq!(focused(&pad.hold(DPadDown)), Some("one"));
}

#[test]
fn a_text_field_is_left_with_its_value() {
    let mut pad = Pad::new(form);
    pad.focus("name");
    pad.input(UiInput {
        keyboard: vec![UiKeyboardEvent::Text("ex".to_owned())],
        ..Default::default()
    });
    let left = pad.tap(DPadDown);
    assert_eq!(focused(&left), Some("last"));
    assert_eq!(left.text("name"), Some("Alex"));
    assert_eq!(focused(&pad.tap(DPadUp)), Some("name"));
    let released = pad.tap(East);
    assert_eq!(released.text("name"), Some("Al"));
    assert_eq!(focused(&released), None);
}

#[test]
fn left_and_right_move_a_focused_slider_and_up_and_down_leave_it() {
    let mut volume = 50.0;
    let mut pad = Pad::new(|| {
        let slider = Slider::new("volume", 50.0, 0.0..=100.0).step(10.0);
        column().children([
            button("above"),
            row().children([slider.build(), button("beside")]),
        ])
    });
    pad.focus("above");
    assert_eq!(focused(&pad.tap(DPadDown)), Some("volume"));
    for (button, value) in [(DPadRight, 60.0), (DPadLeft, 40.0)] {
        let frame = pad.tap(button);
        assert_eq!(frame.slider("volume"), Some(value));
        assert_eq!(focused(&frame), Some("volume"));
    }
    // Held, it goes on moving.
    let moves = (0..15).filter_map(|_| pad.hold(DPadRight).slider("volume"));
    volume += 10.0 * moves.count() as f32;
    assert_eq!(volume, 100.0);
    pad.let_go(DPadRight);
    assert_eq!(focused(&pad.tap(DPadUp)), Some("above"));
}

#[test]
fn a_new_press_at_the_end_of_a_slider_reaches_what_lies_beside_it() {
    let volume = std::cell::Cell::new(80.0);
    let mut pad = Pad::new(|| {
        let slider = Slider::new("volume", volume.get(), 0.0..=100.0).step(10.0);
        row().children([button("before"), slider.build(), button("reset")])
    });
    pad.focus("volume");
    for _ in 0..30 {
        let frame = pad.hold(DPadRight);
        volume.set(frame.slider("volume").unwrap_or(volume.get()));
        assert_eq!(focused(&frame), Some("volume"));
    }
    assert_eq!(volume.get(), 100.0);
    pad.let_go(DPadRight);
    assert_eq!(focused(&pad.tap(DPadRight)), Some("reset"));
    assert_eq!(focused(&pad.tap(DPadLeft)), Some("volume"));
    volume.set(0.0);
    assert_eq!(focused(&pad.tap(DPadLeft)), Some("before"));
}

#[test]
fn focus_scrolls_an_area_line_by_line_and_then_leaves_it() {
    let mut pad =
        Pad::new(|| column().children([button("above"), list("list", 6), button("below")]));
    pad.focus("above");
    for line in 0..6 {
        let id = format!("list-{line}");
        let frame = pad.tap(DPadDown);
        assert_eq!(focused(&frame), Some(id.as_str()));
        assert!(shows_in(&frame, &id, "list"), "line {line}");
        // It keeps focus where it shows now.
        assert_eq!(focused(&pad.step()), Some(id.as_str()));
    }
    assert_eq!(focused(&pad.tap(DPadDown)), Some("below"));
    // The last line shows, so Up goes there and not to a hidden one.
    assert_eq!(focused(&pad.tap(DPadUp)), Some("list-5"));
    for line in (0..5).rev() {
        let frame = pad.tap(DPadUp);
        assert_eq!(focused(&frame), Some(format!("list-{line}").as_str()));
        assert!(shows_in(&frame, &format!("list-{line}"), "list"));
    }
    assert_eq!(focused(&pad.tap(DPadUp)), Some("above"));
    // From above, the nearest line is the first, not one behind the area.
    assert_eq!(focused(&pad.tap(DPadDown)), Some("list-0"));
}

#[test]
fn tab_and_a_focus_request_scroll_too() {
    let mut pad = Pad::new(|| column().children([list("list", 6), button("below")]));
    let frame = pad.focus("list-4");
    assert_eq!(focused(&frame), Some("list-4"));
    assert!(shows_in(&frame, "list-4", "list"));
    let mut tab = || {
        pad.input(UiInput {
            keyboard: vec![key(UiKey::Tab)],
            ..Default::default()
        })
    };
    let frame = tab();
    assert_eq!(focused(&frame), Some("list-5"));
    assert!(shows_in(&frame, "list-5", "list"));
    assert_eq!(focused(&tab()), Some("below"));
    let frame = tab();
    assert_eq!(focused(&frame), Some("list-0"));
    assert!(shows_in(&frame, "list-0", "list"));
}

#[test]
fn focus_scrolls_every_area_around_an_element() {
    let mut pad = Pad::new(|| {
        ScrollArea::new("outer")
            .build()
            .width(UiLength::Px(300.0))
            .height(UiLength::Px(120.0))
            .children([button("top"), list("first", 4), list("second", 4)])
    });
    let frame = pad.focus("second-3");
    assert_eq!(focused(&frame), Some("second-3"));
    assert!(shows_in(&frame, "second-3", "second"));
    assert!(shows_in(&frame, "second-3", "outer"));
    assert_eq!(focused(&pad.step()), Some("second-3"));
    // The area above shows its first two lines.
    for id in [
        "second-2", "second-1", "second-0", "first-1", "first-0", "top",
    ] {
        let frame = pad.tap(DPadUp);
        assert_eq!(focused(&frame), Some(id));
        assert!(shows_in(&frame, id, "outer"), "{id}");
    }
}

#[test]
fn an_element_taller_than_its_area_keeps_focus() {
    let mut pad = Pad::new(|| {
        let tall = button("tall").height(UiLength::Px(400.0));
        list("list", 1).child(tall)
    });
    pad.focus("list-0");
    assert_eq!(focused(&pad.tap(DPadDown)), Some("tall"));
    assert_eq!(focused(&pad.step()), Some("tall"));
}

#[test]
fn a_covered_area_offers_nothing() {
    let mut pad = Pad::new(|| {
        let cover = column()
            .id("cover")
            .tab_stop(false)
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .child(button("ok"));
        stack().children([list("list", 6), cover])
    });
    pad.focus("ok");
    for button in [DPadDown, DPadUp, DPadLeft, DPadRight] {
        assert_eq!(focused(&pad.tap(button)), Some("ok"));
    }
}

#[test]
fn a_game_keeps_the_directions_it_binds_until_focus_shows() {
    let mut pad = Pad::new(form);
    pad.game_binds_dpad = true;
    let frame = pad.tap(DPadDown);
    assert_eq!(focused(&frame), None);
    assert!(!frame.captured_focus_keys);
    // It does not bind the stick, which gives the HUD the D-pad too.
    assert_eq!(focused(&pad.stick(0.0, -1.0)), Some("one"));
    pad.stick(0.0, 0.0);
    assert_eq!(focused(&pad.tap(DPadDown)), Some("name"));

    let mut pad = Pad::new(form);
    pad.game_binds_left_stick = true;
    assert_eq!(focused(&pad.stick(0.0, -1.0)), None);
    // A direction the player held for the game stays without effect.
    pad.focus("one");
    for _ in 0..20 {
        assert_eq!(focused(&pad.step()), Some("one"));
    }
    pad.stick(0.0, 0.0);
    assert_eq!(focused(&pad.stick(0.0, -1.0)), Some("name"));
}

#[test]
fn letting_go_of_the_dpad_does_not_press_a_stick_held_for_the_game() {
    // The stick held against the direction of the D-pad, and with it.
    for y in [1.0, -1.0] {
        let mut pad = Pad::new(form);
        pad.game_binds_left_stick = true;
        pad.stick(0.0, y);
        pad.tap(DPadDown);
        assert_eq!(focused(&pad.tap(DPadDown)), Some("name"));
        for _ in 0..20 {
            assert_eq!(focused(&pad.step()), Some("name"));
        }
        pad.stick(0.0, 0.0);
        assert_eq!(focused(&pad.stick(0.0, 1.0)), Some("one"));
    }
}

#[test]
fn a_press_that_came_with_a_focus_request_does_nothing() {
    let mut pad = Pad::new(form);
    pad.state.set_button(South, true);
    pad.state.set_button(DPadDown, true);
    let frame = pad.focus("one");
    assert_eq!(focused(&frame), Some("one"));
    assert!(!frame.clicked("one"));
    for _ in 0..20 {
        let frame = pad.step();
        assert_eq!(focused(&frame), Some("one"));
        assert!(!frame.clicked("one"));
    }
}

#[test]
fn b_closes_stacked_dialogs_one_press_at_a_time() {
    let open = std::cell::Cell::new(2);
    let mut pad = Pad::new(|| {
        let dialogs = ["lower", "upper"].into_iter().take(open.get());
        let dialogs = dialogs.map(|id| {
            let buttons = ["yes", "no"].map(|answer| button(&format!("{id}-{answer}")));
            Dialog::new(id).build().children(buttons)
        });
        column().child(button("menu")).children(dialogs)
    });
    pad.step();
    assert_eq!(focused(&pad.tap(DPadDown)), Some("upper-yes"));
    // Focus stays in the dialog in front.
    assert_eq!(focused(&pad.tap(DPadUp)), Some("upper-yes"));
    assert_eq!(focused(&pad.tap(DPadDown)), Some("upper-no"));

    let asked = pad.hold(East);
    assert!(asked.close_requested("upper"));
    assert_eq!(focused(&asked), Some("upper-no"));
    open.set(1);
    for _ in 0..3 {
        assert!(!pad.step().close_requested("lower"));
    }
    pad.let_go(East);
    assert!(pad.tap(East).close_requested("lower"));
}

#[test]
fn b_releases_focus_in_a_dialog_that_cannot_be_closed() {
    let mut pad = Pad::new(|| {
        let dialog = Dialog::new("wait").closable(false).build();
        column().child(dialog.child(button("stop")))
    });
    pad.step();
    assert_eq!(focused(&pad.tap(DPadDown)), Some("stop"));
    let released = pad.tap(East);
    assert_eq!(focused(&released), None);
    assert!(!released.close_requested("wait"));
}

#[test]
fn a_direction_held_while_a_dialog_opens_does_not_move_in_it() {
    let open = std::cell::Cell::new(false);
    let mut pad = Pad::new(|| {
        let answers = ["yes", "no", "later"].map(button);
        let dialog = Dialog::new("ask").build().children(answers);
        column()
            .child(cells(1, 4))
            .children(open.get().then_some(dialog))
    });
    pad.focus("cell-0");
    pad.hold(DPadDown);
    open.set(true);
    for _ in 0..20 {
        assert_eq!(focused(&pad.step()), Some("yes"));
    }
    pad.let_go(DPadDown);
    assert_eq!(focused(&pad.tap(DPadDown)), Some("no"));
}

#[test]
fn a_tooltip_shows_where_the_gamepad_moves_focus() {
    let mut pad = Pad::new(|| button("build").tooltip(text("1 wood")));
    let frame = pad.tap(DPadDown);
    let node = frame.layout.find(&"build".into()).unwrap();
    assert!(node.tooltip.is_some());
}
