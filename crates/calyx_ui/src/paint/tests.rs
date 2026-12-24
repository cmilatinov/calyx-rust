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
