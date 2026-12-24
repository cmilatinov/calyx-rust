use crate::ui::runtime::tests::key;
use crate::ui::tests::hud::{focus, rect, Hud};
use crate::ui::*;

const VIEW: UiSize = UiSize::new(400.0, 300.0);
/// The margin the default theme gives a tooltip.
const MARGIN: f32 = 8.0;

fn hud() -> Hud {
    Hud::new(Theme::default(), VIEW)
}

fn sized(element: Element, width: f32, height: f32) -> Element {
    element
        .width(UiLength::Px(width))
        .height(UiLength::Px(height))
}

/// A button of 60 by 20 with a tooltip of 100 by 40 and its padding.
fn target(id: &str) -> Element {
    let tip = sized(
        text(format!("{id} tip")).id(format!("{id}-tip")),
        100.0,
        40.0,
    );
    sized(button(id).id(id), 60.0, 20.0).tooltip(tip)
}

/// `element` with its top left corner at `x`, `y` of the view.
fn at(x: f32, y: f32, element: Element) -> Element {
    stack()
        .width(UiLength::Fill)
        .height(UiLength::Fill)
        .pointer_events(PointerEvents::None)
        .child(element.offset(UiPoint::new(x, y)))
}

fn over(x: f32, y: f32, delta_time: f32) -> UiInput {
    UiInput {
        pointer_position: Some(UiPoint::new(x, y)),
        delta_time,
        ..Default::default()
    }
}

/// The frame after the pointer rested at `x`, `y` for a second.
fn rest(hud: &mut Hud, root: &Element, x: f32, y: f32) -> UiFrame {
    hud.frame(root, over(x, y, 0.0));
    hud.frame(root, over(x, y, 1.0))
}

fn shows(frame: &UiFrame, id: &str) -> bool {
    let tip = format!("{id} tip");
    let is_tip =
        |command: &PaintCommand| matches!(command, PaintCommand::Text(text) if text.text == tip);
    frame.paint_commands.iter().any(is_tip)
}

#[test]
fn a_tooltip_shows_after_the_pointer_rested_on_its_element() {
    let root = row().children([target("one"), target("two")]);
    let mut hud = hud();
    // The time before the pointer came does not count.
    assert!(!shows(&hud.frame(&root, over(30.0, 10.0, 9.0)), "one"));
    assert!(!shows(&hud.frame(&root, over(31.0, 10.0, 0.3)), "one"));
    assert!(shows(&hud.frame(&root, over(30.0, 10.0, 0.2)), "one"));
    // The next element starts over.
    let next = hud.frame(&root, over(90.0, 10.0, 0.3));
    assert!(!shows(&next, "one") && !shows(&next, "two"));
    assert!(shows(&hud.frame(&root, over(90.0, 10.0, 0.5)), "two"));
    assert!(!shows(&hud.frame(&root, UiInput::default()), "two"));
}

#[test]
fn a_tooltip_shows_while_its_element_visibly_holds_focus() {
    let root = row().children([target("one"), target("two")]);
    let mut hud = hud();
    assert!(shows(&hud.frame(&root, focus("one")), "one"));
    let tab = UiInput {
        keyboard: vec![key(UiKey::Tab)],
        ..Default::default()
    };
    let moved = hud.frame(&root, tab);
    assert!(!shows(&moved, "one") && shows(&moved, "two"));
    // Focus from a press does not show, so the tooltip needs the pointer.
    let clicked = hud.click(&root, 30.0, 10.0);
    assert!(clicked.response("one").focused);
    assert!(!shows(&clicked, "one") && !shows(&clicked, "two"));
}

#[test]
fn a_tooltip_lies_above_its_element_in_the_theme_s_look() {
    let root = at(100.0, 150.0, target("one"));
    let frame = rest(&mut hud(), &root, 130.0, 160.0);
    let node = frame.layout.find(&"one".into()).unwrap();
    let tip = node.tooltip.as_ref().unwrap();
    // The content, and a padding of 16 and 8.
    assert_eq!(tip.rect.size(), UiSize::new(132.0, 56.0));
    assert_eq!(tip.rect.max.y, 150.0 - MARGIN);
    assert_eq!((tip.rect.min.x + tip.rect.max.x) * 0.5, 130.0);
    let look = Theme::default().tooltip;
    assert_eq!(tip.style.background, look.background);
    assert_eq!(tip.style.border.color, look.border);
}

