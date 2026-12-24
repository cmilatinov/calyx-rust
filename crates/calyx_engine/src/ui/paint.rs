use super::context::UiContext;
use super::element::Element;
use super::geometry::{EdgeInsets, UiPoint, UiRect};
use super::layout::{intersect_rects, LayoutNode};
use super::style::{Border, CornerRadius, UiColor, UiTransform};

/// Space between an element and its focus ring, in units of the HUD.
const FOCUS_RING_GAP: f32 = 2.0;
/// How far, in points, an element may stick out of what clips it and still count
/// as whole, which leaves rounding out.
const CUT_EPSILON: f32 = 0.5;

/// The default mark of keyboard focus, in points of the view. Its measures are
/// whole pixels, so that it moves with its element when a backend rounds both to
/// pixels, and lies as far from it on every side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FocusRing {
    pub border: Border,
    /// Between the element and the ring.
    pub gap: f32,
}

impl FocusRing {
    /// The ring of the theme of `ui`.
    pub(super) fn new(ui: &UiContext) -> Self {
        let theme = ui.theme();
        Self {
            border: Border::solid(theme.colors.ring, ui.whole_pixels(theme.borders.thick)),
            gap: ui.whole_pixels(FOCUS_RING_GAP),
        }
    }
}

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
    /// A border along the inside of `rect`.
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
/// The commands are in points of the view, whatever the scale of the HUD. The
/// ring of keyboard focus stays inside `viewport`, the view.
pub fn collect_paint_commands(
    root: &Element,
    layout: &LayoutNode,
    viewport: UiRect,
) -> Vec<PaintCommand> {
    // About one command for each element, so that the list seldom has to grow.
    let mut commands = Vec::with_capacity(layout.count());
    let mut overlays = Overlays {
        viewport,
        clip: None,
        transforms: Vec::new(),
        focus_ring: Vec::new(),
        dialogs: Vec::new(),
        tooltips: Vec::new(),
    };
    collect_scaled(root, layout, 1.0, &mut commands, &mut overlays);
    commands.append(&mut overlays.focus_ring);
    // A dialog can hold another, which lies in front of it.
    while let Some((dialog, node)) = overlays.take_lowest_dialog() {
        collect_scaled(dialog, node, 1.0, &mut commands, &mut overlays);
        commands.append(&mut overlays.focus_ring);
    }
    for (tooltip, node) in std::mem::take(&mut overlays.tooltips) {
        collect_scaled(tooltip, node, 1.0, &mut commands, &mut overlays);
    }
    commands
}

/// What was met on the way through a tree and is painted over all of it. Its
/// rectangles are in points of the view.
struct Overlays<'a> {
    viewport: UiRect,
    /// What the parents of the element at hand let show.
    clip: Option<UiRect>,
    /// The `PushTransform` commands around the element at hand.
    transforms: Vec<PaintCommand>,
    /// What paints the focus ring in the tree at hand, if one is there. Nothing
    /// beside or after the focused element then covers the ring.
    focus_ring: Vec<PaintCommand>,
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
        let push = PaintCommand::PushTransform {
            rect: node.rect,
            transform: node.style.transform,
        };
        let mut in_view = push.clone();
        in_view.scale_by(node.scale);
        overlays.transforms.push(in_view);
        commands.push(push);
    }
    if let Some(ring) = node.focus_ring {
        overlays.focus_ring = focus_ring(node, ring, overlays);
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
    let border = border.is_visible().then_some(PaintCommand::StrokeRect {
        rect,
        border,
        radius: node.style.radius,
    });
    let clip_around = overlays.clip;
    if node.style.clip {
        commands.push(PaintCommand::PushClip(node.content_rect));
        let clip = node.in_view(node.content_rect);
        overlays.clip = Some(clip_around.map_or(clip, |around| {
            intersect_rects(around, clip).unwrap_or(UiRect::ZERO)
        }));
    } else {
        commands.extend(border.clone());
    }

    element.widget.paint(node, commands);

    for (child, child_node) in element.children.iter().zip(&node.children) {
        collect_scaled(child, child_node, node.scale, commands, overlays);
    }

    if node.style.clip {
        commands.push(PaintCommand::PopClip);
        overlays.clip = clip_around;
        // Over the content, which can reach the edge and never sticks out.
        commands.extend(border);
    }
    if let Some(scroll) = &node.scroll {
        commands.extend(scroll.bar_paint(&node.style));
    }
    if transformed {
        commands.push(PaintCommand::PopTransform);
        overlays.transforms.pop();
    }
}

/// What paints `ring`: an outline just outside the element, moved in where the view ends. What clips the element cuts the ring
/// only on the sides where it cuts the element too.
fn focus_ring(node: &LayoutNode, ring: FocusRing, around: &Overlays) -> Vec<PaintCommand> {
    let element = node.in_view(node.rect);
    let FocusRing { border, gap } = ring;
    let distance = gap + border.width;
    let outline = element.inset(EdgeInsets::all(-distance));
    let Some(rect) = intersect_rects(outline, around.viewport) else {
        return Vec::new();
    };
    let mut clip = rect;
    if let Some(shown) = around.clip {
        if intersect_rects(shown, element).is_none() {
            return Vec::new();
        }
        if element.min.x < shown.min.x - CUT_EPSILON {
            clip.min.x = shown.min.x;
        }
        if element.min.y < shown.min.y - CUT_EPSILON {
            clip.min.y = shown.min.y;
        }
        if element.max.x > shown.max.x + CUT_EPSILON {
            clip.max.x = shown.max.x;
        }
        if element.max.y > shown.max.y + CUT_EPSILON {
            clip.max.y = shown.max.y;
        }
    }
    let corner = |radius: f32| radius * node.scale + distance;
    let radius = node.style.radius;
    let stroke = PaintCommand::StrokeRect {
        rect,
        border: Border::solid(border.color.with_alpha(node.style.opacity), border.width),
        radius: CornerRadius {
            top_left: corner(radius.top_left),
            top_right: corner(radius.top_right),
            bottom_right: corner(radius.bottom_right),
            bottom_left: corner(radius.bottom_left),
        },
    };
    let mut commands = around.transforms.clone();
    commands.extend([PaintCommand::PushClip(clip), stroke, PaintCommand::PopClip]);
    commands.extend(around.transforms.iter().map(|_| PaintCommand::PopTransform));
    commands
}

#[cfg(test)]
mod tests;
