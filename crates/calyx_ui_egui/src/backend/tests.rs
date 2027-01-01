use calyx_ui::{
    button, container, Anchor, PaintCommand, TextOutline, Theme, UiFont, UiFrame, UiInput, UiKey,
    UiKeyboardEvent, UiLength, UiRuntime, UiSize,
};

use super::*;
use crate::ui_context_painted_by;

const BOX: UiRect = UiRect {
    min: UiPoint::new(20.0, 20.0),
    max: UiPoint::new(120.0, 80.0),
};

fn scale(scale: f32) -> UiTransform {
    UiTransform {
        scale,
        ..Default::default()
    }
}

/// The shapes `paint` adds, with the HUD's fonts loaded.
fn shapes(paint: impl Fn(&mut EguiUiBackend)) -> Vec<egui::epaint::ClippedShape> {
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), install_fonts);
    let output = ctx.run(Default::default(), |ctx| {
        let painter = ctx.layer_painter(egui::LayerId::background());
        paint(&mut EguiUiBackend::new(&painter));
    });
    output.shapes
}

fn egui_rect(min: (f32, f32), max: (f32, f32)) -> egui::Rect {
    egui::Rect::from_min_max(min.into(), max.into())
}

fn assert_near(rect: egui::Rect, expected: egui::Rect) {
    let near =
        (rect.min - expected.min).length() < 0.01 && (rect.max - expected.max).length() < 0.01;
    assert!(near, "{rect:?} is not {expected:?}");
}

#[test]
fn a_translucent_color_covers_its_share_of_what_lies_under_it() {
    let shapes = shapes(|backend| {
        backend.fill_rect(BOX, UiColor::rgba(100, 200, 40, 51), CornerRadius::all(0.0));
    });
    let egui::Shape::Rect(rect) = &shapes[0].shape else {
        panic!("{shapes:?}");
    };
    // egui adds these to what is there, times the rest of the alpha. A fifth of the
    // color goes into it.
    assert_eq!(rect.fill.to_array(), [20, 40, 8, 51]);
}

#[test]
fn a_scaled_box_keeps_its_rounded_corners() {
    let shapes = shapes(|backend| {
        backend.push_transform(BOX, scale(0.5));
        backend.fill_rect(BOX, UiColor::WHITE, CornerRadius::all(20.0));
        let border = Border::solid(UiColor::WHITE, 4.0);
        backend.stroke_rect(BOX, border, CornerRadius::all(20.0));
    });
    assert_eq!(shapes.len(), 2);
    let half = egui_rect((45.0, 35.0), (95.0, 65.0));
    // The line of the border runs along its middle, inside the box.
    for (shape, inside) in shapes.iter().zip([0.0, 1.0]) {
        let half = half.shrink(inside);
        let egui::Shape::Path(path) = &shape.shape else {
            panic!("{shape:?}");
        };
        assert!(path.closed);
        assert_near(egui::Rect::from_points(&path.points), half);
        // The corner itself is cut off, by the arc of a circle.
        let nearest = |corner: egui::Pos2| {
            let distances = path.points.iter().map(|point| point.distance(corner));
            distances.fold(f32::INFINITY, f32::min)
        };
        let cut = (10.0 - inside) * (2.0_f32.sqrt() - 1.0);
        assert!((nearest(half.min) - cut).abs() < 0.2);
        assert!((nearest(half.right_bottom()) - cut).abs() < 0.2);
    }
    let egui::Shape::Path(line) = &shapes[1].shape else {
        unreachable!();
    };
    assert_eq!(line.stroke.width, 2.0);
}

