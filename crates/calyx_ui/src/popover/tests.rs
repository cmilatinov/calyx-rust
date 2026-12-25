use crate::runtime::tests::{focused, key};
use crate::tests::hud::{focus, rect, Hud};
use crate::*;

const VIEW: UiSize = UiSize::new(400.0, 300.0);
/// The margin the default theme gives a popover.
const MARGIN: f32 = 4.0;
/// Its padding.
const PADDING: f32 = 8.0;
/// A point where no test has anything.
const EMPTY: (f32, f32) = (200.0, 290.0);

fn hud() -> Hud {
    Hud::new(Theme::default(), VIEW)
}

fn sized(element: Element, width: f32, height: f32) -> Element {
    element
        .width(UiLength::Px(width))
        .height(UiLength::Px(height))
}

/// `popover` with a button of 84 by 44 named after it, which makes it 100 by 60.
fn filled(popover: Popover) -> Element {
    let popover = popover.build();
    let id = format!("{}-button", popover.id.as_ref().unwrap().as_str());
    popover.child(sized(button("in").id(id), 84.0, 44.0))
}

/// The element "anchor" of 60 by 20 at `x`, `y` with `popover`.
fn anchored(x: f32, y: f32, popover: Option<Element>) -> Element {
    let anchor = sized(button("anchor").id("anchor"), 60.0, 20.0);
    let anchor = anchor.offset(UiPoint::new(x, y)).children(popover);
    sized(stack(), VIEW.width, VIEW.height)
        .id("root")
        .children([sized(button("other").id("other"), 60.0, 20.0), anchor])
}

fn place(x: f32, y: f32, popover: Popover) -> UiRect {
    let frame = hud().frame(&anchored(x, y, Some(filled(popover))), UiInput::default());
    rect(&frame, "popover")
}

fn popover() -> Popover {
    Popover::new("popover")
}

fn keys(keys: &[UiKey]) -> UiInput {
    UiInput {
        keyboard: keys.iter().copied().map(key).collect(),
        ..Default::default()
    }
}

#[test]
fn a_popover_opens_on_its_side_of_the_element() {
    let open = |side| place(150.0, 100.0, popover().side(side));
    let sides = [
        (PopoverSide::Below, (150.0, 120.0 + MARGIN)),
        (PopoverSide::Above, (150.0, 100.0 - MARGIN - 60.0)),
        (PopoverSide::Right, (210.0 + MARGIN, 100.0)),
        (PopoverSide::Left, (150.0 - MARGIN - 100.0, 100.0)),
    ];
    for (side, (x, y)) in sides {
        let min = UiPoint::new(x, y);
        let expected = UiRect::from_min_size(min, UiSize::new(100.0, 60.0));
        assert_eq!(open(side), expected, "{side:?}");
    }
    assert_eq!(place(150.0, 100.0, popover()), open(PopoverSide::Below));
}

#[test]
fn a_popover_opens_where_there_is_room_and_stays_in_the_view() {
    let corners = [(0.0, 0.0), (340.0, 0.0), (0.0, 280.0), (340.0, 280.0)];
    let sides = [
        PopoverSide::Below,
        PopoverSide::Above,
        PopoverSide::Right,
        PopoverSide::Left,
    ];
    for (x, y) in corners {
        for side in sides {
            let open = place(x, y, popover().side(side));
            assert_eq!(open.size(), UiSize::new(100.0, 60.0));
            let inside = open.min.x >= MARGIN
                && open.min.y >= MARGIN
                && open.max.x <= VIEW.width - MARGIN
                && open.max.y <= VIEW.height - MARGIN;
            assert!(inside, "{side:?} at {x}, {y}: {open:?}");
            let covers =
                open.min.x < x + 60.0 && open.max.x > x && open.min.y < y + 20.0 && open.max.y > y;
            assert!(!covers, "{side:?} at {x}, {y}: {open:?}");
        }
    }
    // Above, as there is no room below.
    let above = place(150.0, 280.0, popover());
    assert_eq!(above.max.y, 280.0 - MARGIN);
}

#[test]
fn a_popover_larger_than_the_view_is_cut_to_it() {
    let large = popover().build().child(sized(text("x"), 900.0, 900.0));
    let frame = hud().frame(&anchored(150.0, 100.0, Some(large)), UiInput::default());
    let open = rect(&frame, "popover");
    assert_eq!(open.min, UiPoint::new(MARGIN, MARGIN));
    assert_eq!(open.max, UiPoint::new(396.0, 296.0));
}

