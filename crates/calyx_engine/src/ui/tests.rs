use crate::reflect::type_registry::TypeRegistry;
use crate::reflect::{ReflectedType, TypeInfo};

use super::*;

pub(super) mod hud;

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

impl ExamplePrimitiveHud {
    fn build(self) -> Element {
        let title = text(self.title)
            .id("example-title")
            .style(
                StylePatch::default()
                    .text_color(UiColor::rgba(236, 240, 244, 255))
                    .font_size(14.0),
            )
            .pointer_events(PointerEvents::None);
        let value = text(format!(
            "{:03}%",
            (self.meter_value.clamp(0.0, 1.0) * 100.0) as u32
        ))
        .id("example-value")
        .style(
            StylePatch::default()
                .text_color(UiColor::rgba(150, 190, 240, 255))
                .font_size(12.0),
        )
        .pointer_events(PointerEvents::None);
        let header = row()
            .id("example-header")
            .justify_content(JustifyContent::SpaceBetween)
            .pointer_events(PointerEvents::None)
            .child(title)
            .child(value);
        let meter = progress_bar(self.meter_value, UiColor::rgba(150, 190, 240, 255))
            .id("example-meter")
            .background(UiColor::rgba(24, 28, 32, 230))
            .border(Border::solid(UiColor::rgba(90, 104, 116, 255), 1.0))
            .radius(CornerRadius::all(2.0))
            .height(UiLength::Px(12.0))
            .width(UiLength::Fill)
            .pointer_events(PointerEvents::None);

        column()
            .id("example-hud")
            .style(
                StylePatch::default()
                    .background(UiColor::rgba(12, 16, 20, 220))
                    .border(Border::solid(UiColor::rgba(90, 104, 116, 255), 1.0))
                    .radius(CornerRadius::all(4.0))
                    .padding(EdgeInsets::all(8.0))
                    .gap(6.0)
                    .pointer_events(PointerEvents::None),
            )
            .width(UiLength::Px(180.0))
            .height(UiLength::Px(58.0))
            .margin(self.margin)
            .child(header)
            .child(meter)
    }
}

#[test]
fn row_layout_applies_flex_gap_padding_and_constraints() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let fixed = sized_box()
        .id("fixed")
        .width(UiLength::Px(50.0))
        .height(UiLength::Px(20.0));
    let flex = sized_box()
        .id("flex")
        .width(UiLength::Fill)
        .height(UiLength::Px(20.0))
        .flex_grow(1.0);
    let root = row()
        .id("root")
        .width(UiLength::Fill)
        .height(UiLength::Fill)
        .padding(EdgeInsets::all(10.0))
        .gap(5.0)
        .child(fixed)
        .child(flex);

    let frame = runtime.frame(
        &root,
        &UiContext::default(),
        viewport(200.0, 60.0),
        UiInput::default(),
        &theme,
    );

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
    let first = sized_box()
        .id("first")
        .width(UiLength::Px(80.0))
        .height(UiLength::Px(10.0));
    let second = sized_box()
        .id("second")
        .width(UiLength::Px(80.0))
        .height(UiLength::Px(10.0));
    let root = row().id("root").children([first, second]);

    let frame = runtime.frame(
        &root,
        &UiContext::default(),
        viewport(100.0, 40.0),
        UiInput::default(),
        &theme,
    );

    assert_eq!(node_rect(&frame, "first").width(), 50.0);
    assert_eq!(node_rect(&frame, "second").min.x, 50.0);
    assert_eq!(node_rect(&frame, "second").width(), 50.0);
}

#[test]
fn flex_shrink_zero_keeps_child_size_when_space_is_tight() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let fixed = sized_box()
        .id("fixed")
        .width(UiLength::Px(70.0))
        .height(UiLength::Px(10.0))
        .flex_shrink(0.0);
    let flexible = sized_box()
        .id("flexible")
        .width(UiLength::Px(70.0))
        .height(UiLength::Px(10.0));
    let root = row().id("root").children([fixed, flexible]);

    let frame = runtime.frame(
        &root,
        &UiContext::default(),
        viewport(100.0, 40.0),
        UiInput::default(),
        &theme,
    );

    assert_eq!(node_rect(&frame, "fixed").width(), 70.0);
    assert_eq!(node_rect(&frame, "flexible").min.x, 70.0);
    assert_eq!(node_rect(&frame, "flexible").width(), 30.0);
}

