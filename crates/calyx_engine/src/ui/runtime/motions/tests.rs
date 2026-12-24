use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use crate::input::{GamepadButton, GamepadFrame, GamepadState};
use crate::ui::tests::hud::{focus, painted_text, rect, Hud};
use crate::ui::tests::{no_pointer, pointer_dt};
use crate::ui::*;

const VIEW: UiSize = UiSize::new(400.0, 200.0);
const RED: UiColor = UiColor::rgba(200, 0, 0, 255);
const BLUE: UiColor = UiColor::rgba(0, 0, 200, 255);
/// One second at an even pace, so that the time passed is the part that shows.
const EVEN: Transition = Transition::new(1.0, Easing::Linear);
const FADE: Motion = Motion::new(EVEN).opacity(0.0);
const SLIDE: Motion = Motion::new(EVEN).offset(UiPoint::new(40.0, 0.0));

fn hud() -> Hud {
    Hud::new(Theme::default(), VIEW)
}

/// A box of 100 by 50 with the id and color.
fn boxed(id: &str, color: UiColor) -> Element {
    sized_box()
        .id(id)
        .background(color)
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(50.0))
}

fn card() -> Element {
    boxed("card", RED)
}

/// A view-sized stack with `children`.
fn screen(children: impl IntoIterator<Item = Element>) -> Element {
    stack()
        .id("screen")
        .width(UiLength::Fill)
        .height(UiLength::Fill)
        .pointer_events(PointerEvents::None)
        .children(children)
}

fn at(x: f32, y: f32) -> UiPoint {
    UiPoint::new(x, y)
}

fn px(min: (f32, f32), max: (f32, f32)) -> UiRect {
    UiRect {
        min: at(min.0, min.1),
        max: at(max.0, max.1),
    }
}

