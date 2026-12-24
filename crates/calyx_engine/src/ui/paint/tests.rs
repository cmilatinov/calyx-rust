use crate::ui::runtime::tests::{button, key, Harness};
use crate::ui::*;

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

/// How far the ring of a button `left` units from the corner of a view of size
/// `view` lies from it on each side in pixels, once both are rounded to them.
fn ring_distances(left: f32, view: UiSize, pixels_per_point: f32) -> [f32; 4] {
    let theme = Theme::default().scaled_to(UiSize::new(1600.0, 900.0), 0.85);
    let root = container()
        .padding(EdgeInsets::all(left))
        .child(button("one").width(UiLength::Px(33.3)));
    let input = egui::RawInput {
        viewports: [(
            egui::ViewportId::ROOT,
            egui::ViewportInfo {
                native_pixels_per_point: Some(pixels_per_point),
                ..Default::default()
            },
        )]
        .into_iter()
        .collect(),
        ..Default::default()
    };
    let mut distances = None;
    let _ = egui::Context::default().run(input, |ctx| {
        let frame = UiRuntime::default().frame(
            &root,
            &UiContext::painted_by(ctx),
            UiRect::from_min_size(UiPoint::ZERO, view),
            UiInput {
                keyboard: vec![key(UiKey::Tab)],
                ..Default::default()
            },
            &theme,
        );
        let node = frame.layout.find(&"one".into()).unwrap();
        let (outline, _) = ring(&frame).unwrap();
        let pixel = |point: f32| (point * pixels_per_point).round();
        let element = node.rect.scaled(node.scale);
        distances = Some([
            pixel(element.min.x) - pixel(outline.min.x),
            pixel(element.min.y) - pixel(outline.min.y),
            pixel(outline.max.x) - pixel(element.max.x),
            pixel(outline.max.y) - pixel(element.max.y),
        ]);
    });
    distances.unwrap()
}

#[test]
fn the_ring_is_as_far_from_its_element_on_every_side() {
    for (width, height) in [(1920.0, 1080.0), (1280.0, 720.0), (1024.0, 576.0)] {
        for pixels_per_point in [1.0, 1.25, 1.5, 2.0] {
            let mut seen = Vec::new();
            for step in 0..20 {
                let left = 10.0 + step as f32 * 0.37;
                let view = UiSize::new(width, height);
                let distances = ring_distances(left, view, pixels_per_point);
                assert!(
                    distances.iter().all(|distance| *distance == distances[0]),
                    "{distances:?} at {left} in {width} by {height}, {pixels_per_point}"
                );
                seen.push(distances[0]);
            }
            seen.dedup();
            assert_eq!(seen.len(), 1, "it is the same wherever the element is");
        }
    }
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

/// What egui paints for a border of 6 points around `edge`, with `transform`.
fn painted_border(edge: UiRect, transform: UiTransform) -> egui::Rect {
    let ctx = egui::Context::default();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        let painter = ctx.layer_painter(egui::LayerId::background());
        let mut backend = EguiUiBackend::new(&painter);
        if !transform.is_identity() {
            backend.push_transform(edge, transform);
        }
        backend.stroke_rect(
            edge,
            Border::solid(UiColor::WHITE, 6.0),
            CornerRadius::all(3.0),
        );
    });
    let mut painted = egui::Rect::NOTHING;
    for clipped in ctx.tessellate(output.shapes, 1.0) {
        if let egui::epaint::Primitive::Mesh(mesh) = clipped.primitive {
            painted = painted.union(mesh.calc_bounds());
        }
    }
    painted
}

#[test]
fn egui_paints_a_border_inside_its_element() {
    let edge = rect(20.0, 20.0, 120.0, 60.0);
    // Its edge is softened over one point.
    let around = egui::Rect::from_min_max(egui::pos2(19.0, 19.0), egui::pos2(121.0, 61.0));
    let flat = painted_border(edge, UiTransform::identity());
    assert!(around.contains_rect(flat), "{flat}");
    assert!(flat.contains_rect(around.shrink(1.0)), "{flat}");

    // A turn so small that it moves nothing by a point.
    let turned = UiTransform {
        rotate_z: 0.001,
        ..UiTransform::identity()
    };
    let turned = painted_border(edge, turned);
    assert!(around.contains_rect(turned), "{turned}");
}
