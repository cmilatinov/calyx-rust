use crate::reflect::type_registry::TypeRegistry;
use crate::reflect::{ReflectedType, TypeInfo};

use super::*;

pub(super) fn viewport(width: f32, height: f32) -> UiRect {
    UiRect::from_min_size(UiPoint::ZERO, UiSize::new(width, height))
}

pub(super) fn pointer(x: f32, y: f32, down: bool) -> UiInput {
    pointer_dt(x, y, down, 0.0)
}

pub(super) fn pointer_dt(x: f32, y: f32, down: bool, delta_time: f32) -> UiInput {
    UiInput {
        pointer_position: Some(UiPoint::new(x, y)),
        pointer_down: down,
        delta_time,
        ..Default::default()
    }
}

pub(super) fn no_pointer(delta_time: f32) -> UiInput {
    UiInput {
        pointer_position: None,
        pointer_down: false,
        delta_time,
        ..Default::default()
    }
}

fn node_rect(frame: &UiFrame, id: &str) -> UiRect {
    frame
        .layout
        .find(&ElementId::from(id))
        .unwrap_or_else(|| panic!("missing node {id}"))
        .rect
}

struct ExamplePrimitiveHud {
    title: String,
    meter_value: f32,
    margin: EdgeInsets,
}

impl Widget for ExamplePrimitiveHud {
    fn build(&self, ui: &mut UiArena) -> UiNodeHandle {
        let title = ui
            .text(self.title.clone())
            .id(ui, "example-title")
            .style(
                ui,
                StylePatch::default()
                    .text_color(UiColor::rgba(236, 240, 244, 255))
                    .font_size(14.0),
            )
            .pointer_events(ui, PointerEvents::None);
        let value = ui
            .text(format!(
                "{:03}%",
                (self.meter_value.clamp(0.0, 1.0) * 100.0) as u32
            ))
            .id(ui, "example-value")
            .style(
                ui,
                StylePatch::default()
                    .text_color(UiColor::rgba(150, 190, 240, 255))
                    .font_size(12.0),
            )
            .pointer_events(ui, PointerEvents::None);
        let header = ui
            .row()
            .id(ui, "example-header")
            .justify_content(ui, JustifyContent::SpaceBetween)
            .pointer_events(ui, PointerEvents::None)
            .child(ui, title)
            .child(ui, value);
        let meter = ui
            .progress_bar(self.meter_value, UiColor::rgba(150, 190, 240, 255))
            .id(ui, "example-meter")
            .background(ui, UiColor::rgba(24, 28, 32, 230))
            .border(ui, Border::solid(UiColor::rgba(90, 104, 116, 255), 1.0))
            .radius(ui, CornerRadius::all(2.0))
            .height(ui, UiLength::Px(12.0))
            .width(ui, UiLength::Fill)
            .pointer_events(ui, PointerEvents::None);

        ui.column()
            .id(ui, "example-hud")
            .style(
                ui,
                StylePatch::default()
                    .background(UiColor::rgba(12, 16, 20, 220))
                    .border(Border::solid(UiColor::rgba(90, 104, 116, 255), 1.0))
                    .radius(CornerRadius::all(4.0))
                    .padding(EdgeInsets::all(8.0))
                    .gap(6.0)
                    .pointer_events(PointerEvents::None),
            )
            .width(ui, UiLength::Px(180.0))
            .height(ui, UiLength::Px(58.0))
            .margin(ui, self.margin)
            .child(ui, header)
            .child(ui, meter)
    }
}