/// Where the boxes filled in the hue of `color` are on screen, and their alpha,
/// from back to front.
fn boxes(frame: &UiFrame, color: UiColor) -> Vec<(UiRect, u8)> {
    let mut transforms = Vec::new();
    let mut found = Vec::new();
    for command in &frame.paint_commands {
        match command {
            PaintCommand::PushTransform { rect, transform } => {
                let middle = at(
                    (rect.min.x + rect.max.x) * 0.5,
                    (rect.min.y + rect.max.y) * 0.5,
                );
                transforms.push((middle, transform.scale));
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::FillRect {
                rect, color: fill, ..
            } if UiColor { a: 0, ..*fill } == UiColor { a: 0, ..color } => {
                let place = |point: UiPoint| {
                    let inner_first = transforms.iter().rev();
                    inner_first.fold(point, |point, (middle, scale)| {
                        let place = |middle: f32, value: f32| middle + (value - middle) * scale;
                        at(place(middle.x, point.x), place(middle.y, point.y))
                    })
                };
                let rect = UiRect {
                    min: place(rect.min),
                    max: place(rect.max),
                };
                found.push((rect, fill.a));
            }
            _ => {}
        }
    }
    found
}

/// The left edge and the alpha of the only box in `color`.
fn left(frame: &UiFrame, color: UiColor) -> (f32, u8) {
    let boxes = boxes(frame, color);
    assert_eq!(boxes.len(), 1, "{boxes:?}");
    (boxes[0].0.min.x, boxes[0].1)
}

#[test]
fn an_element_fades_scales_and_slides_in_and_out() {
    let outside = Motion::new(EVEN)
        .opacity(0.0)
        .scale(0.5)
        .offset(at(0.0, 40.0));
    let with = screen([card().enter(outside).leave(outside)]);
    let without = screen([]);
    let mut hud = hud();
    let half = (px((12.5, 26.25), (87.5, 63.75)), 128);
    let rest = (px((0.0, 0.0), (100.0, 50.0)), 255);

    let frame = hud.frame(&with, no_pointer(0.0));
    let start = px((25.0, 52.5), (75.0, 77.5));
    assert_eq!(boxes(&frame, RED), [(start, 0)]);
    let frame = hud.frame(&with, no_pointer(0.5));
    assert_eq!(boxes(&frame, RED), [half]);
    let frame = hud.frame(&with, no_pointer(0.5));
    assert_eq!(boxes(&frame, RED), [rest]);
    assert_eq!(boxes(&hud.frame(&with, no_pointer(9.0)), RED), [rest]);

    assert_eq!(boxes(&hud.frame(&without, no_pointer(0.0)), RED), [rest]);
    assert_eq!(boxes(&hud.frame(&without, no_pointer(0.5)), RED), [half]);
    assert_eq!(boxes(&hud.frame(&without, no_pointer(0.5)), RED), []);
    assert!(hud.runtime.motions.elements.is_empty());
}

#[test]
fn an_entering_element_takes_input_at_its_place() {
    let root = screen([card().enter(SLIDE)]);
    let mut hud = hud();
    let frame = hud.frame(&root, pointer_dt(5.0, 5.0, false, 0.1));
    assert_eq!(left(&frame, RED).0, 36.0);
    assert!(frame.hovered("card"));
    assert!(hud.click(&root, 5.0, 5.0).clicked("card"));
}

#[test]
fn a_leaving_element_takes_no_input() {
    let with = screen([
        card().leave(FADE),
        boxed("next", BLUE).offset(at(0.0, 100.0)),
    ]);
    let without = screen([boxed("next", BLUE).offset(at(0.0, 100.0))]);
    let mut hud = hud();
    hud.frame(&with, focus("card"));
    hud.point(&with, 5.0, 5.0, true);
    let over = |down| pointer_dt(5.0, 5.0, down, 0.1);
    let frame = hud.frame(&without, over(true));
    assert_eq!(left(&frame, RED).1, 230);
    assert_eq!(frame.focused(), None);
    let frame = hud.frame(&without, over(false));
    assert!(!frame.clicked("card") && !frame.hovered("card"));
    let frame = hud.frame(&without, over(true));
    assert!(!frame.consumed_pointer);
    assert!(frame.events.is_empty());
    assert!(frame.layout.find(&"card".into()).is_none());
    // Tab finds only the other one, again and again.
    for _ in 0..2 {
        let tab = UiInput {
            keyboard: vec![UiKeyboardEvent::Key(UiKey::Tab)],
            ..no_pointer(0.0)
        };
        let frame = hud.frame(&without, tab);
        assert_eq!(frame.focused(), Some(&"next".into()));
        assert_eq!(boxes(&frame, RED).len(), 1);
    }
}

#[test]
fn a_gamepad_passes_over_a_leaving_element() {
    let root = |card_shown: bool| {
        let card = card_shown.then(|| card().leave(FADE));
        let column = column().child(boxed("first", BLUE)).children(card);
        column.child(boxed("last", BLUE))
    };
    let press = |button| {
        let mut state = GamepadState::default();
        state.set_button(button, true);
        let mut gamepad = GamepadFrame::default();
        gamepad.advance(state);
        UiInput {
            gamepad,
            ..no_pointer(0.1)
        }
    };
    let mut hud = hud();
    hud.frame(&root(true), focus("first"));
    let frame = hud.frame(&root(false), press(GamepadButton::DPadDown));
    assert_eq!(boxes(&frame, RED).len(), 1);
    assert_eq!(frame.focused(), Some(&"last".into()));

    let mut hud = self::hud();
    hud.frame(&root(true), focus("card"));
    let frame = hud.frame(&root(false), press(GamepadButton::South));
    assert_eq!(boxes(&frame, RED).len(), 1);
    assert_eq!(frame.clicked_ids().count(), 0);
}

#[test]
fn what_is_inside_goes_along() {
    let panel = |inside: UiColor| {
        column()
            .id("panel")
            .leave(Motion::new(EVEN).opacity(0.0).scale(0.5))
            .children([text("Hello").text_color(inside), boxed("inner", BLUE)])
    };
    let mut hud = hud();
    hud.frame(&screen([panel(RED)]), no_pointer(0.0));
    let frame = hud.frame(&screen([]), no_pointer(0.5));
    assert_eq!(painted_text(&frame, "Hello").color, RED.with_alpha(0.5));
    let (place, alpha) = boxes(&frame, BLUE)[0];
    assert_eq!((place.width(), alpha), (75.0, 128));
}

#[test]
fn the_focus_ring_goes_along_with_its_element() {
    let ring = Theme::default().colors.ring;
    let around = |frame: &UiFrame| {
        let mut strokes = frame
            .paint_commands
            .iter()
            .filter_map(|command| match command {
                PaintCommand::StrokeRect { rect, border, .. }
                    if border.color.with_alpha(0.0) == ring.with_alpha(0.0) =>
                {
                    Some((rect.min.x, border.color.a))
                }
                _ => None,
            });
        strokes.next().expect("a focus ring")
    };
    let row = button("Go").id("card").background(RED).enter(SLIDE);
    let root = screen([stack()
        .id("list")
        .offset(at(50.0, 50.0))
        .enter(SLIDE.opacity(0.0))
        .child(row)]);
    let mut hud = hud();
    hud.frame(&screen([]), no_pointer(0.0));
    hud.frame(&root, focus("card"));
    let halfway = hud.frame(&root, no_pointer(0.5));
    let there = hud.frame(&root, no_pointer(0.5));

    let (box_halfway, _) = left(&halfway, RED);
    let (box_there, _) = left(&there, RED);
    let (ring_halfway, alpha) = around(&halfway);
    let (ring_there, full) = around(&there);
    assert_eq!(box_halfway - ring_halfway, box_there - ring_there);
    assert!(box_halfway > box_there && alpha < full);
}

#[test]
fn what_clips_a_sliding_element_clips_its_focus_ring() {
    let row = button("Go").id("card").enter(SLIDE);
    let root = screen([stack()
        .id("area")
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(50.0))
        .clip(true)
        .child(row)]);
    let mut hud = hud();
    hud.frame(&screen([]), no_pointer(0.0));
    hud.frame(&root, focus("card"));
    let clips = |frame: &UiFrame| {
        let clip = PaintCommand::PushClip(px((0.0, 0.0), (100.0, 50.0)));
        let commands = frame.paint_commands.iter();
        commands.filter(|command| **command == clip).count()
    };
    // One for the area, and one for the ring until it is at its place.
    assert_eq!(clips(&hud.frame(&root, no_pointer(0.5))), 2);
    assert_eq!(clips(&hud.frame(&root, no_pointer(0.6))), 1);
}

