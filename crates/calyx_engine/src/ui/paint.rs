use super::element::Element;
use super::geometry::{EdgeInsets, UiPoint, UiRect};
use super::layout::LayoutNode;
use super::style::{Border, CornerRadius, UiColor, UiTransform};

pub(super) const FOCUS_COLOR: UiColor = UiColor::rgba(255, 255, 255, 220);
const FOCUS_RING_WIDTH: f32 = 2.0;
/// Space between an element and the middle of its focus ring.
const FOCUS_RING_OFFSET: f32 = 3.0;

/// Backend-neutral paint command.
#[derive(Clone, Debug, PartialEq)]
pub enum PaintCommand {
    Label(super::TextLabel),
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
    Text {
        rect: UiRect,
        text: String,
        color: UiColor,
        font_size: f32,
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

/// What `root` paints where `layout`, the layout of the same tree, places it.
pub fn collect_paint_commands(root: &Element, layout: &LayoutNode) -> Vec<PaintCommand> {
    let mut commands = Vec::new();
    collect_element_paint(root, layout, &mut commands);
    commands
}

fn collect_element_paint(element: &Element, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
    let transformed = !node.style.transform.is_identity();
    if transformed {
        commands.push(PaintCommand::PushTransform {
            rect: node.rect,
            transform: node.style.transform,
        });
    }

    let background = node.style.background.with_alpha(node.style.opacity);
    if background.is_visible() {
        commands.push(PaintCommand::FillRect {
            rect: node.rect,
            color: background,
            radius: node.style.radius,
        });
    }
    let border = element.widget.border(node);
    if border.is_visible() {
        commands.push(PaintCommand::StrokeRect {
            rect: node.rect,
            border,
            radius: node.style.radius,
        });
    }

    if node.style.clip {
        commands.push(PaintCommand::PushClip(node.content_rect));
    }

    element.widget.paint(node, commands);

    for (child, child_node) in element.children.iter().zip(&node.children) {
        collect_element_paint(child, child_node, commands);
    }

    if node.style.clip {
        commands.push(PaintCommand::PopClip);
    }
    if let Some(scroll) = &node.scroll {
        commands.extend(scroll.bar_paint(node.style.opacity));
    }
    // A text field marks its focus with its own border.
    if node.focus_ring && element.widget.text_field().is_none() {
        commands.push(focus_ring(node));
    }
    if transformed {
        commands.push(PaintCommand::PopTransform);
    }
}

/// The default mark of keyboard focus: an outline just outside the element,
/// over its children.
fn focus_ring(node: &LayoutNode) -> PaintCommand {
    let corner = |radius: f32| radius + FOCUS_RING_OFFSET;
    let radius = node.style.radius;
    PaintCommand::StrokeRect {
        rect: node.rect.inset(EdgeInsets::all(-FOCUS_RING_OFFSET)),
        border: Border::solid(FOCUS_COLOR.with_alpha(node.style.opacity), FOCUS_RING_WIDTH),
        radius: CornerRadius {
            top_left: corner(radius.top_left),
            top_right: corner(radius.top_right),
            bottom_right: corner(radius.bottom_right),
            bottom_left: corner(radius.bottom_left),
        },
    }
}
