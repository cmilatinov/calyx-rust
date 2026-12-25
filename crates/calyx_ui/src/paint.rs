use super::element::Element;
use super::geometry::{EdgeInsets, UiPoint, UiRect};
use super::layout::LayoutNode;
use super::runtime::motions::{Around, Layer, Look, Motions, Slide};
use super::style::{Border, CornerRadius, UiColor, UiTransform};

/// Space between an element and the middle of its focus ring.
const FOCUS_RING_OFFSET: f32 = 3.0;

/// Backend-neutral paint command. It holds only data, as the runtime keeps those
/// of elements that leave, whose code may be in a project assembly that unloads.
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
    /// from the origin, and then moves it by `offset`.
    fn place(&mut self, scale: f32, offset: UiPoint) {
        let move_point = |point: &mut UiPoint| {
            *point = UiPoint::new(point.x * scale + offset.x, point.y * scale + offset.y);
        };
        let move_rect = |rect: &mut UiRect| {
            move_point(&mut rect.min);
            move_point(&mut rect.max);
        };
        let move_points = |points: &mut [UiPoint]| points.iter_mut().for_each(move_point);
        let grow_corners = |radius: &mut CornerRadius| {
            radius.top_left *= scale;
            radius.top_right *= scale;
            radius.bottom_right *= scale;
            radius.bottom_left *= scale;
        };
        match self {
            Self::Text(text) => {
                move_point(&mut text.position);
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
                move_point(start);
                move_point(end);
                *width *= scale;
            }
        }
    }

    /// Multiplies the opacity of everything the command paints.
    fn fade(&mut self, opacity: f32) {
        let fade = |color: &mut UiColor| *color = color.with_alpha(opacity);
        match self {
            Self::Text(text) => {
                fade(&mut text.color);
                fade(&mut text.outline.color);
            }
            Self::TextField(field) => {
                fade(&mut field.color);
                fade(&mut field.selection_color);
                fade(&mut field.caret_color);
            }
            Self::ColorMesh { colors, .. } => colors.iter_mut().for_each(fade),
            Self::PushClip(_) | Self::PopClip | Self::PushTransform { .. } | Self::PopTransform => {
            }
            Self::FillRect { color, .. }
            | Self::FillPolygon { color, .. }
            | Self::FillTriangleMesh { color, .. }
            | Self::Line { color, .. } => fade(color),
            Self::StrokeRect { border, .. } => fade(&mut border.color),
            Self::Image { tint, .. } => fade(tint),
        }
    }
}

/// What `root` paints where `layout`, the layout of the same tree, places it.
/// The commands are in points of the view, whatever the scale of the HUD.
pub fn collect_paint_commands(root: &Element, layout: &LayoutNode) -> Vec<PaintCommand> {
    PaintWalk::new(layout, None).paint(root, layout)
}

/// The same with the elements of `root` where `motions` has them, and those
/// that still leave.
pub(super) fn collect_animated(
    root: &Element,
    layout: &LayoutNode,
    motions: &mut Motions,
) -> Vec<PaintCommand> {
    PaintWalk::new(layout, Some(motions)).paint(root, layout)
}

/// One walk through a tree that collects what it paints.
struct PaintWalk<'a, 'm> {
    commands: Vec<PaintCommand>,
    /// The dialogs, popovers and tooltips met on the way, which are painted over
    /// the tree.
    dialogs: Vec<(&'a Element, &'a LayoutNode)>,
    tooltips: Vec<(&'a Element, &'a LayoutNode)>,
    motions: Option<&'m mut Motions>,
}

impl<'a, 'm> PaintWalk<'a, 'm> {
    fn new(layout: &LayoutNode, motions: Option<&'m mut Motions>) -> Self {
        Self {
            // About one command for each element, so that the list seldom has to grow.
            commands: Vec::with_capacity(layout.count()),
            dialogs: Vec::new(),
            tooltips: Vec::new(),
            motions,
        }
    }

    fn paint(mut self, root: &'a Element, layout: &'a LayoutNode) -> Vec<PaintCommand> {
        let around = &Around::default();
        self.scaled(root, layout, 1.0, around, None);
        self.leaving(1.0, around, |layer| *layer == Layer::Element(None));
        // A dialog can hold another, which lies in front of it.
        let mut place = 0;
        while let Some((dialog, node, at)) = self.take_lowest_dialog() {
            self.leaving(
                1.0,
                around,
                |layer| matches!(layer, Layer::Dialog(left) if (place..=at).contains(left)),
            );
            place = place.max(at + 1);
            self.scaled(dialog, node, 1.0, around, Some(&Layer::Dialog(at)));
        }
        self.leaving(
            1.0,
            around,
            |layer| matches!(layer, Layer::Dialog(left) if *left >= place),
        );
        self.leaving(1.0, around, |layer| *layer == Layer::Tooltip);
        for (tooltip, node) in std::mem::take(&mut self.tooltips) {
            self.scaled(tooltip, node, 1.0, around, Some(&Layer::Tooltip));
        }
        self.commands
    }