#[test]
fn a_moved_element_slides_and_takes_input_at_its_new_place() {
    let root = |x: f32| screen([card().movement(EVEN).offset(at(x, 0.0))]);
    let mut hud = hud();
    assert_eq!(left(&hud.frame(&root(0.0), no_pointer(0.1)), RED).0, 0.0);
    let frame = hud.frame(&root(200.0), pointer_dt(205.0, 5.0, false, 0.25));
    assert_eq!(left(&frame, RED).0, 50.0);
    assert_eq!(rect(&frame, "card").min.x, 200.0);
    assert!(frame.hovered("card"));
    let frame = hud.frame(&root(200.0), pointer_dt(60.0, 5.0, false, 0.25));
    assert_eq!(left(&frame, RED).0, 100.0);
    assert!(!frame.hovered("card"));
    let frame = hud.frame(&root(200.0), no_pointer(0.5));
    assert_eq!(left(&frame, RED).0, 200.0);
}

#[test]
fn a_reordered_list_slides_its_rows() {
    let row = |id: &str, color| boxed(id, color).movement(EVEN);
    let red_first = column().children([row("red", RED), row("blue", BLUE)]);
    let blue_first = column().children([row("blue", BLUE), row("red", RED)]);
    let mut hud = hud();
    hud.frame(&red_first, no_pointer(0.0));
    let frame = hud.frame(&blue_first, no_pointer(0.2));
    assert_eq!(boxes(&frame, RED)[0].0.min.y, 10.0);
    assert_eq!(boxes(&frame, BLUE)[0].0.min.y, 40.0);
}

#[test]
fn an_element_that_only_changes_its_size_does_not_slide() {
    for anchor in [Anchor::TopLeft, Anchor::Center, Anchor::BottomRight] {
        let root = |width| {
            let card = card().movement(EVEN).anchor(anchor);
            screen([card.width(UiLength::Px(width))])
        };
        let mut hud = hud();
        hud.frame(&root(100.0), no_pointer(0.0));
        let frame = hud.frame(&root(160.0), no_pointer(0.1));
        assert_eq!(boxes(&frame, RED)[0].0, rect(&frame, "card"), "{anchor:?}");
    }
}

#[test]
fn turning_back_partway_goes_on_from_what_is_on_screen() {
    let with = screen([card().enter(SLIDE).leave(SLIDE)]);
    let without = screen([]);
    let mut hud = hud();
    let mut place = |root: &Element, seconds| left(&hud.frame(root, no_pointer(seconds)), RED).0;
    assert_eq!(place(&with, 0.5), 20.0);
    assert_eq!(place(&without, 0.0), 20.0);
    assert_eq!(place(&without, 0.5), 30.0);
    assert_eq!(place(&with, 0.0), 30.0);
    assert_eq!(place(&with, 0.5), 15.0);
    assert_eq!(place(&with, 0.5), 0.0);
}

