use super::element::Element;
use super::geometry::{EdgeInsets, UiPoint, UiRect};
use super::layout::LayoutNode;
use super::style::{Border, CornerRadius, UiColor, UiTransform};

/// Space between an element and the middle of its focus ring.
const FOCUS_RING_OFFSET: f32 = 3.0;

/// Backend-neutral paint command.
#[derive(Clone, Debug, PartialEq)]
pub enum PaintCommand {
    Text(super::PaintText),
    /// A text field's text and caret, laid out by the backend.
    TextField(super::TextFieldText),
    /// An indexed mesh with a color per vertex, for continuous gradients.
    ColorMesh {
        points: Vec<UiPoint>,
        colors: Vec<UiColor>,
        indices: Vec<u32>,
    },
    PushClip(UiRect),
    PopClip,
    PushTransform {
        rect: UiRect,
        transform: UiTransform,
    },
    PopTransform,
    FillRect {
        rect: UiRect,
        color: UiColor,
        radius: CornerRadius,
    },
    /// A convex polygon with perimeter-ordered vertices. Fewer than three are ignored.
    FillPolygon {
        points: Vec<UiPoint>,
        color: UiColor,
    },
    /// Joined triangles without antialiasing on internal edges. Invalid indices
    /// or an index count that is not a multiple of three discard the mesh.
    FillTriangleMesh {
        points: Vec<UiPoint>,
        indices: Vec<u32>,
        color: UiColor,
    },
    StrokeRect {
        rect: UiRect,
        border: Border,
        radius: CornerRadius,
    },
    Image {
        rect: UiRect,
        texture: String,
        tint: UiColor,
        radius: CornerRadius,
    },
    Line {
        start: UiPoint,
        end: UiPoint,
        color: UiColor,
        width: f32,
    },
}

impl PaintCommand {
    /// Makes everything the command paints `scale` times as large, and as far
    /// from the origin.
    fn scale_by(&mut self, scale: f32) {
        let move_rect = |rect: &mut UiRect| *rect = rect.scaled(scale);
        let move_points = |points: &mut [UiPoint]| {
            for point in points {
                *point = point.scaled(scale);
            }
        };
        let grow_corners = |radius: &mut CornerRadius| {
            radius.top_left *= scale;
            radius.top_right *= scale;
            radius.bottom_right *= scale;
            radius.bottom_left *= scale;
        };
        match self {
            Self::Text(text) => {
                text.position = text.position.scaled(scale);
                text.font_size *= scale;
                text.max_width = text.max_width.map(|width| width * scale);
                text.outline.width *= scale;
            }
            Self::TextField(field) => {
                move_rect(&mut field.rect);
                field.font_size *= scale;
                field.scroll *= scale;
            }
            Self::ColorMesh { points, .. }
            | Self::FillPolygon { points, .. }
            | Self::FillTriangleMesh { points, .. } => move_points(points),
            Self::PushClip(rect) => move_rect(rect),
            Self::PopClip | Self::PopTransform => {}
            Self::PushTransform { rect, transform } => {
                move_rect(rect);
                transform.perspective *= scale;
            }
            Self::FillRect { rect, radius, .. } | Self::Image { rect, radius, .. } => {
                move_rect(rect);
                grow_corners(radius);
            }
            Self::StrokeRect {
                rect,
                border,
                radius,
            } => {
                move_rect(rect);
                border.width *= scale;
                grow_corners(radius);
            }
            Self::Line {
                start, end, width, ..
            } => {
                *start = start.scaled(scale);
                *end = end.scaled(scale);
                *width *= scale;
            }
        }
    }
}

/// What `root` paints where `layout`, the layout of the same tree, places it.
/// The commands are in points of the view, whatever the scale of the HUD.
pub fn collect_paint_commands(root: &Element, layout: &LayoutNode) -> Vec<PaintCommand> {
    // About one command for each element, so that the list seldom has to grow.
    let mut commands = Vec::with_capacity(layout.count());
    let mut overlays = Overlays::default();
    collect_scaled(root, layout, 1.0, &mut commands, &mut overlays);
    // A dialog can hold another, which lies in front of it.
    while let Some((dialog, node)) = overlays.take_lowest_dialog() {
        collect_scaled(dialog, node, 1.0, &mut commands, &mut overlays);
    }
    for (tooltip, node) in std::mem::take(&mut overlays.tooltips) {
        collect_scaled(tooltip, node, 1.0, &mut commands, &mut overlays);
    }
    commands
}