#[test]
fn a_tooltip_stays_inside_the_view_at_every_edge() {
    for scale in [1.0, 2.0] {
        let reference = UiSize::new(VIEW.width / scale, VIEW.height / scale);
        let (right, bottom) = (reference.width - 60.0, reference.height - 20.0);
        let places = [
            (0.0, 70.0),
            (right, 70.0),
            (70.0, 0.0),
            (70.0, bottom),
            (0.0, 0.0),
            (right, 0.0),
            (0.0, bottom),
            (right, bottom),
            // Partly outside.
            (-30.0, 70.0),
            (right + 30.0, 70.0),
        ];
        let theme = Theme::default().scaled_to(reference, 1.0);
        for (x, y) in places {
            let mut hud = Hud::new(theme, VIEW);
            let root = at(x, y, target("one"));
            let frame = hud.frame(&root, focus("one"));
            let node = frame.layout.find(&"one".into()).unwrap();
            let tip = node.tooltip.as_ref().expect("a tooltip").rect;
            let inside = tip.min.x >= MARGIN
                && tip.min.y >= MARGIN
                && tip.max.x <= reference.width - MARGIN
                && tip.max.y <= reference.height - MARGIN;
            assert!(inside, "{tip:?} for {x}, {y} at {scale}");
            let apart = tip.max.y <= node.rect.min.y || tip.min.y >= node.rect.max.y;
            assert!(apart, "{tip:?} covers {:?}", node.rect);
        }
    }
}

#[test]
fn a_tooltip_too_large_for_the_view_is_cut_to_it() {
    let tip = sized(sized_box(), 900.0, 900.0);
    let root = at(100.0, 100.0, button("one").id("one").tooltip(tip));
    let frame = hud().frame(&root, focus("one"));
    let node = frame.layout.find(&"one".into()).unwrap();
    let tip = node.tooltip.as_ref().unwrap().rect;
    assert_eq!((tip.min.x, tip.min.y), (MARGIN, MARGIN));
    assert_eq!(tip.max, UiPoint::new(392.0, 292.0));
}

#[test]
fn a_tooltip_takes_no_input_and_ignores_the_clip_of_its_element() {
    let clipped = sized(container().clip(true), 60.0, 20.0).child(target("one"));
    let root = stack().children([
        sized(button("behind").id("behind"), 400.0, 300.0),
        at(100.0, 150.0, clipped),
    ]);
    let mut hud = hud();
    let frame = rest(&mut hud, &root, 130.0, 160.0);
    let tip = rect(&frame, "one-tip");
    let clips = |command: &PaintCommand| matches!(command, PaintCommand::PopClip);
    let last_clip = frame.paint_commands.iter().rposition(clips).unwrap();
    let is_tip = |command: &PaintCommand| matches!(command, PaintCommand::Text(text) if text.text == "one tip");
    assert!(last_clip < frame.paint_commands.iter().position(is_tip).unwrap());
    hud.frame(&root, focus("one"));
    assert!(hud
        .click(&root, tip.min.x + 1.0, tip.min.y + 1.0)
        .clicked("behind"));
}

#[test]
fn only_the_innermost_uncovered_element_shows_its_tooltip() {
    let outer = row().id("outer").tooltip(text("outer tip")).children([
        target("inner"),
        sized(button("plain").id("plain"), 60.0, 20.0),
    ]);
    let frame = rest(&mut hud(), &outer, 30.0, 10.0);
    assert!(shows(&frame, "inner") && !shows(&frame, "outer"));
    assert!(shows(&rest(&mut hud(), &outer, 90.0, 10.0), "outer"));

    let cover = sized(container().id("cover"), 60.0, 20.0);
    let covered = stack().children([target("one"), cover]);
    assert!(!shows(&rest(&mut hud(), &covered, 30.0, 10.0), "one"));
}

#[test]
fn a_disabled_element_and_one_without_pointer_events_show_their_tooltips() {
    let label = target("label").pointer_events(PointerEvents::None);
    let root = row().children([target("off").disabled(true), label]);
    assert!(shows(&rest(&mut hud(), &root, 30.0, 10.0), "off"));
    assert!(shows(&rest(&mut hud(), &root, 90.0, 10.0), "label"));
}

#[test]
fn tooltips_paint_above_dialogs_and_only_the_dialog_in_front_shows_them() {
    let open = Dialog::new("quit").build().child(target("yes"));
    let after = text("after");
    let root = column().children([target("under"), open, after]);
    let mut hud = hud();
    assert!(!shows(&rest(&mut hud, &root, 30.0, 10.0), "under"));
    let frame = rest(&mut hud, &root, 200.0, 150.0);
    assert!(shows(&frame, "yes"));
    let last_text = frame.paint_commands.iter().rev().find_map(|command| {
        let PaintCommand::Text(text) = command else {
            return None;
        };
        Some(text.text.as_str())
    });
    assert_eq!(last_text, Some("yes tip"));
}