#[test]
fn row_layout_applies_flex_gap_padding_and_constraints() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let fixed = ui
        .sized_box()
        .id(&mut ui, "fixed")
        .width(&mut ui, UiLength::Px(50.0))
        .height(&mut ui, UiLength::Px(20.0));
    let flex = ui
        .sized_box()
        .id(&mut ui, "flex")
        .width(&mut ui, UiLength::Fill)
        .height(&mut ui, UiLength::Px(20.0))
        .flex_grow(&mut ui, 1.0);
    let root = ui
        .row()
        .id(&mut ui, "root")
        .padding(&mut ui, EdgeInsets::all(10.0))
        .gap(&mut ui, 5.0)
        .child(&mut ui, fixed)
        .child(&mut ui, flex);

    let frame = runtime.frame(&ui, root, viewport(200.0, 60.0), UiInput::default(), &theme);

    assert_eq!(node_rect(&frame, "root"), viewport(200.0, 60.0));
    assert_eq!(
        node_rect(&frame, "fixed"),
        UiRect::from_min_size(UiPoint::new(10.0, 10.0), UiSize::new(50.0, 20.0))
    );
    assert_eq!(
        node_rect(&frame, "flex"),
        UiRect::from_min_size(UiPoint::new(65.0, 10.0), UiSize::new(125.0, 20.0))
    );
}

#[test]
fn row_layout_shrinks_fixed_children_when_they_overflow() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let first = ui
        .sized_box()
        .id(&mut ui, "first")
        .width(&mut ui, UiLength::Px(80.0))
        .height(&mut ui, UiLength::Px(10.0));
    let second = ui
        .sized_box()
        .id(&mut ui, "second")
        .width(&mut ui, UiLength::Px(80.0))
        .height(&mut ui, UiLength::Px(10.0));
    let root = ui
        .row()
        .id(&mut ui, "root")
        .children(&mut ui, [first, second]);

    let frame = runtime.frame(&ui, root, viewport(100.0, 40.0), UiInput::default(), &theme);

    assert_eq!(node_rect(&frame, "first").width(), 50.0);
    assert_eq!(node_rect(&frame, "second").min.x, 50.0);
    assert_eq!(node_rect(&frame, "second").width(), 50.0);
}

#[test]
fn flex_shrink_zero_keeps_child_size_when_space_is_tight() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let fixed = ui
        .sized_box()
        .id(&mut ui, "fixed")
        .width(&mut ui, UiLength::Px(70.0))
        .height(&mut ui, UiLength::Px(10.0))
        .flex_shrink(&mut ui, 0.0);
    let flexible = ui
        .sized_box()
        .id(&mut ui, "flexible")
        .width(&mut ui, UiLength::Px(70.0))
        .height(&mut ui, UiLength::Px(10.0));
    let root = ui
        .row()
        .id(&mut ui, "root")
        .children(&mut ui, [fixed, flexible]);

    let frame = runtime.frame(&ui, root, viewport(100.0, 40.0), UiInput::default(), &theme);

    assert_eq!(node_rect(&frame, "fixed").width(), 70.0);
    assert_eq!(node_rect(&frame, "flexible").min.x, 70.0);
    assert_eq!(node_rect(&frame, "flexible").width(), 30.0);
}

#[test]
fn row_layout_distributes_space_between_children() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let first = ui
        .sized_box()
        .id(&mut ui, "first")
        .width(&mut ui, UiLength::Px(20.0))
        .height(&mut ui, UiLength::Px(10.0));
    let second = ui
        .sized_box()
        .id(&mut ui, "second")
        .width(&mut ui, UiLength::Px(20.0))
        .height(&mut ui, UiLength::Px(10.0));
    let third = ui
        .sized_box()
        .id(&mut ui, "third")
        .width(&mut ui, UiLength::Px(20.0))
        .height(&mut ui, UiLength::Px(10.0));
    let root = ui
        .row()
        .id(&mut ui, "root")
        .justify_content(&mut ui, JustifyContent::SpaceBetween)
        .children(&mut ui, [first, second, third]);

    let frame = runtime.frame(&ui, root, viewport(200.0, 40.0), UiInput::default(), &theme);

    assert_eq!(node_rect(&frame, "first").min.x, 0.0);
    assert_eq!(node_rect(&frame, "second").min.x, 90.0);
    assert_eq!(node_rect(&frame, "third").min.x, 180.0);
}

