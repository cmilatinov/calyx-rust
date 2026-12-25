use crate::layout::intersect_rects;
use crate::runtime::tests::{button, key, Harness};
use crate::*;

/// The ring of the default theme.
const RING: UiColor = UiColor::rgba(255, 255, 255, 220);
/// How far the ring reaches out of its element: a gap of 2 and a width of 2.
const REACH: f32 = 4.0;

fn rect(left: f32, top: f32, right: f32, bottom: f32) -> UiRect {
    UiRect {
        min: UiPoint::new(left, top),
        max: UiPoint::new(right, bottom),
    }
}

/// The focus ring the frame paints and the clip around it.
fn ring(frame: &UiFrame) -> Option<(UiRect, UiRect)> {
    let mut clips = Vec::new();
    for command in &frame.paint_commands {
        match command {
            PaintCommand::PushClip(clip) => clips.push(*clip),
            PaintCommand::PopClip => drop(clips.pop()),
            PaintCommand::StrokeRect { rect, border, .. } if border.color == RING => {
                assert_eq!(clips.len(), 1, "no clip of a parent is around it");
                return Some((*rect, clips[0]));
            }
            _ => {}
        }
    }
    None
}

/// Rows of 100 by 40 points in a scroll area 100 points high, 20 points from
/// the corner of the view. Nothing is between the rows and the area's edges.
fn list() -> Element {
    let rows = ["one", "two", "three", "four"].map(button);
    let area = ScrollArea::new("list").build();
    container().padding(EdgeInsets::all(20.0)).child(
        area.width(UiLength::Px(100.0))
            .height(UiLength::Px(100.0))
            .children(rows),
    )
}

#[test]
fn the_ring_of_an_element_at_the_edge_of_what_clips_it_is_whole() {
    let mut hud = Harness::new(list);
    let (outline, clip) = ring(&hud.keys([key(UiKey::Tab)])).unwrap();
    assert_eq!(outline, rect(16.0, 16.0, 124.0, 64.0));
    assert_eq!(clip, outline);
}

#[test]
fn a_clip_cuts_the_ring_on_the_side_where_it_cuts_the_element() {
    let mut hud = Harness::new(list);
    hud.keys([key(UiKey::Tab)]);
    let mut scroll = |distance: f32| {
        let input = UiInput {
            pointer_position: Some(UiPoint::new(50.0, 100.0)),
            scroll: -distance,
            ..Default::default()
        };
        ring(&hud.frame(input))
    };
    let (outline, clip) = scroll(15.0).unwrap();
    assert_eq!(outline, rect(16.0, 1.0, 124.0, 49.0));
    assert_eq!(clip, rect(16.0, 20.0, 124.0, 49.0));
    assert_eq!(scroll(30.0), None, "the row is scrolled away");
}

#[test]
fn an_element_scrolled_out_exactly_to_the_edge_shows_no_ring() {
    let mut hud = Harness::new(list);
    let mut scrolled = |id: &str, distance: f32| {
        hud.focus(id);
        // Focus scrolls the row into view, and the wheel scrolls it away again.
        ring(&hud.frame(UiInput {
            pointer_position: Some(UiPoint::new(50.0, 100.0)),
            scroll: -distance,
            ..Default::default()
        }))
    };
    // The first row ends where the area starts, at 20 points.
    assert!(scrolled("one", 39.0).is_some());
    assert_eq!(scrolled("one", 40.0), None);
}

#[test]
fn the_ring_of_an_element_at_the_edge_of_the_view_stays_inside_it() {
    let mut hud = Harness::new(|| button("one").width(UiLength::Px(640.0)));
    let (outline, clip) = ring(&hud.keys([key(UiKey::Tab)])).unwrap();
    assert_eq!(outline, rect(0.0, 0.0, 640.0, 40.0 + REACH));
    assert_eq!(clip, outline);
}