#[test]
fn an_element_without_a_way_in_returns_the_way_it_left() {
    let with = screen([card().leave(SLIDE)]);
    let mut hud = hud();
    assert_eq!(left(&hud.frame(&with, no_pointer(0.0)), RED).0, 0.0);
    hud.frame(&screen([]), no_pointer(0.5));
    assert_eq!(left(&hud.frame(&with, no_pointer(0.5)), RED).0, 10.0);
}

#[test]
fn an_element_that_moves_again_goes_on_from_what_is_on_screen() {
    let root = |x: f32| screen([card().movement(EVEN).offset(at(x, 0.0))]);
    let mut hud = hud();
    let mut place = |x: f32, seconds| left(&hud.frame(&root(x), no_pointer(seconds)), RED).0;
    place(0.0, 0.0);
    assert_eq!(place(200.0, 0.5), 100.0);
    assert_eq!(place(40.0, 0.0), 100.0);
    assert_eq!(place(40.0, 0.5), 70.0);
    assert_eq!(place(40.0, 0.5), 40.0);
}

#[test]
fn a_moving_element_can_leave_and_return_elsewhere() {
    let root = |x: f32| screen([card().movement(EVEN).leave(FADE).offset(at(x, 0.0))]);
    let mut hud = hud();
    hud.frame(&root(0.0), no_pointer(0.0));
    hud.frame(&root(100.0), no_pointer(0.5));
    let frame = hud.frame(&screen([]), no_pointer(0.25));
    assert_eq!(left(&frame, RED), (75.0, 191));
    let frame = hud.frame(&root(300.0), no_pointer(0.0));
    assert_eq!(left(&frame, RED), (75.0, 191));
    let frame = hud.frame(&root(300.0), no_pointer(1.0));
    assert_eq!(left(&frame, RED), (300.0, 255));
}

#[test]
fn an_element_slides_only_by_what_its_parent_does_not() {
    let root = |x: f32| {
        let list = column().id("list").movement(EVEN).offset(at(x, 0.0));
        screen([list.child(card().movement(EVEN))])
    };
    let mut hud = hud();
    hud.frame(&root(0.0), no_pointer(0.0));
    let frame = hud.frame(&root(200.0), no_pointer(0.5));
    assert_eq!(left(&frame, RED).0, 100.0);
}

#[test]
fn an_element_slides_from_one_list_to_another() {
    let root = |second: bool| {
        let list = |id: &str, x| column().id(id).movement(EVEN).offset(at(x, 0.0));
        let card = || card().movement(EVEN);
        screen([
            list("a", 0.0).children((!second).then(card)),
            list("b", 200.0).children(second.then(card)),
        ])
    };
    let mut hud = hud();
    hud.frame(&root(false), no_pointer(0.0));
    let frame = hud.frame(&root(true), no_pointer(0.5));
    assert_eq!(left(&frame, RED).0, 100.0);
}

#[test]
fn a_parent_that_grows_in_place_leaves_what_is_inside_where_it_is() {
    let root = |width, with_leaver: bool| {
        let middle = card().movement(EVEN).anchor(Anchor::Center);
        let leaver = boxed("leaver", BLUE).leave(FADE).anchor(Anchor::Center);
        let panel = stack().id("panel").movement(EVEN).anchor(Anchor::Center);
        let panel = panel
            .width(UiLength::Px(width))
            .height(UiLength::Px(100.0))
            .child(middle)
            .children(with_leaver.then_some(leaver));
        screen([panel])
    };
    let mut hud = hud();
    hud.frame(&root(100.0, true), no_pointer(0.0));
    let frame = hud.frame(&root(160.0, false), no_pointer(0.1));
    assert_eq!(left(&frame, RED).0, 150.0);
    assert_eq!(left(&frame, BLUE).0, 150.0);
}