#[test]
fn row_layout_includes_child_margins_in_spacing() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let first = ui
        .sized_box()
        .id(&mut ui, "first")
        .width(&mut ui, UiLength::Px(20.0))
        .height(&mut ui, UiLength::Px(10.0))
        .margin(
            &mut ui,
            EdgeInsets {
                top: 2.0,
                right: 10.0,
                bottom: 3.0,
                left: 5.0,
            },
        );
    let second = ui
        .sized_box()
        .id(&mut ui, "second")
        .width(&mut ui, UiLength::Px(20.0))
        .height(&mut ui, UiLength::Px(10.0))
        .margin(
            &mut ui,
            EdgeInsets {
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
                left: 7.0,
            },
        );
    let root = ui
        .row()
        .id(&mut ui, "root")
        .gap(&mut ui, 4.0)
        .child(&mut ui, first)
        .child(&mut ui, second);

    let frame = runtime.frame(&ui, root, viewport(100.0, 50.0), UiInput::default(), &theme);

    assert_eq!(
        node_rect(&frame, "first"),
        UiRect::from_min_size(UiPoint::new(5.0, 2.0), UiSize::new(20.0, 10.0))
    );
    assert_eq!(
        node_rect(&frame, "second"),
        UiRect::from_min_size(UiPoint::new(46.0, 0.0), UiSize::new(20.0, 10.0))
    );
}

#[test]
fn column_layout_includes_child_margins_in_spacing() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let first = ui
        .sized_box()
        .id(&mut ui, "first")
        .width(&mut ui, UiLength::Px(12.0))
        .height(&mut ui, UiLength::Px(20.0))
        .margin(
            &mut ui,
            EdgeInsets {
                top: 0.0,
                right: 0.0,
                bottom: 10.0,
                left: 4.0,
            },
        );
    let second = ui
        .sized_box()
        .id(&mut ui, "second")
        .width(&mut ui, UiLength::Px(12.0))
        .height(&mut ui, UiLength::Px(20.0))
        .margin(
            &mut ui,
            EdgeInsets {
                top: 5.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0,
            },
        );
    let root = ui
        .column()
        .id(&mut ui, "root")
        .gap(&mut ui, 2.0)
        .child(&mut ui, first)
        .child(&mut ui, second);

    let frame = runtime.frame(&ui, root, viewport(50.0, 100.0), UiInput::default(), &theme);

    assert_eq!(
        node_rect(&frame, "first"),
        UiRect::from_min_size(UiPoint::new(4.0, 0.0), UiSize::new(12.0, 20.0))
    );
    assert_eq!(
        node_rect(&frame, "second"),
        UiRect::from_min_size(UiPoint::new(0.0, 37.0), UiSize::new(12.0, 20.0))
    );
}

#[test]
fn space_between_layout_includes_child_margins() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let first = ui
        .sized_box()
        .id(&mut ui, "first")
        .width(&mut ui, UiLength::Px(20.0))
        .height(&mut ui, UiLength::Px(10.0))
        .margin(&mut ui, EdgeInsets::symmetric(5.0, 0.0));
    let second = ui
        .sized_box()
        .id(&mut ui, "second")
        .width(&mut ui, UiLength::Px(20.0))
        .height(&mut ui, UiLength::Px(10.0))
        .margin(
            &mut ui,
            EdgeInsets {
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
                left: 10.0,
            },
        );
    let root = ui
        .row()
        .id(&mut ui, "root")
        .justify_content(&mut ui, JustifyContent::SpaceBetween)
        .child(&mut ui, first)
        .child(&mut ui, second);

    let frame = runtime.frame(&ui, root, viewport(200.0, 40.0), UiInput::default(), &theme);

    assert_eq!(node_rect(&frame, "first").min.x, 5.0);
    assert_eq!(node_rect(&frame, "second").min.x, 180.0);
}

#[test]
fn style_resolution_applies_inline_and_state_overrides() {
    let mut runtime = UiRuntime::default();
    let theme = Theme::default();
    let mut ui = UiArena::default();
    let root = ui
        .container()
        .id(&mut ui, "panel")
        .style(
            &mut ui,
            StylePatch::default()
                .padding(EdgeInsets::all(2.0))
                .background(UiColor::rgba(10, 20, 30, 200))
                .radius(CornerRadius::all(4.0)),
        )
        .hover_style(
            &mut ui,
            StylePatch::default()
                .background(theme.colors.hover)
                .radius(CornerRadius::left(6.0)),
        );

    let frame = runtime.frame(
        &ui,
        root,
        viewport(320.0, 200.0),
        pointer(1.0, 1.0, false),
        &theme,
    );
    let panel = frame.layout.find(&ElementId::from("panel")).unwrap();

    assert_eq!(panel.style.padding, EdgeInsets::all(2.0));
    assert_eq!(panel.style.background, theme.colors.hover);
    assert_eq!(panel.style.radius, CornerRadius::left(6.0));
}