/// What was met on the way through a tree and is painted over all of it.
#[derive(Default)]
struct Overlays<'a> {
    dialogs: Vec<(&'a Element, &'a LayoutNode)>,
    tooltips: Vec<(&'a Element, &'a LayoutNode)>,
}

impl<'a> Overlays<'a> {
    fn take_lowest_dialog(&mut self) -> Option<(&'a Element, &'a LayoutNode)> {
        let place = |node: &LayoutNode| node.dialog.as_ref().map(|dialog| dialog.place);
        let dialogs = self.dialogs.iter().enumerate();
        let (lowest, _) = dialogs.min_by_key(|(_, (_, node))| place(node))?;
        Some(self.dialogs.remove(lowest))
    }
}

/// What `element` paints in the units of the HUD around it, one of which takes
/// `scale` points.
fn collect_scaled<'a>(
    element: &'a Element,
    node: &'a LayoutNode,
    scale: f32,
    commands: &mut Vec<PaintCommand>,
    overlays: &mut Overlays<'a>,
) {
    let start = commands.len();
    collect_element_paint(element, node, commands, overlays);
    if node.scale != scale {
        for command in &mut commands[start..] {
            command.scale_by(node.scale / scale);
        }
    }
}

fn collect_element_paint<'a>(
    element: &'a Element,
    node: &'a LayoutNode,
    commands: &mut Vec<PaintCommand>,
    overlays: &mut Overlays<'a>,
) {
    overlays
        .dialogs
        .extend(element.dialogs.iter().zip(&node.dialogs));
    let tooltip = element.tooltip.as_deref().zip(node.tooltip.as_deref());
    overlays.tooltips.extend(tooltip);
    if let Some(dialog) = &node.dialog {
        commands.push(PaintCommand::FillRect {
            rect: dialog.view,
            color: dialog.dim,
            radius: CornerRadius::none(),
        });
    }
    let transformed = !node.style.transform.is_identity();
    if transformed {
        commands.push(PaintCommand::PushTransform {
            rect: node.rect,
            transform: node.style.transform,
        });
    }

    let rect = element.widget.box_rect(node);
    let background = node.style.background.with_alpha(node.style.opacity);
    if background.is_visible() {
        commands.push(PaintCommand::FillRect {
            rect,
            color: background,
            radius: node.style.radius,
        });
    }
    let mut border = node.style.border;
    border.color = border.color.with_alpha(node.style.opacity);
    if border.is_visible() {
        commands.push(PaintCommand::StrokeRect {
            rect,
            border,
            radius: node.style.radius,
        });
    }

    if node.style.clip {
        commands.push(PaintCommand::PushClip(node.content_rect));
    }

    element.widget.paint(node, commands);

    for (child, child_node) in element.children.iter().zip(&node.children) {
        collect_scaled(child, child_node, node.scale, commands, overlays);
    }

    if node.style.clip {
        commands.push(PaintCommand::PopClip);
    }
    if let Some(scroll) = &node.scroll {
        commands.extend(scroll.bar_paint(&node.style));
    }
    if let Some(ring) = node.focus_ring {
        commands.push(focus_ring(node, ring));
    }
    if transformed {
        commands.push(PaintCommand::PopTransform);
    }
}

/// The default mark of keyboard focus: an outline just outside the element,
/// over its children.
fn focus_ring(node: &LayoutNode, ring: Border) -> PaintCommand {
    let corner = |radius: f32| radius + FOCUS_RING_OFFSET;
    let radius = node.style.radius;
    PaintCommand::StrokeRect {
        rect: node.rect.inset(EdgeInsets::all(-FOCUS_RING_OFFSET)),
        border: Border::solid(ring.color.with_alpha(node.style.opacity), ring.width),
        radius: CornerRadius {
            top_left: corner(radius.top_left),
            top_right: corner(radius.top_right),
            bottom_right: corner(radius.bottom_right),
            bottom_left: corner(radius.bottom_left),
        },
    }
}