#[test]
fn row_layout_distributes_space_between_children() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let first = sized_box()
        .id("first")
        .width(UiLength::Px(20.0))
        .height(UiLength::Px(10.0));
    let second = sized_box()
        .id("second")
        .width(UiLength::Px(20.0))
        .height(UiLength::Px(10.0));
    let third = sized_box()
        .id("third")
        .width(UiLength::Px(20.0))
        .height(UiLength::Px(10.0));
    let root = row()
        .id("root")
        .width(UiLength::Fill)
        .justify_content(JustifyContent::SpaceBetween)
        .children([first, second, third]);

    let frame = runtime.frame(
        &root,
        &UiContext::default(),
        viewport(200.0, 40.0),
        UiInput::default(),
        &theme,
    );

    assert_eq!(node_rect(&frame, "first").min.x, 0.0);
    assert_eq!(node_rect(&frame, "second").min.x, 90.0);
    assert_eq!(node_rect(&frame, "third").min.x, 180.0);
}

#[test]
fn row_layout_includes_child_margins_in_spacing() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let first = sized_box()
        .id("first")
        .width(UiLength::Px(20.0))
        .height(UiLength::Px(10.0))
        .margin(EdgeInsets {
            top: 2.0,
            right: 10.0,
            bottom: 3.0,
            left: 5.0,
        });
    let second = sized_box()
        .id("second")
        .width(UiLength::Px(20.0))
        .height(UiLength::Px(10.0))
        .margin(EdgeInsets {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 7.0,
        });
    let root = row().id("root").gap(4.0).child(first).child(second);

    let frame = runtime.frame(
        &root,
        &UiContext::default(),
        viewport(100.0, 50.0),
        UiInput::default(),
        &theme,
    );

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
    let first = sized_box()
        .id("first")
        .width(UiLength::Px(12.0))
        .height(UiLength::Px(20.0))
        .margin(EdgeInsets {
            top: 0.0,
            right: 0.0,
            bottom: 10.0,
            left: 4.0,
        });
    let second = sized_box()
        .id("second")
        .width(UiLength::Px(12.0))
        .height(UiLength::Px(20.0))
        .margin(EdgeInsets {
            top: 5.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        });
    let root = column().id("root").gap(2.0).child(first).child(second);

    let frame = runtime.frame(
        &root,
        &UiContext::default(),
        viewport(50.0, 100.0),
        UiInput::default(),
        &theme,
    );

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
    let first = sized_box()
        .id("first")
        .width(UiLength::Px(20.0))
        .height(UiLength::Px(10.0))
        .margin(EdgeInsets::symmetric(5.0, 0.0));
    let second = sized_box()
        .id("second")
        .width(UiLength::Px(20.0))
        .height(UiLength::Px(10.0))
        .margin(EdgeInsets {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 10.0,
        });
    let root = row()
        .id("root")
        .width(UiLength::Fill)
        .justify_content(JustifyContent::SpaceBetween)
        .child(first)
        .child(second);

    let frame = runtime.frame(
        &root,
        &UiContext::default(),
        viewport(200.0, 40.0),
        UiInput::default(),
        &theme,
    );

    assert_eq!(node_rect(&frame, "first").min.x, 5.0);
    assert_eq!(node_rect(&frame, "second").min.x, 180.0);
}

#[test]
fn style_resolution_applies_inline_and_state_overrides() {
    let mut runtime = UiRuntime::default();
    let theme = Theme::default();
    let root = container()
        .id("panel")
        .style(
            StylePatch::default()
                .padding(EdgeInsets::all(2.0))
                .background(UiColor::rgba(10, 20, 30, 200))
                .radius(CornerRadius::all(4.0)),
        )
        .hover_style(
            StylePatch::default()
                .background(theme.colors.muted.color)
                .radius(CornerRadius::left(6.0)),
        );

    let frame = runtime.frame(
        &root,
        &UiContext::default(),
        viewport(320.0, 200.0),
        pointer(1.0, 1.0, false),
        &theme,
    );
    let panel = frame.layout.find(&ElementId::from("panel")).unwrap();

    assert_eq!(panel.style.padding, EdgeInsets::all(2.0));
    assert_eq!(panel.style.background, theme.colors.muted.color);
    assert_eq!(panel.style.radius, CornerRadius::left(6.0));
}