#[test]
fn a_popover_opens_at_a_point_of_the_view_in_any_scale() {
    let at = |x, y| popover().at(UiPoint::new(x, y));
    assert_eq!(
        place(0.0, 0.0, at(200.0, 90.0)).min,
        UiPoint::new(200.0, 94.0)
    );
    // At the bottom right it goes above the point and to the left.
    let corner = place(0.0, 0.0, at(395.0, 295.0));
    assert_eq!(corner.max, UiPoint::new(396.0, 291.0));

    let theme = Theme::default().scaled_to(UiSize::new(200.0, 150.0), 0.1);
    let root = column().child(filled(at(150.0, 90.0)));
    let frame = Hud::new(theme, VIEW).frame(&root, UiInput::default());
    let node = frame.layout.find(&"popover".into()).unwrap();
    assert_eq!(node.scale, 2.0);
    let open = node.rect.scaled(node.scale);
    assert_eq!(open.min, UiPoint::new(150.0, 90.0 + MARGIN * 2.0));
    assert_eq!(open.size(), UiSize::new(200.0, 120.0));
}

#[test]
fn a_popover_stays_in_the_view_of_a_scaled_theme() {
    let theme = Theme::default().scaled_to(UiSize::new(200.0, 150.0), 0.1);
    let anchor = sized(button("anchor").id("anchor"), 60.0, 20.0);
    let anchor = anchor.anchor(Anchor::BottomRight).child(filled(popover()));
    let root = stack()
        .width(UiLength::Fill)
        .height(UiLength::Fill)
        .child(anchor);
    let frame = Hud::new(theme, VIEW).frame(&root, UiInput::default());
    let open = rect(&frame, "popover").scaled(2.0);
    // Above the anchor, whose top is at 260 points, and in from the right edge.
    assert_eq!(open.max, UiPoint::new(400.0 - 8.0, 260.0 - 8.0));
}

#[test]
fn a_popover_takes_no_space_and_dims_nothing() {
    let closed = hud().frame(&anchored(150.0, 100.0, None), UiInput::default());
    let open = anchored(150.0, 100.0, Some(filled(popover())));
    let open = hud().frame(&open, UiInput::default());
    assert_eq!(rect(&closed, "anchor"), rect(&open, "anchor"));
    let view = UiRect::from_min_size(UiPoint::ZERO, VIEW);
    let covers = |command: &PaintCommand| matches!(command, PaintCommand::FillRect { rect, .. } if *rect == view);
    assert!(!open.paint_commands.iter().any(covers));
    // What it opened over stays as it was, below it.
    let shared = closed.paint_commands.len();
    assert_eq!(open.paint_commands[..shared], closed.paint_commands);
}

#[test]
fn only_the_popover_takes_input_while_it_is_open() {
    let root = anchored(150.0, 100.0, Some(filled(popover())));
    let mut hud = hud();
    hud.frame(&root, UiInput::default());
    let hovered = hud.point(&root, 10.0, 10.0, false);
    assert!(!hovered.hovered("other"));
    assert!(hovered.consumed_pointer && hovered.captured_focus_keys && hovered.captured_wheel);
    assert_eq!(focused(&hud.frame(&root, focus("other"))), None);
    let inside = rect(&hovered, "popover-button").center();
    assert!(hud
        .click(&root, inside.x, inside.y)
        .clicked("popover-button"));
}

#[test]
fn a_press_outside_or_escape_asks_to_close_and_does_nothing_else() {
    let root = anchored(150.0, 100.0, Some(filled(popover())));
    let mut hud = hud();
    hud.frame(&root, UiInput::default());
    let pressed = hud.point(&root, 10.0, 10.0, true);
    assert!(pressed.close_requested("popover"));
    assert!(pressed
        .events
        .iter()
        .all(|it| it.element_id.as_str() != "other"));
    // Closed, the press that closed it clicks nothing.
    let closed = anchored(150.0, 100.0, None);
    hud.frame(&closed, UiInput::default());
    let mut held = |down| {
        let input = UiInput {
            pointer_position: Some(UiPoint::new(10.0, 10.0)),
            pointer_down: down,
            ..Default::default()
        };
        hud.frame(&closed, input)
    };
    held(true);

    let mut hud = self::hud();
    hud.frame(&root, UiInput::default());
    // A press on its padding is one on the popover.
    let open = rect(&hud.frame(&root, UiInput::default()), "popover");
    let padding = hud.point(&root, open.min.x + PADDING * 0.5, open.min.y + 2.0, true);
    assert!(!padding.close_requested("popover"));
    let escaped = hud.frame(&root, keys(&[UiKey::Escape]));
    assert!(escaped.close_requested("popover"));
}