#[test]
fn progress_bar_clamps_value_and_generates_fill_command() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let root = ui
        .progress_bar(2.0, UiColor::rgba(10, 200, 20, 255))
        .id(&mut ui, "health")
        .width(&mut ui, UiLength::Px(100.0))
        .height(&mut ui, UiLength::Px(10.0))
        .padding(&mut ui, EdgeInsets::ZERO)
        .radius(&mut ui, CornerRadius::all(3.0));

    let frame = runtime.frame(
        &ui,
        root,
        viewport(200.0, 100.0),
        UiInput::default(),
        &theme,
    );

    assert!(frame.paint_commands.iter().any(|command| {
        matches!(
            command,
            PaintCommand::FillRect { rect, color, radius }
                if rect.width() == 100.0
                    && *color == UiColor::rgba(10, 200, 20, 255)
                    && *radius == CornerRadius::all(3.0)
        )
    }));
}

#[test]
fn widget_trait_composes_engine_primitives_into_example_hud() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let root = ui.build(ExamplePrimitiveHud {
        title: "SYSTEM".to_owned(),
        meter_value: 0.42,
        margin: EdgeInsets {
            top: 12.0,
            right: 0.0,
            bottom: 0.0,
            left: 16.0,
        },
    });

    let frame = runtime.frame(
        &ui,
        root,
        viewport(320.0, 200.0),
        UiInput::default(),
        &theme,
    );

    assert_eq!(
        node_rect(&frame, "example-hud").min,
        UiPoint::new(16.0, 12.0)
    );
    assert!(frame
        .paint_commands
        .iter()
        .any(|command| matches!(command, PaintCommand::Text { text, .. } if text == "SYSTEM")));
    assert!(frame.paint_commands.iter().any(|command| {
        matches!(
            command,
            PaintCommand::FillRect { rect, color, .. }
                if (rect.width() - 68.88).abs() < 0.01
                    && *color == UiColor::rgba(150, 190, 240, 255)
        )
    }));
}

#[test]
fn paint_commands_include_rounded_background_border_text_clip_and_transform() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let label = ui.text("HP").id(&mut ui, "label");
    let root = ui
        .container()
        .id(&mut ui, "panel")
        .width(&mut ui, UiLength::Px(80.0))
        .height(&mut ui, UiLength::Px(40.0))
        .padding(&mut ui, EdgeInsets::all(4.0))
        .background(&mut ui, UiColor::rgba(1, 2, 3, 255))
        .border(&mut ui, Border::solid(UiColor::rgba(9, 8, 7, 255), 2.0))
        .radius(&mut ui, CornerRadius::all(5.0))
        .style(
            &mut ui,
            StylePatch::default()
                .clip(true)
                .transform(UiTransform::tilt_degrees(4.0, -8.0)),
        )
        .child(&mut ui, label);

    let frame = runtime.frame(&ui, root, viewport(100.0, 60.0), UiInput::default(), &theme);

    let fill_index = frame
        .paint_commands
        .iter()
        .position(|command| matches!(command, PaintCommand::FillRect { .. }))
        .unwrap();
    let clip_index = frame
        .paint_commands
        .iter()
        .position(|command| matches!(command, PaintCommand::PushClip(_)))
        .unwrap();
    assert!(fill_index < clip_index);
    assert!(frame
        .paint_commands
        .iter()
        .any(|command| matches!(command, PaintCommand::PushTransform { .. })));
    assert!(frame.paint_commands.iter().any(|command| {
        matches!(
            command,
            PaintCommand::FillRect { radius, .. } if *radius == CornerRadius::all(5.0)
        )
    }));
    assert!(frame.paint_commands.iter().any(|command| {
        matches!(
            command,
            PaintCommand::StrokeRect { border, radius, .. }
                if border.width == 2.0 && *radius == CornerRadius::all(5.0)
        )
    }));
    assert!(frame
        .paint_commands
        .iter()
        .any(|command| matches!(command, PaintCommand::Text { text, .. } if text == "HP")));
    assert!(matches!(
        frame.paint_commands.last(),
        Some(PaintCommand::PopTransform)
    ));
}