#[test]
fn an_element_slides_between_lists_that_slide() {
    // The second list lies under the first, which gets shorter by the card.
    let list = |id: &str, cards: Vec<Element>| column().id(id).movement(EVEN).children(cards);
    let filler = |id: &str| boxed(id, BLUE);
    let root = |second: bool| {
        let card = || vec![card().movement(EVEN)];
        let (mut a, mut b) = (vec![filler("a1")], vec![filler("b1")]);
        if second { &mut b } else { &mut a }.extend(card());
        column().children([list("a", a), list("b", b)])
    };
    let mut hud = hud();
    let mut top = |root: &Element, seconds| {
        let frame = hud.frame(root, no_pointer(seconds));
        boxes(&frame, RED)[0].0.min.y
    };
    // Before the move, the card is under a1. After it, it is under b1, which is
    // where a1 was followed by the card.
    assert_eq!(top(&root(false), 0.0), 50.0);
    assert_eq!(top(&root(true), 0.0), 50.0);
    assert_eq!(top(&root(true), 0.5), 75.0);
    // It turns around while both the card and the second list slide.
    assert_eq!(top(&root(false), 0.0), 75.0);
    assert_eq!(top(&root(false), 1.0), 50.0);
}

#[test]
fn a_leaving_element_goes_along_with_a_list_that_slides() {
    let root = |x, shown: bool| {
        let list = column().id("list").movement(EVEN).offset(at(x, 0.0));
        screen([list
            .child(boxed("stays", BLUE))
            .children(shown.then(|| card().leave(FADE)))])
    };
    let mut hud = hud();
    hud.frame(&root(0.0, true), no_pointer(0.0));
    let frame = hud.frame(&root(200.0, false), no_pointer(0.5));
    assert_eq!(left(&frame, RED), (100.0, 128));
    let frame = hud.frame(&root(200.0, false), no_pointer(0.25));
    assert_eq!(left(&frame, RED), (150.0, 64));
}

#[test]
fn an_element_whose_sliding_list_goes_away_leaves_from_where_it_was() {
    let root = |x, shown: bool| {
        let list = column().id("list").movement(EVEN).offset(at(x, 0.0));
        screen(shown.then(|| list.child(card().leave(FADE))))
    };
    let mut hud = hud();
    hud.frame(&root(0.0, true), no_pointer(0.0));
    let frame = hud.frame(&root(200.0, true), no_pointer(0.5));
    assert_eq!(left(&frame, RED), (100.0, 255));
    let frame = hud.frame(&root(200.0, false), no_pointer(0.0));
    assert_eq!(left(&frame, RED), (100.0, 255));
    let frame = hud.frame(&root(200.0, false), no_pointer(0.5));
    assert_eq!(left(&frame, RED), (100.0, 128));
}

#[test]
fn scrolling_does_not_slide_what_is_scrolled() {
    let gone = std::cell::Cell::new(false);
    let root = || {
        let row = |index: usize| boxed(&format!("row-{index}"), BLUE).movement(EVEN);
        let first = card().movement(EVEN).leave(FADE);
        ScrollArea::new("list")
            .build()
            .height(UiLength::Px(100.0))
            .children((!gone.get()).then_some(first))
            .children((0..6).map(row))
    };
    let mut hud = hud();
    hud.frame(&root(), no_pointer(0.0));
    let wheel = |scroll| UiInput {
        scroll,
        ..pointer_dt(5.0, 5.0, false, 0.1)
    };
    let top = |frame: &UiFrame| boxes(frame, RED)[0].0.min.y;
    let frame = hud.frame(&root(), wheel(-20.0));
    assert_eq!(top(&frame), -20.0);
    assert_eq!(top(&hud.frame(&root(), no_pointer(0.1))), -20.0);

    // The rows under one that leaves slide up. It scrolls with them, inside the
    // clip of the area.
    gone.set(true);
    let frame = hud.frame(&root(), no_pointer(0.1));
    assert_eq!(top(&frame), -20.0);
    assert_eq!(boxes(&frame, BLUE)[0].0.min.y, 25.0);
    let frame = hud.frame(&root(), wheel(-10.0));
    assert_eq!(top(&frame), -30.0);
    let position = |wanted: fn(&PaintCommand) -> bool| {
        let mut commands = frame.paint_commands.iter();
        commands.position(wanted).unwrap()
    };
    let faded = |command: &PaintCommand| matches!(command, PaintCommand::FillRect { color, .. } if color.r == 200);
    let clip = |command: &PaintCommand| matches!(command, PaintCommand::PushClip(_));
    let end = |command: &PaintCommand| matches!(command, PaintCommand::PopClip);
    assert!(position(clip) < position(faded) && position(faded) < position(end));
}

#[test]
fn a_resized_view_moves_everything_at_once() {
    let root = screen([card().movement(EVEN).anchor(Anchor::TopRight)]);
    let mut hud = hud();
    hud.frame(&root, no_pointer(0.0));
    hud.view.width = 600.0;
    assert_eq!(left(&hud.frame(&root, no_pointer(0.1)), RED).0, 500.0);
    assert_eq!(left(&hud.frame(&root, no_pointer(0.1)), RED).0, 500.0);
}