#[test]
fn text_scales_with_the_box_around_it() {
    let label = |outline| PaintText {
        position: BOX.min,
        text: "Two words".into(),
        font: UiFont::Regular,
        font_size: 20.0,
        scale: 1.0,
        color: UiColor::WHITE,
        anchor: Anchor::TopLeft,
        max_width: Some(100.0),
        wrap: false,
        outline,
    };
    let bounds = |outline, factor: Option<f32>| {
        let shapes = shapes(|backend| {
            if let Some(factor) = factor {
                backend.push_transform(BOX, scale(factor));
            }
            backend.draw_text(&label(outline));
        });
        assert_eq!(shapes.len(), 1);
        shapes[0].shape.visual_bounding_rect()
    };
    let middle = egui::pos2(70.0, 50.0);
    for outline in [TextOutline::none(), TextOutline::solid(UiColor::BLACK, 2.0)] {
        let rest = bounds(outline, None);
        for factor in [0.5, 1.5] {
            let place = |point: egui::Pos2| middle + (point - middle) * factor;
            let expected = egui::Rect::from_min_max(place(rest.min), place(rest.max));
            assert_near(bounds(outline, Some(factor)), expected);
        }
    }
}

#[test]
fn a_scaled_text_field_and_line_scale_everything_they_paint() {
    let shapes = shapes(|backend| {
        backend.push_transform(BOX, scale(0.5));
        backend.draw_text_field(&TextFieldText {
            rect: BOX,
            text: "abc".into(),
            font: UiFont::Regular,
            font_size: 20.0,
            color: UiColor::WHITE,
            indent: 0.0,
            scroll: 0.0,
            selection: 0..3,
            selection_color: UiColor::WHITE,
            caret: Some(3),
            caret_color: UiColor::WHITE,
        });
        backend.draw_line(BOX.min, BOX.max, UiColor::WHITE, 4.0);
    });
    let half = egui_rect((45.0, 35.0), (95.0, 65.0));
    assert_eq!(shapes.len(), 4);
    for shape in &shapes[..3] {
        assert!(half.contains_rect(shape.shape.visual_bounding_rect()));
        assert!(half.expand(1.0).contains_rect(shape.clip_rect));
    }
    let egui::Shape::LineSegment { points, stroke } = &shapes[3].shape else {
        panic!("{:?}", shapes[3]);
    };
    assert_eq!((points[0], points[1]), (half.min, half.max));
    assert_eq!(stroke.width, 2.0);
}

#[test]
fn a_clip_scales_with_the_box_around_it() {
    let shapes = shapes(|backend| {
        backend.push_transform(BOX, scale(0.5));
        backend.push_clip(BOX);
        backend.fill_rect(BOX, UiColor::WHITE, CornerRadius::none());
    });
    assert_near(shapes[0].clip_rect, egui_rect((45.0, 35.0), (95.0, 65.0)));
}

#[test]
fn a_transform_inside_another_moves_with_it() {
    let inner = UiRect {
        min: UiPoint::new(20.0, 20.0),
        max: UiPoint::new(40.0, 40.0),
    };
    let shapes = shapes(|backend| {
        backend.push_transform(BOX, scale(0.5));
        backend.push_transform(inner, scale(0.5));
        backend.fill_rect(inner, UiColor::WHITE, CornerRadius::none());
        backend.pop_transform();
        backend.fill_rect(inner, UiColor::WHITE, CornerRadius::none());
    });
    let place = |shape: &egui::epaint::ClippedShape| shape.shape.visual_bounding_rect();
    assert_near(place(&shapes[0]), egui_rect((47.5, 37.5), (52.5, 42.5)));
    assert_near(place(&shapes[1]), egui_rect((45.0, 35.0), (55.0, 45.0)));
}

fn viewport(width: f32, height: f32) -> UiRect {
    UiRect::from_min_size(UiPoint::ZERO, UiSize::new(width, height))
}

#[test]
fn egui_clip_rects_are_intersected_for_nested_clips() {
    let parent = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 100.0));
    let child = egui::Rect::from_min_max(egui::pos2(-10.0, 10.0), egui::pos2(50.0, 150.0));

    let clip = crate::backend::intersect_clip_rect(parent, child);

    assert_eq!(
        clip,
        egui::Rect::from_min_max(egui::pos2(0.0, 10.0), egui::pos2(50.0, 100.0))
    );
}