#[test]
fn nothing_beside_the_focused_element_covers_its_ring() {
    let mut hud = Harness::new(|| column().children([button("one"), button("two")]));
    let frame = hud.keys([key(UiKey::Tab)]);
    let is_ring = |command: &PaintCommand| matches!(command, PaintCommand::StrokeRect { border, .. } if border.color == RING);
    let place = frame.paint_commands.iter().position(is_ring).unwrap();
    let after = &frame.paint_commands[place + 1..];
    assert_eq!(after, [PaintCommand::PopClip]);
}

#[test]
fn a_dialog_covers_the_ring_under_it_and_shows_its_own() {
    let mut hud = Harness::new(|| button("one"));
    hud.keys([key(UiKey::Tab)]);
    hud.build = || {
        let dialog = Dialog::new("dialog").build().child(button("ok"));
        column().children([button("one"), dialog])
    };
    let frame = hud.keys([key(UiKey::Tab)]);
    let ok = frame.layout.find(&"ok".into()).unwrap().rect;
    let outline = ok.inset(EdgeInsets::all(-REACH));
    assert_eq!(ring(&frame), Some((outline, outline)));
}

#[test]
fn an_element_that_clips_paints_its_border_over_its_content() {
    let border = Border::solid(UiColor::rgba(1, 2, 3, 255), 1.0);
    let fill = UiColor::rgba(4, 5, 6, 255);
    let content = || {
        sized_box()
            .width(UiLength::Px(50.0))
            .height(UiLength::Px(50.0))
            .background(UiColor::rgba(4, 5, 6, 255))
    };
    let border_is_last = |clip: bool| {
        let root = container().border(border).clip(clip).child(content());
        let view = rect(0.0, 0.0, 200.0, 200.0);
        let frame = UiRuntime::default().frame(
            &root,
            &UiContext::default(),
            view,
            UiInput::default(),
            &Theme::default(),
        );
        let place = |wanted: fn(&PaintCommand, Border, UiColor) -> bool| {
            let mut commands = frame.paint_commands.iter();
            commands.position(|command| wanted(command, border, fill))
        };
        let stroke = place(
            |command, border, _| matches!(command, PaintCommand::StrokeRect { border: painted, .. } if *painted == border),
        );
        let filled = place(
            |command, _, fill| matches!(command, PaintCommand::FillRect { color, .. } if *color == fill),
        );
        stroke.unwrap() > filled.unwrap()
    };
    assert!(border_is_last(true));
    assert!(!border_is_last(false), "a child may stick out over it");
}

#[test]
fn the_fill_of_a_progress_bar_leaves_its_border_in_view() {
    let bar = |border: Border| {
        let root = progress_bar(0.5, UiColor::WHITE)
            .width(UiLength::Px(102.0))
            .height(UiLength::Px(12.0))
            .border(border);
        let view = rect(0.0, 0.0, 200.0, 200.0);
        let state = InteractionState::default();
        let ui = UiContext::default();
        let layout = layout_tree(&root, &ui, view, &Theme::default(), &state);
        let commands = collect_paint_commands(&root, &layout, view);
        commands.into_iter().find_map(|command| match command {
            PaintCommand::FillRect { rect, .. } => Some(rect),
            _ => None,
        })
    };
    let bordered = bar(Border::solid(UiColor::BLACK, 1.0));
    assert_eq!(bordered, Some(rect(1.0, 1.0, 51.0, 11.0)));
    assert_eq!(bar(Border::none()), Some(rect(0.0, 0.0, 51.0, 12.0)));
}