#[test]
fn a_parent_takes_its_children_along() {
    let panel = || {
        let inner = boxed("inner", BLUE).enter(FADE).leave(FADE);
        card().enter(FADE).leave(FADE).child(inner)
    };
    let with = screen([panel()]);
    let mut hud = hud();
    hud.frame(&with, no_pointer(1.0));
    let alpha = |frame: &UiFrame| {
        let [red, blue] = [RED, BLUE].map(|color| boxes(frame, color));
        assert_eq!((red.len(), blue.len()), (1, 1));
        [red[0].1, blue[0].1]
    };
    // Each is painted once, and fades once.
    let frame = hud.frame(&screen([]), no_pointer(0.5));
    assert_eq!(alpha(&frame), [128, 128]);
    // The child does not enter again when both return.
    let frame = hud.frame(&with, no_pointer(0.0));
    assert_eq!(alpha(&frame), [128, 128]);
    assert_eq!(alpha(&hud.frame(&with, no_pointer(1.0))), [255, 255]);
    hud.frame(&screen([]), no_pointer(0.5));
    let frame = hud.frame(&screen([]), no_pointer(0.5));
    assert!(boxes(&frame, RED).is_empty() && boxes(&frame, BLUE).is_empty());
    assert!(hud.runtime.motions.elements.is_empty());
}

#[test]
fn a_leaving_child_stays_in_its_parent() {
    let panel = |inner: bool| {
        let inner = inner.then(|| boxed("inner", BLUE).leave(FADE));
        let panel = card().leave(SLIDE).children(inner);
        screen([panel, boxed("front", UiColor::WHITE)])
    };
    let mut hud = hud();
    hud.frame(&panel(true), no_pointer(0.0));
    let frame = hud.frame(&panel(false), no_pointer(0.5));
    assert_eq!(left(&frame, BLUE), (0.0, 128));
    let last = frame.paint_commands.iter().rev();
    let mut fills = last.filter_map(|command| match command {
        PaintCommand::FillRect { color, .. } => Some(*color),
        _ => None,
    });
    assert_eq!(fills.next(), Some(UiColor::WHITE));
    // The panel leaves with what it showed.
    let frame = hud.frame(&screen([]), no_pointer(0.5));
    assert_eq!(left(&frame, BLUE), (20.0, 128));
}

#[test]
fn a_dialog_and_its_dim_enter_and_leave() {
    let motion = Motion::new(EVEN).scale(0.5);
    let dialog = |id: &str, color| {
        let dialog = Dialog::new(id).build().background(color);
        dialog
            .width(UiLength::Px(100.0))
            .height(UiLength::Px(50.0))
            .enter(motion)
            .leave(motion)
    };
    let root = |dialog: Option<Element>| screen([boxed("behind", UiColor::WHITE)]).children(dialog);
    let dim_alpha = Theme::default().dialog_dim.a;
    let half = Theme::default().dialog_dim.with_alpha(0.5).a;
    let dims = |frame: &UiFrame| -> Vec<u8> {
        let view = px((0.0, 0.0), (VIEW.width, VIEW.height));
        let dims = boxes(frame, UiColor::BLACK).into_iter();
        dims.map(|(rect, alpha)| {
            assert_eq!(rect, view);
            alpha
        })
        .collect()
    };
    let mut hud = hud();
    let open = root(Some(dialog("one", RED)));
    let frame = hud.frame(&open, no_pointer(0.5));
    assert_eq!(dims(&frame), [half]);
    assert_eq!(boxes(&frame, RED)[0].0.width(), 75.0);
    assert!(frame.dialog.is_some());
    assert_eq!(dims(&hud.frame(&open, no_pointer(0.5))), [dim_alpha]);

    // What was behind it takes input from the close on.
    let closed = root(None);
    let frame = hud.frame(&closed, pointer_dt(5.0, 5.0, false, 0.25));
    assert!(frame.dialog.is_none() && !frame.captured_focus_keys);
    assert!(frame.hovered("behind"));
    let frame = hud.frame(&closed, pointer_dt(5.0, 5.0, true, 0.0));
    assert!(frame.response("behind").pressed);
    let frame = hud.frame(&closed, pointer_dt(5.0, 5.0, false, 0.25));
    assert!(frame.clicked("behind"));
    assert_eq!(dims(&frame), [half]);
    assert_eq!(boxes(&frame, RED)[0].0.width(), 75.0);

    // One that opens meanwhile lies over it.
    let frame = hud.frame(&root(Some(dialog("two", BLUE))), no_pointer(0.25));
    let place = |hue: UiColor| {
        let mut commands = frame.paint_commands.iter();
        commands.position(|command| {
            matches!(command, PaintCommand::FillRect { color, .. }
                if UiColor { a: 255, ..*color } == hue)
        })
    };
    assert!(place(RED) < place(BLUE));
    assert_eq!(dims(&frame).len(), 2);
    assert!(boxes(&hud.frame(&closed, no_pointer(1.0)), RED).is_empty());
}