#[test]
fn backend_adapter_forwards_expected_operations() {
    let rect = viewport(50.0, 20.0);
    let transform = UiTransform::tilt_degrees(3.0, -5.0);
    let commands = vec![
        PaintCommand::PushClip(rect),
        PaintCommand::PushTransform { rect, transform },
        PaintCommand::FillRect {
            rect,
            color: UiColor::rgba(1, 2, 3, 255),
            radius: CornerRadius::top(4.0),
        },
        PaintCommand::Text {
            rect,
            text: "Ammo".to_owned(),
            color: UiColor::WHITE,
            font_size: 12.0,
        },
        PaintCommand::Image {
            rect,
            texture: "icon/ammo".to_owned(),
            tint: UiColor::WHITE,
            radius: CornerRadius::none(),
        },
        PaintCommand::PopTransform,
        PaintCommand::PopClip,
    ];
    let mut backend = RecordingBackend::<String>::default();

    render_commands(&mut backend, rect, 1.0, &commands, str::to_owned);

    assert_eq!(
        backend.ops.first(),
        Some(&BackendOp::BeginFrame {
            viewport: rect,
            scale_factor: 1.0
        })
    );
    assert!(backend.ops.contains(&BackendOp::PushClip(rect)));
    assert!(backend
        .ops
        .contains(&BackendOp::PushTransform { rect, transform }));
    assert!(backend.ops.iter().any(|op| {
        matches!(
            op,
            BackendOp::FillRect { radius, .. } if *radius == CornerRadius::top(4.0)
        )
    }));
    assert!(backend
        .ops
        .iter()
        .any(|op| matches!(op, BackendOp::Text { text, .. } if text == "Ammo")));
    assert!(backend
        .ops
        .iter()
        .any(|op| matches!(op, BackendOp::Image { texture, .. } if texture == "icon/ammo")));
    assert_eq!(backend.ops.last(), Some(&BackendOp::EndFrame));
}

#[test]
fn egui_clip_rects_are_intersected_for_nested_clips() {
    let parent = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 100.0));
    let child = egui::Rect::from_min_max(egui::pos2(-10.0, 10.0), egui::pos2(50.0, 150.0));

    let clip = crate::ui::backend::intersect_clip_rect(parent, child);

    assert_eq!(
        clip,
        egui::Rect::from_min_max(egui::pos2(0.0, 10.0), egui::pos2(50.0, 100.0))
    );
}