#[test]
fn egui_polygon_respects_transform_and_clip_and_restores_frame_state() {
    let context = egui::Context::default();
    let output = context.run(egui::RawInput::default(), |ctx| {
        let painter = ctx.layer_painter(egui::LayerId::background());
        let mut backend = EguiUiBackend::new(&painter);
        let bounds = viewport(100.0, 100.0);
        backend.push_clip(viewport(80.0, 90.0));
        backend.push_clip(viewport(90.0, 70.0));
        backend.push_transform(
            bounds,
            UiTransform {
                scale: 2.0,
                ..Default::default()
            },
        );
        let points = [
            UiPoint::new(40.0, 40.0),
            UiPoint::new(60.0, 40.0),
            UiPoint::new(50.0, 60.0),
        ];
        backend.fill_polygon(&points[..2], UiColor::WHITE);
        backend.fill_polygon(&points, UiColor::WHITE);
        backend.end_frame();
        backend.fill_polygon(&points, UiColor::WHITE);
    });
    let polygons: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| {
            if let egui::Shape::Path(path) = &shape.shape {
                Some((shape.clip_rect, path))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(polygons.len(), 2);
    assert_eq!(
        polygons[0].0,
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(80.0, 70.0))
    );
    assert_eq!(
        polygons[0].1.points,
        vec![
            egui::pos2(30.0, 30.0),
            egui::pos2(70.0, 30.0),
            egui::pos2(50.0, 70.0)
        ]
    );
    assert_eq!(polygons[1].1.points[0], egui::pos2(40.0, 40.0));
    assert_ne!(polygons[0].0, polygons[1].0);
}

#[test]
fn egui_triangle_mesh_respects_transform_and_clip_and_keeps_joined_edges() {
    let points = vec![
        UiPoint::new(40.0, 40.0),
        UiPoint::new(60.0, 40.0),
        UiPoint::new(60.0, 60.0),
        UiPoint::new(40.0, 60.0),
    ];
    let indices = vec![0, 1, 2, 0, 2, 3];
    let context = egui::Context::default();
    let output = context.run(egui::RawInput::default(), |ctx| {
        let painter = ctx.layer_painter(egui::LayerId::background());
        let mut backend = EguiUiBackend::new(&painter);
        backend.push_clip(viewport(80.0, 70.0));
        backend.push_transform(
            viewport(100.0, 100.0),
            UiTransform {
                scale: 2.0,
                ..Default::default()
            },
        );
        backend.fill_triangle_mesh(&points, &[0, 1, 4], UiColor::WHITE);
        backend.fill_triangle_mesh(&points, &indices, UiColor::WHITE);
    });
    let meshes: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| {
            if let egui::Shape::Mesh(mesh) = &shape.shape {
                Some((shape.clip_rect, mesh))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(meshes.len(), 1);
    assert_eq!(
        meshes[0].0,
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(80.0, 70.0))
    );
    assert_eq!(meshes[0].1.indices, indices);
    assert_eq!(meshes[0].1.vertices.len(), 4);
    assert_eq!(meshes[0].1.vertices[0].pos, egui::pos2(30.0, 30.0));
}

#[test]
fn ctrl_moves_and_deletes_by_words_and_leaves_other_shortcuts_out() {
    use egui::{Key, Modifiers};
    let (ctrl, shift) = (Modifiers::COMMAND, Modifiers::SHIFT);
    let cases = [
        (Key::ArrowLeft, ctrl, Some(UiKey::CtrlArrowLeft)),
        (Key::ArrowRight, ctrl, Some(UiKey::CtrlArrowRight)),
        (
            Key::ArrowLeft,
            ctrl | shift,
            Some(UiKey::CtrlShiftArrowLeft),
        ),
        (
            Key::ArrowRight,
            ctrl | shift,
            Some(UiKey::CtrlShiftArrowRight),
        ),
        (Key::Backspace, ctrl, Some(UiKey::CtrlBackspace)),
        (Key::Delete, ctrl, Some(UiKey::CtrlDelete)),
        (Key::ArrowLeft, Modifiers::NONE, Some(UiKey::ArrowLeft)),
        (Key::Z, ctrl | Modifiers::ALT, None),
        (Key::Enter, ctrl, None),
        (Key::S, ctrl, None),
    ];
    for (key, modifiers, expected) in cases {
        let event = egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let expected = expected.map(UiKeyboardEvent::Key);
        assert_eq!(keyboard_event(&event), expected, "{key:?} {modifiers:?}");
    }
}

/// The focus ring the frame paints, in `color`.
fn ring(frame: &UiFrame, color: UiColor) -> UiRect {
    let mut commands = frame.paint_commands.iter();
    let ring = commands.find_map(|command| match command {
        PaintCommand::StrokeRect { rect, border, .. } if border.color == color => Some(*rect),
        _ => None,
    });
    ring.expect("a focus ring")
}

/// How far the ring of a button `left` units from the corner of a view of size
/// `view` lies from it on each side in pixels, once both are rounded to them.
fn ring_distances(left: f32, view: UiSize, pixels_per_point: f32) -> [f32; 4] {
    let theme = Theme::default().scaled_to(UiSize::new(1600.0, 900.0), 0.85);
    let root = container()
        .padding(EdgeInsets::all(left))
        .child(button("one").id("one").width(UiLength::Px(33.3)));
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
            &ui_context_painted_by(ctx),
            UiRect::from_min_size(UiPoint::ZERO, view),
            UiInput {
                keyboard: vec![UiKeyboardEvent::Key(UiKey::Tab)],
                ..Default::default()
            },
            &theme,
        );
        let node = frame.layout.find(&"one".into()).unwrap();
        let outline = ring(&frame, theme.colors.ring);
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
    let edge = UiRect {
        min: UiPoint::new(20.0, 20.0),
        max: UiPoint::new(120.0, 60.0),
    };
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

#[test]
fn a_see_through_color_blends_halfway_to_what_is_under_it() {
    let paper = to_egui_color(UiColor::rgba(240, 240, 240, 128));
    assert_eq!(paper.to_array(), [120, 120, 120, 128]);
    // Over a mid grey, as egui's shader blends it.
    let blended = paper.r() as f32 + 100.0 * (1.0 - paper.a() as f32 / 255.0);
    assert!((blended - 170.0).abs() < 1.0);
    assert_eq!(
        to_egui_color(UiColor::rgba(9, 8, 7, 255)),
        egui::Color32::from_rgb(9, 8, 7)
    );
    assert_eq!(
        to_egui_color(UiColor::rgba(9, 8, 7, 0)),
        egui::Color32::TRANSPARENT
    );
}

#[test]
fn a_polyline_is_one_scaled_path_with_smoothed_edges() {
    let points = [
        UiPoint::new(40.0, 40.0),
        UiPoint::new(60.0, 40.0),
        UiPoint::new(50.0, 60.0),
    ];
    let context = egui::Context::default();
    let output = context.run(egui::RawInput::default(), |ctx| {
        let painter = ctx.layer_painter(egui::LayerId::background());
        let mut backend = EguiUiBackend::new(&painter);
        backend.push_transform(viewport(100.0, 100.0), scale(2.0));
        backend.draw_polyline(&points[..1], false, UiColor::WHITE, 3.0);
        backend.draw_polyline(&points, false, UiColor::WHITE, 3.0);
        backend.draw_polyline(&points, true, UiColor::WHITE, 3.0);
    });
    let paths: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Path(path) => Some(path),
            _ => None,
        })
        .collect();
    assert_eq!(paths.len(), 2);
    assert_eq!([paths[0].closed, paths[1].closed], [false, true]);
    for path in paths {
        assert_eq!(path.points[0], egui::pos2(30.0, 30.0));
        assert_eq!(path.stroke.width, 6.0);
    }
    // Its edges fade to nothing.
    let meshes = context.tessellate(output.shapes, 1.0);
    let clear = meshes.iter().any(|shape| match &shape.primitive {
        egui::epaint::Primitive::Mesh(mesh) => mesh
            .vertices
            .iter()
            .any(|vertex| vertex.color == egui::Color32::TRANSPARENT),
        _ => false,
    });
    assert!(clear);
}