#[test]
fn a_dialog_that_leaves_stays_over_the_one_under_it() {
    let dialog = |id: &str, color| {
        let dialog = Dialog::new(id).build().background(color);
        dialog
            .leave(FADE)
            .child(sized_box().height(UiLength::Px(9.0)))
    };
    let root = |second: bool| {
        let second = second.then(|| dialog("two", BLUE));
        screen([dialog("one", RED)]).children(second)
    };
    let mut hud = hud();
    hud.frame(&root(true), no_pointer(0.0));
    let frame = hud.frame(&root(false), no_pointer(0.5));
    let hues = frame.paint_commands.iter().filter_map(|it| match it {
        PaintCommand::FillRect { color, .. } => Some(UiColor { a: 255, ..*color }),
        _ => None,
    });
    let hues: Vec<_> = hues.filter(|hue| *hue != UiColor::BLACK).collect();
    assert_eq!(hues, [RED, BLUE]);
}

#[test]
fn a_tooltip_enters_and_leaves_with_its_panel() {
    let tip = text("Tip").id("tip").enter(FADE).leave(FADE);
    let root = screen([card().offset(at(0.0, 100.0)).tooltip(tip)]);
    let panel = Theme::default().tooltip.background;
    let mut hud = hud();
    let over = |seconds| pointer_dt(5.0, 105.0, false, seconds);
    hud.frame(&root, over(0.0));
    hud.frame(&root, over(0.4));
    let alpha = |frame: &UiFrame| {
        let panel = boxes(frame, panel).last().map(|(_, alpha)| *alpha);
        (panel, painted_text(frame, "Tip").color.a)
    };
    let shown = alpha(&hud.frame(&root, over(0.1)));
    assert_eq!(shown.0, Some(128));
    let full = alpha(&hud.frame(&root, over(0.5)));
    assert_eq!(full.0, Some(255));
    let left = alpha(&hud.frame(&root, no_pointer(0.5)));
    assert_eq!(left, shown);
    let frame = hud.frame(&root, no_pointer(0.5));
    assert!(boxes(&frame, panel).is_empty());
}

#[test]
fn a_whole_hud_that_goes_away_leaves() {
    let mut hud = hud();
    hud.frame(&screen([card().leave(FADE)]), no_pointer(0.0));
    let frame = hud.frame(&container(), no_pointer(0.5));
    assert_eq!(left(&frame, RED), (0.0, 128));
    let frame = hud.frame(&container(), no_pointer(0.5));
    assert!(frame.paint_commands.is_empty());
}

#[test]
fn animations_are_in_units_of_the_hud() {
    let theme = Theme::default().scaled_to(UiSize::new(200.0, 100.0), 1.0);
    // The root has another scale than the HUD of the component in it.
    let root = |card: Option<Element>| {
        let layer = screen(card).layer(&theme);
        stack().id("scene").child(layer)
    };
    let card = |x: f32| {
        let card = card().enter(SLIDE).leave(SLIDE).movement(EVEN);
        Some(card.offset(at(x, 0.0)))
    };
    let mut hud = hud();
    let mut place = |card, seconds| {
        let frame = hud.frame(&root(card), no_pointer(seconds));
        boxes(&frame, RED)[0].0
    };
    assert_eq!(place(card(0.0), 0.5), px((40.0, 0.0), (240.0, 100.0)));
    assert_eq!(place(card(0.0), 0.5).min.x, 0.0);
    assert_eq!(place(card(50.0), 0.5).min.x, 50.0);
    assert_eq!(place(card(50.0), 0.5).min.x, 100.0);
    assert_eq!(place(None, 0.5), px((140.0, 0.0), (340.0, 100.0)));
}