/// The corners of the ring around a button with corners of 0, 6, 12 and 1 units
/// that `change` was applied to, in a HUD where a unit takes `scale` points.
fn ring_corners(scale: f32, change: fn(Element) -> Element) -> [f32; 4] {
    let corners = CornerRadius {
        top_left: 0.0,
        top_right: 6.0,
        bottom_right: 12.0,
        bottom_left: 1.0,
    };
    let button = change(button("one").style(StylePatch {
        radius: Some(corners),
        ..Default::default()
    }));
    let frame = UiRuntime::default().frame(
        &button,
        &UiContext::default(),
        rect(0.0, 0.0, 640.0, 360.0),
        UiInput {
            keyboard: vec![key(UiKey::Tab)],
            ..Default::default()
        },
        &Theme::default().scaled_to(UiSize::new(640.0 / scale, 360.0 / scale), 0.1),
    );
    let mut commands = frame.paint_commands.iter();
    let radius = commands.find_map(|command| match command {
        PaintCommand::StrokeRect { border, radius, .. } if border.color == RING => Some(*radius),
        _ => None,
    });
    let radius = radius.expect("a focus ring");
    [
        radius.top_left,
        radius.top_right,
        radius.bottom_right,
        radius.bottom_left,
    ]
}

#[test]
fn each_corner_of_the_ring_follows_that_corner_of_its_element() {
    let inside = |button: Element| button.margin(EdgeInsets::all(20.0));
    let expected = [0.0, 6.0 + REACH, 12.0 + REACH, 1.0 + REACH];
    assert_eq!(ring_corners(1.0, inside), expected);
    assert_eq!(ring_corners(1.0, |button| button), expected, "moved in");

    let grown = |button: Element| {
        button.margin(EdgeInsets::all(20.0)).transform(UiTransform {
            scale: 1.5,
            ..UiTransform::identity()
        })
    };
    // The transform around the ring scales its corners.
    assert_eq!(ring_corners(1.0, grown), expected);

    // Twice as large, the ring lies twice as far out.
    let doubled = expected.map(|radius| 2.0 * radius);
    assert_eq!(ring_corners(2.0, inside), doubled);
}

/// Where the focus ring is on screen, and the part of it that shows, when only
/// scales are around it.
fn on_screen(frame: &UiFrame) -> (UiRect, UiRect) {
    let mut transforms: Vec<(UiPoint, f32)> = Vec::new();
    let mut clips = vec![UiRect {
        min: UiPoint::new(f32::MIN, f32::MIN),
        max: UiPoint::new(f32::MAX, f32::MAX),
    }];
    for command in &frame.paint_commands {
        let place = |rect: UiRect| {
            let place = |point: UiPoint| {
                let inner_first = transforms.iter().rev();
                inner_first.fold(point, |point, (middle, scale)| {
                    let x = middle.x + (point.x - middle.x) * scale;
                    UiPoint::new(x, middle.y + (point.y - middle.y) * scale)
                })
            };
            UiRect {
                min: place(rect.min),
                max: place(rect.max),
            }
        };
        let shown = |rect| intersect_rects(clips[clips.len() - 1], place(rect));
        match command {
            PaintCommand::PushClip(clip) => clips.push(shown(*clip).unwrap_or(UiRect::ZERO)),
            PaintCommand::PopClip => drop(clips.pop()),
            PaintCommand::PushTransform { rect, transform } => {
                transforms.push((rect.center(), transform.scale));
            }
            PaintCommand::PopTransform => drop(transforms.pop()),
            PaintCommand::StrokeRect { rect, border, .. }
                if border.color.with_alpha(0.0) == RING.with_alpha(0.0) =>
            {
                return (place(*rect), shown(*rect).expect("the ring shows"));
            }
            _ => {}
        }
    }
    panic!("no focus ring");
}

#[track_caller]
fn assert_near(rect: UiRect, expected: UiRect) {
    let sides = |rect: UiRect| [rect.min.x, rect.min.y, rect.max.x, rect.max.y];
    let mut pairs = sides(rect).into_iter().zip(sides(expected));
    let near = pairs.all(|(side, expected)| (side - expected).abs() < 0.01);
    assert!(near, "{rect:?} is not {expected:?}");
}

fn scaled_by(scale: f32) -> UiTransform {
    UiTransform {
        scale,
        ..UiTransform::identity()
    }
}