#[test]
fn polygon_backend_preserves_vertices_and_ignores_incomplete_polygons() {
    let points = vec![
        UiPoint::new(5.0, 5.0),
        UiPoint::new(45.0, 5.0),
        UiPoint::new(25.0, 15.0),
    ];
    let commands = vec![
        PaintCommand::FillPolygon {
            points: points.clone(),
            color: UiColor::WHITE,
        },
        PaintCommand::FillPolygon {
            points: points[..2].to_vec(),
            color: UiColor::BLACK,
        },
    ];
    let mut backend = RecordingBackend::<String>::default();
    render_commands(
        &mut backend,
        viewport(50.0, 20.0),
        1.0,
        &commands,
        str::to_owned,
    );
    assert_eq!(backend.ops.len(), 3);
    assert_eq!(
        backend.ops[1],
        BackendOp::FillPolygon {
            points,
            color: UiColor::WHITE
        }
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
fn triangle_mesh_rejects_invalid_geometry_and_preserves_joined_edges() {
    let points = vec![
        UiPoint::new(40.0, 40.0),
        UiPoint::new(60.0, 40.0),
        UiPoint::new(60.0, 60.0),
        UiPoint::new(40.0, 60.0),
    ];
    let indices = vec![0, 1, 2, 0, 2, 3];
    let mut backend = RecordingBackend::<String>::default();
    for invalid in [vec![], vec![0, 1], vec![0, 1, 4]] {
        backend.fill_triangle_mesh(&points, &invalid, UiColor::WHITE);
    }
    backend.fill_triangle_mesh(&[UiPoint::new(f32::NAN, 0.0)], &[0, 0, 0], UiColor::WHITE);
    assert!(backend.ops.is_empty());
    render_commands(
        &mut backend,
        viewport(100.0, 100.0),
        1.0,
        &[PaintCommand::FillTriangleMesh {
            points: points.clone(),
            indices: indices.clone(),
            color: UiColor::WHITE,
        }],
        str::to_owned,
    );
    assert_eq!(
        backend.ops[1],
        BackendOp::FillTriangleMesh {
            points: points.clone(),
            indices: indices.clone(),
            color: UiColor::WHITE
        }
    );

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
fn custom_widget_can_be_allocated_without_engine_enum_changes() {
    struct BadgeWidget;

    impl UiWidget for BadgeWidget {
        fn default_size(&self, _style: &Style, _max: UiSize) -> UiSize {
            UiSize::new(24.0, 12.0)
        }

        fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
            commands.push(PaintCommand::PushClip(node.rect));
        }
    }

    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let root = ui.alloc_node(BadgeWidget).id(&mut ui, "badge");

    let frame = runtime.frame(&ui, root, viewport(100.0, 50.0), UiInput::default(), &theme);

    assert_eq!(node_rect(&frame, "badge").size(), UiSize::new(24.0, 12.0));
    assert!(frame
        .paint_commands
        .iter()
        .any(|command| matches!(command, PaintCommand::PushClip(rect) if rect.size() == UiSize::new(24.0, 12.0))));
}

#[test]
fn full_frame_loop_handles_layout_interaction_and_backend_output() {
    let mut runtime = UiRuntime::default();
    let theme = Theme::default();
    let mut ui = UiArena::default();
    let fire = ui
        .button("Fire")
        .id(&mut ui, "fire")
        .width(&mut ui, UiLength::Px(80.0))
        .height(&mut ui, UiLength::Px(32.0));
    let root = ui
        .column()
        .id(&mut ui, "hud")
        .padding(&mut ui, EdgeInsets::all(4.0))
        .child(&mut ui, fire);

    runtime.frame(
        &ui,
        root,
        viewport(320.0, 200.0),
        pointer(10.0, 10.0, true),
        &theme,
    );
    let frame = runtime.frame(
        &ui,
        root,
        viewport(320.0, 200.0),
        pointer(10.0, 10.0, false),
        &theme,
    );
    let mut backend = RecordingBackend::<String>::default();
    render_commands(
        &mut backend,
        viewport(320.0, 200.0),
        1.0,
        &frame.paint_commands,
        str::to_owned,
    );

    assert!(frame.clicked("fire"));
    assert_eq!(node_rect(&frame, "fire").min, UiPoint::new(4.0, 4.0));
    assert!(backend
        .ops
        .iter()
        .any(|op| matches!(op, BackendOp::Text { text, .. } if text == "Fire")));
}

#[test]
fn theme_and_style_are_registered_for_reflection() {
    let mut registry = TypeRegistry {
        types: Default::default(),
        identities: Default::default(),
        plugin: Default::default(),
        post_process_passes: Vec::new(),
    };
    Theme::register(&mut registry);
    Style::register(&mut registry);
    CornerRadius::register(&mut registry);
    UiTransform::register(&mut registry);

    assert!(matches!(
        registry.type_info::<Theme>(),
        Some(TypeInfo::Struct(_))
    ));
    assert!(matches!(
        registry.type_info::<Style>(),
        Some(TypeInfo::Struct(_))
    ));
    assert!(matches!(
        registry.type_info::<CornerRadius>(),
        Some(TypeInfo::Struct(_))
    ));
    assert!(matches!(
        registry.type_info::<UiTransform>(),
        Some(TypeInfo::Struct(_))
    ));
}