#[test]
fn an_element_without_an_id_or_with_no_duration_animates_nothing() {
    let nameless = || {
        let card = sized_box()
            .width(UiLength::Px(9.0))
            .height(UiLength::Px(9.0));
        card.background(RED).enter(FADE).leave(FADE)
    };
    let mut hud = hud();
    let frame = hud.frame(&screen([nameless()]), no_pointer(0.1));
    assert_eq!(boxes(&frame, RED)[0].1, 255);
    assert!(boxes(&hud.frame(&screen([]), no_pointer(0.1)), RED).is_empty());

    let at_once = Motion::new(Transition::NONE).opacity(0.0);
    let root = screen([card().enter(at_once).leave(at_once)]);
    assert_eq!(left(&hud.frame(&root, no_pointer(0.0)), RED).1, 255);
    assert!(boxes(&hud.frame(&screen([]), no_pointer(0.0)), RED).is_empty());
}

#[test]
fn an_element_that_loses_its_animations_is_painted_once() {
    let mut hud = hud();
    hud.frame(&screen([card().leave(FADE)]), no_pointer(0.0));
    assert_eq!(
        left(&hud.frame(&screen([card()]), no_pointer(0.1)), RED).1,
        255
    );
    assert!(hud.runtime.motions.elements.is_empty());
}

/// Counts the layouts of a HUD. The runtime must not keep it past its frame.
struct Counted(Arc<AtomicUsize>);

impl UiWidget for Counted {
    fn content_size(&self, _ui: &UiContext, _style: &Style, _max: UiSize) -> UiSize {
        self.0.fetch_add(1, Ordering::Relaxed);
        UiSize::ZERO
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        commands.push(PaintCommand::FillRect {
            rect: node.rect,
            color: BLUE,
            radius: CornerRadius::none(),
        });
    }
}

#[test]
fn animations_never_lay_out_again() {
    let count = Arc::new(AtomicUsize::new(0));
    let root = |card: Option<Element>| {
        let counted = Element::new(Counted(count.clone()));
        screen(card).child(counted)
    };
    let card = |x: f32| {
        let card = card().enter(FADE).leave(SLIDE).movement(EVEN);
        Some(card.offset(at(x, 0.0)))
    };
    let mut hud = hud();
    let steps = [card(0.0), card(0.0), card(90.0), card(90.0), None, None];
    for (step, card) in steps.into_iter().enumerate() {
        let root = root(card);
        count.store(0, Ordering::Relaxed);
        hud.frame(&root, no_pointer(0.3));
        assert_eq!(count.load(Ordering::Relaxed), 1, "step {step}");
    }
}

/// The project assembly is unloaded once the elements it built are dropped. A
/// widget or closure that lived longer would then call code that is gone.
#[test]
fn no_widget_or_closure_outlives_its_frame_while_an_element_leaves() {
    let code = Arc::new(AtomicUsize::new(0));
    let build = |code: Arc<AtomicUsize>| -> (Element, Weak<AtomicUsize>) {
        let alive = Arc::downgrade(&code);
        let painted = code.clone();
        let paint = custom_paint(move |rect| {
            painted.fetch_add(1, Ordering::Relaxed);
            vec![PaintCommand::FillRect {
                rect,
                color: RED,
                radius: CornerRadius::none(),
            }]
        });
        let paint = paint.width(UiLength::Px(20.0)).height(UiLength::Px(20.0));
        let widget = Element::new(Counted(code));
        let panel = column().id("panel").leave(SLIDE).children([paint, widget]);
        (screen([panel]), alive)
    };
    let mut hud = hud();
    let (root, alive) = build(code);
    let frame = hud.frame(&root, no_pointer(0.0));
    let expected = (boxes(&frame, RED)[0].0, boxes(&frame, BLUE)[0].0);
    drop(root);
    assert!(
        alive.upgrade().is_none(),
        "the frame and the runtime keep nothing"
    );
    for step in 1..4 {
        let by = 10.0 * step as f32;
        let frame = hud.frame(&container(), no_pointer(0.25));
        let moved = |rect: UiRect| UiRect {
            min: at(rect.min.x + by, rect.min.y),
            max: at(rect.max.x + by, rect.max.y),
        };
        assert_eq!(boxes(&frame, RED)[0].0, moved(expected.0));
        assert_eq!(boxes(&frame, BLUE)[0].0, moved(expected.1));
    }
    assert!(hud
        .frame(&container(), no_pointer(0.25))
        .paint_commands
        .is_empty());
}