/// [`list`] with `transform` on its first row, which lies at 20 to 120 by 20 to
/// 60 points in an area from 20 to 120 both ways.
fn list_with(transform: UiTransform) -> Element {
    let area = ScrollArea::new("list").build();
    container().padding(EdgeInsets::all(20.0)).child(
        area.width(UiLength::Px(100.0))
            .height(UiLength::Px(100.0))
            .children([button("one").transform(transform), button("two")]),
    )
}

#[test]
fn a_clip_cuts_the_ring_of_a_scaled_element_where_it_cuts_the_element() {
    // The row reaches from -5 to 145 by 10 to 70 points, and its ring 6 further.
    let mut hud = Harness::new(|| list_with(scaled_by(1.5)));
    let (_, shown) = on_screen(&hud.keys([key(UiKey::Tab)]));
    assert_near(shown, rect(20.0, 20.0, 120.0, 76.0));

    // Half as large, it is inside the area with all of its ring.
    let mut hud = Harness::new(|| list_with(scaled_by(0.5)));
    let (outline, shown) = on_screen(&hud.keys([key(UiKey::Tab)]));
    assert_near(outline, rect(43.0, 28.0, 97.0, 52.0));
    assert_near(shown, outline);
}

#[test]
fn the_ring_of_a_scaled_element_stays_inside_the_view() {
    // The button reaches from -25 to 125 by -10 to 50 points.
    let mut hud = Harness::new(|| button("one").transform(scaled_by(1.5)));
    let (outline, shown) = on_screen(&hud.keys([key(UiKey::Tab)]));
    assert_near(outline, rect(0.0, 0.0, 131.0, 56.0));
    assert_near(shown, outline);
}

#[test]
fn the_ring_of_a_turned_element_stays_inside_what_clips_it() {
    let turned = || {
        list_with(UiTransform {
            rotate_z: 0.3,
            ..UiTransform::identity()
        })
    };
    let frame = Harness::new(turned).keys([key(UiKey::Tab)]);
    // The ring comes last: a clip, a transform, its own clip, and the three pops.
    let start = frame.paint_commands.len() - 7;
    let [clip, transform, .., pop_transform, pop_clip] = &frame.paint_commands[start..] else {
        unreachable!();
    };
    assert_eq!(
        *clip,
        PaintCommand::PushClip(rect(20.0, 20.0, 120.0, 120.0))
    );
    assert!(matches!(transform, PaintCommand::PushTransform { .. }));
    assert_eq!(*pop_transform, PaintCommand::PopTransform);
    assert_eq!(*pop_clip, PaintCommand::PopClip);
}

#[test]
fn the_ring_follows_an_element_that_enters_inside_a_scaled_one() {
    let half = Motion::new(Transition::new(1.0, Easing::Linear)).scale(0.5);
    let row = button("one").enter(half.offset(UiPoint::new(40.0, 0.0)));
    let panel = container()
        .padding(EdgeInsets::all(60.0))
        .transform(scaled_by(1.5))
        .child(row);
    let mut runtime = UiRuntime::default();
    let mut frame = |delta_time: f32| {
        let input = UiInput {
            focus_request: Some(FocusRequest::Focus("one".into())),
            delta_time,
            ..Default::default()
        };
        let view = rect(0.0, 0.0, 640.0, 360.0);
        let ui = UiContext::default();
        runtime.frame(&panel, &ui, view, input, &Theme::default())
    };
    frame(0.0);
    // The panel is 220 by 160, so the row's middle is its middle, 110 by 80.
    // Halfway the row is 0.75 times as large and 20 to the right, in a panel
    // that is 1.5 times as large.
    let (outline, _) = on_screen(&frame(0.5));
    let (width, height) = (108.0 * 0.75 * 1.5, 48.0 * 0.75 * 1.5);
    let middle = UiPoint::new(110.0 + 20.0 * 1.5, 80.0);
    let expected = rect(
        middle.x - 0.5 * width,
        middle.y - 0.5 * height,
        middle.x + 0.5 * width,
        middle.y + 0.5 * height,
    );
    assert_near(outline, expected);
}