#[test]
fn progress_bar_clamps_value_and_generates_fill_command() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let root = progress_bar(2.0, UiColor::rgba(10, 200, 20, 255))
        .id("health")
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(10.0))
        .padding(EdgeInsets::ZERO)
        .radius(CornerRadius::all(3.0));

    let frame = runtime.frame(
        &root,
        &UiContext::default(),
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
fn a_game_type_composes_elements_into_example_hud() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let root = ExamplePrimitiveHud {
        title: "SYSTEM".to_owned(),
        meter_value: 0.42,
        margin: EdgeInsets {
            top: 12.0,
            right: 0.0,
            bottom: 0.0,
            left: 16.0,
        },
    }
    .build();

    let frame = runtime.frame(
        &root,
        &UiContext::default(),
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
        .any(|command| matches!(command, PaintCommand::Text(text) if text.text == "SYSTEM")));
    assert!(frame.paint_commands.iter().any(|command| {
        matches!(
            command,
            PaintCommand::FillRect { rect, color, .. }
                if (rect.width() - 68.04).abs() < 0.01
                    && *color == UiColor::rgba(150, 190, 240, 255)
        )
    }));
}

#[test]
fn paint_commands_include_rounded_background_border_text_clip_and_transform() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let label = text("HP").id("label");
    let root = container()
        .id("panel")
        .width(UiLength::Px(80.0))
        .height(UiLength::Px(40.0))
        .padding(EdgeInsets::all(4.0))
        .background(UiColor::rgba(1, 2, 3, 255))
        .border(Border::solid(UiColor::rgba(9, 8, 7, 255), 2.0))
        .radius(CornerRadius::all(5.0))
        .style(
            StylePatch::default()
                .clip(true)
                .transform(UiTransform::tilt_degrees(4.0, -8.0)),
        )
        .child(label);

    let frame = runtime.frame(
        &root,
        &UiContext::default(),
        viewport(100.0, 60.0),
        UiInput::default(),
        &theme,
    );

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
        .any(|command| matches!(command, PaintCommand::Text(text) if text.text == "HP")));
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
        PaintCommand::Text(PaintText {
            position: rect.min,
            text: "Ammo".to_owned(),
            font: UiFont::Bold,
            font_size: 12.0,
            scale: 1.0,
            color: UiColor::WHITE,
            anchor: Anchor::TopLeft,
            max_width: None,
            wrap: false,
            outline: TextOutline::none(),
        }),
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
        .any(|op| matches!(op, BackendOp::Text(text) if text.text == "Ammo")));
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
fn custom_widget_can_be_built_without_engine_enum_changes() {
    struct BadgeWidget;

    impl UiWidget for BadgeWidget {
        fn content_size(&self, _ui: &UiContext, _style: &Style, _max: UiSize) -> UiSize {
            UiSize::new(24.0, 12.0)
        }

        fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
            commands.push(PaintCommand::PushClip(node.rect));
        }
    }

    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let root = Element::new(BadgeWidget).id("badge");

    let frame = runtime.frame(
        &root,
        &UiContext::default(),
        viewport(100.0, 50.0),
        UiInput::default(),
        &theme,
    );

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
    let fire = button("Fire")
        .id("fire")
        .width(UiLength::Px(80.0))
        .height(UiLength::Px(32.0));
    let root = column().id("hud").padding(EdgeInsets::all(4.0)).child(fire);

    runtime.frame(
        &root,
        &UiContext::default(),
        viewport(320.0, 200.0),
        pointer(10.0, 10.0, true),
        &theme,
    );
    let frame = runtime.frame(
        &root,
        &UiContext::default(),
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
        .any(|op| matches!(op, BackendOp::Text(text) if text.text == "Fire")));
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

#[test]
fn text_and_buttons_paint_the_text_styles_of_their_element() {
    for element in [text("Ready"), button("Ready")] {
        let root = element
            .width(UiLength::Px(100.0))
            .height(UiLength::Px(40.0))
            .padding(EdgeInsets::all(10.0))
            .background(UiColor::TRANSPARENT)
            .border(Border::none())
            .font(UiFont::Medium)
            .font_size(20.0)
            .text_anchor(Anchor::CenterRight)
            .text_wrap(true)
            .text_outline(TextOutline::solid(UiColor::BLACK, 2.0))
            .text_color(UiColor::rgba(1, 2, 3, 200))
            .opacity(0.5);
        let frame = UiRuntime::default().frame(
            &root,
            &UiContext::default(),
            viewport(320.0, 200.0),
            UiInput::default(),
            &Theme::default(),
        );
        assert_eq!(
            frame.paint_commands,
            [PaintCommand::Text(PaintText {
                position: UiPoint::new(90.0, 20.0),
                text: "Ready".to_owned(),
                font: UiFont::Medium,
                font_size: 20.0,
                scale: 1.0,
                color: UiColor::rgba(1, 2, 3, 100),
                anchor: Anchor::CenterRight,
                max_width: Some(80.0),
                wrap: true,
                outline: TextOutline::solid(UiColor::rgba(0, 0, 0, 128), 2.0),
            })]
        );
    }
}