    fn take_lowest_dialog(&mut self) -> Option<(&'a Element, &'a LayoutNode, usize)> {
        let place = |node: &LayoutNode| node.dialog.as_ref().map_or(0, |dialog| dialog.place);
        let dialogs = self.dialogs.iter().enumerate();
        let (lowest, _) = dialogs.min_by_key(|(_, (_, node))| place(node))?;
        let (dialog, node) = self.dialogs.remove(lowest);
        Some((dialog, node, place(node)))
    }

    /// Paints `element` in the units of the HUD around it, one of which takes
    /// `scale` points. `layer` is where a dialog or a tooltip lies.
    fn scaled(
        &mut self,
        element: &'a Element,
        node: &'a LayoutNode,
        scale: f32,
        around: &Around<'a>,
        layer: Option<&Layer>,
    ) {
        let start = self.commands.len();
        self.element(element, node, around, layer);
        self.rescale(start, node.scale, scale);
    }

    /// Turns the commands from `start` on from units of `from` points into units
    /// of `to` points.
    fn rescale(&mut self, start: usize, from: f32, to: f32) {
        if from != to {
            for command in &mut self.commands[start..] {
                command.place(from / to, UiPoint::ZERO);
            }
        }
    }

    fn element(
        &mut self,
        element: &'a Element,
        node: &'a LayoutNode,
        around: &Around<'a>,
        layer: Option<&Layer>,
    ) {
        self.dialogs.extend(element.shown_dialogs(node));
        let tooltip = element.tooltip.as_deref().zip(node.tooltip.as_deref());
        self.tooltips.extend(tooltip);

        let mut look = Look::REST;
        let mut slide = None;
        let animated = element.motion.as_deref().zip(element.id.as_ref());
        if let Some((motions, (motion, id))) = self.motions.as_deref_mut().zip(animated) {
            (look, slide) = motions.advance(id, motion, node, around, layer);
        }
        if let Some(dialog) = &node.dialog {
            self.dim(dialog.view, dialog.dim, look);
        }
        let start = self.commands.len();
        self.at_rest(element, node, around, slide);
        if let Some((motions, (motion, id))) = self.motions.as_deref_mut().zip(animated) {
            if motion.leave.is_some() {
                let dim = node.dialog.as_ref().map(|dialog| dialog.dim);
                motions.keep_picture(id, &self.commands[start..], dim);
            }
            self.show(start, node.rect, look);
        }
    }

    fn dim(&mut self, view: UiRect, color: UiColor, look: Look) {
        // A popover leaves the view as it is.
        if !color.is_visible() {
            return;
        }
        self.commands.push(PaintCommand::FillRect {
            rect: view,
            color: color.with_alpha(look.dim),
            radius: CornerRadius::none(),
        });
    }

    /// Gives what an element at `rect` painted from `start` on the `look` it has
    /// on screen.
    fn show(&mut self, start: usize, rect: UiRect, look: Look) {
        if look == Look::REST {
            return;
        }
        if look.scale != 1.0 {
            let transform = UiTransform {
                scale: look.scale,
                ..Default::default()
            };
            let push = PaintCommand::PushTransform { rect, transform };
            self.commands.insert(start, push);
            self.commands.push(PaintCommand::PopTransform);
        }
        for command in &mut self.commands[start..] {
            command.place(1.0, look.offset);
            command.fade(look.opacity);
        }
    }

    /// Paints the elements that leave in a layer `is_in` picks, in units of
    /// `scale` points.
    fn leaving(&mut self, scale: f32, around: &Around, is_in: impl Fn(&Layer) -> bool) {
        let Some(motions) = self.motions.take_if(|motions| motions.any_leaving()) else {
            return;
        };
        for element in motions.leaving(around, is_in) {
            if let Some((view, color)) = element.dim {
                self.dim(view, color, element.look);
            }
            let start = self.commands.len();
            self.commands.extend_from_slice(element.picture);
            self.show(start, element.rect, element.look);
            self.rescale(start, element.scale, scale);
        }
        self.motions = Some(motions);
    }

    /// Paints `element` at its place in the layout.
    fn at_rest(
        &mut self,
        element: &'a Element,
        node: &'a LayoutNode,
        around: &Around<'a>,
        slide: Option<Slide>,
    ) {
        let commands = &mut self.commands;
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

        let any_leaving = self.motions.as_ref().is_some_and(|it| it.any_leaving());
        if any_leaving || !element.children.is_empty() {
            let inside = &around.inside(element, node, slide);
            for (child, child_node) in element.children.iter().zip(&node.children) {
                self.scaled(child, child_node, node.scale, inside, None);
            }
            if let Some(id) = element.id.as_ref().filter(|_| any_leaving) {
                self.leaving(
                    node.scale,
                    inside,
                    |layer| matches!(layer, Layer::Element(Some(parent)) if parent == id),
                );
            }
        }

        let commands = &mut self.commands;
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