#[test]
fn a_press_held_from_before_a_popover_closed_clicks_nothing() {
    let open = anchored(150.0, 100.0, Some(filled(popover())));
    let closed = anchored(150.0, 100.0, None);
    let mut hud = hud();
    hud.frame(&open, UiInput::default());
    let over = |pointer_down| UiInput {
        pointer_position: Some(UiPoint::new(160.0, 110.0)),
        pointer_down,
        ..Default::default()
    };
    // On the anchor, so that its button closes the popover and does not open it
    // again.
    assert!(hud.frame(&open, over(true)).close_requested("popover"));
    hud.frame(&closed, over(true));
    assert!(!hud.frame(&closed, over(false)).clicked("anchor"));
}

/// The popover "popover", and "second" on its button when it is open too.
fn nested(open: usize) -> Element {
    let first = (open > 0).then(|| {
        let mut first = filled(popover());
        if open > 1 {
            let button = first.children.remove(0);
            let second = Popover::new("second").side(PopoverSide::Right);
            first = first.child(button.child(filled(second)));
        }
        first
    });
    anchored(150.0, 100.0, first)
}

#[test]
fn closing_acts_on_the_top_popover_and_gives_focus_back() {
    let escape = || keys(&[UiKey::Escape]);
    let outside = || UiInput {
        pointer_position: Some(UiPoint::new(EMPTY.0, EMPTY.1)),
        pointer_down: true,
        ..Default::default()
    };
    for close in [escape, outside] {
        let mut hud = hud();
        assert_eq!(
            focused(&hud.frame(&nested(0), focus("anchor"))),
            Some("anchor")
        );
        let first = hud.frame(&nested(1), UiInput::default());
        assert_eq!(focused(&first), Some("popover-button"));
        let second = hud.frame(&nested(2), UiInput::default());
        assert_eq!(focused(&second), Some("second-button"));

        let closing = hud.frame(&nested(2), close());
        assert!(closing.close_requested("second") && !closing.close_requested("popover"));
        let first = hud.frame(&nested(1), UiInput::default());
        assert_eq!(focused(&first), Some("popover-button"));
        assert!(first.response("popover-button").focus_visible);
        assert!(!first.close_requested("popover"));

        assert!(hud.frame(&nested(1), close()).close_requested("popover"));
        let none = hud.frame(&nested(0), UiInput::default());
        assert_eq!(focused(&none), Some("anchor"));
        assert!(none.response("anchor").focus_visible && none.dialog.is_none());
    }
}

#[test]
fn a_popover_lies_over_the_dialog_it_opens_from_and_tooltips_over_both() {
    let tip = |id: &str| button(id).id(id).tooltip(text("tip"));
    let open = popover().build().child(tip("inner"));
    let dialog = Dialog::new("dialog")
        .build()
        .child(tip("outer").child(open));
    let root = column().child(dialog);
    let mut hud = hud();
    hud.frame(&root, UiInput::default());
    let frame = hud.frame(&root, focus("inner"));
    let index = |value: &str| {
        let is_it =
            |it: &PaintCommand| matches!(it, PaintCommand::Text(text) if text.text == value);
        frame.paint_commands.iter().position(is_it).unwrap()
    };
    assert!(index("outer") < index("inner") && index("inner") < index("tip"));

    assert!(hud
        .frame(&root, keys(&[UiKey::Escape]))
        .close_requested("popover"));
}

#[test]
fn a_popover_can_leave_with_an_animation() {
    let fade = Motion::new(Transition::new(1.0, Easing::Linear)).opacity(0.0);
    let open = anchored(150.0, 100.0, Some(filled(popover()).leave(fade)));
    let mut hud = hud();
    hud.frame(&open, UiInput::default());
    let half = UiInput {
        delta_time: 0.5,
        ..Default::default()
    };
    let leaving = hud.frame(&anchored(150.0, 100.0, None), half);
    let paints = |frame: &UiFrame| {
        let is_it = |it: &PaintCommand| matches!(it, PaintCommand::Text(text) if text.text == "in");
        frame.paint_commands.iter().any(is_it)
    };
    assert!(paints(&leaving) && leaving.dialog.is_none());
}
