use super::context::UiContext;
use super::element::Element;
use super::geometry::{EdgeInsets, UiPoint, UiRect};
use super::layout::{intersect_rects, LayoutNode};
use super::runtime::motions::{Around, Layer, Look, Motions, Slide};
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

/// Backend-neutral paint command. It holds only data, as the runtime keeps those
/// of elements that leave, whose code may be in a project assembly that a reload replaces.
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
    /// One smooth line through all the points, such as an arc. `closed` joins
    /// its ends. Fewer than two points are ignored.
    Polyline {
        points: Vec<UiPoint>,
        closed: bool,
        color: UiColor,
        width: f32,
    },
}

impl PaintCommand {
    /// Makes everything the command paints `scale` times as large, and as far
    /// from the origin, and then moves it by `offset`.
    pub(super) fn place(&mut self, scale: f32, offset: UiPoint) {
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
            Self::Polyline { points, width, .. } => {
                move_points(points);
                *width *= scale;
            }
        }
    }

    /// Multiplies the opacity of everything the command paints.
    pub(super) fn fade(&mut self, opacity: f32) {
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
            | Self::Line { color, .. }
            | Self::Polyline { color, .. } => fade(color),
            Self::StrokeRect { border, .. } => fade(&mut border.color),
            Self::Image { tint, .. } => fade(tint),
        }
    }
}

/// Two lines between the `points`, which are in sides of `rect`.
pub(super) fn lines_in(
    rect: UiRect,
    points: [(f32, f32); 3],
    color: UiColor,
    width: f32,
) -> [PaintCommand; 2] {
    let [start, middle, end] = points.map(|(x, y)| {
        UiPoint::new(
            rect.min.x + x * rect.width(),
            rect.min.y + y * rect.height(),
        )
    });
    [(start, middle), (middle, end)].map(|(start, end)| PaintCommand::Line {
        start,
        end,
        color,
        width,
    })
}

/// What `root` paints where `layout`, the layout of the same tree, places it.
/// The commands are in points of the view, whatever the scale of the HUD. The
/// ring of keyboard focus stays inside `viewport`, the view.
pub fn collect_paint_commands(
    root: &Element,
    layout: &LayoutNode,
    viewport: UiRect,
) -> Vec<PaintCommand> {
    PaintWalk::new(layout, viewport, None).paint(root, layout).0
}

/// The same with the elements of `root` where `motions` has them, and those
/// that still leave. Also returns the index of the first command that belongs to a
/// dialog, a popover or a tooltip, which lie over the rest.
pub(super) fn collect_animated(
    root: &Element,
    layout: &LayoutNode,
    viewport: UiRect,
    motions: &mut Motions,
) -> (Vec<PaintCommand>, usize) {
    PaintWalk::new(layout, viewport, Some(motions)).paint(root, layout)
}

/// How what is around an element changes its place on screen. The rectangles are
/// in points, where the element would see them if nothing had scaled or moved it.
#[derive(Clone, Copy)]
struct Place {
    viewport: UiRect,
    /// What the parents let show.
    clip: Option<UiRect>,
    /// How far animations have moved the element.
    offset: UiPoint,
    opacity: f32,
}

/// What `element` paints at its place `node`, in points of the view, without what sticks
/// out of it and its dialogs and tooltips.
pub(super) fn collect_picture(element: &Element, node: &LayoutNode) -> Vec<PaintCommand> {
    let rect = node.in_view(node.rect);
    let mut walk = PaintWalk::new(node, rect, None);
    walk.commands.push(PaintCommand::PushClip(rect));
    walk.scaled(element, node, 1.0, &Around::default(), None);
    walk.commands.push(PaintCommand::PopClip);
    walk.commands
}

/// One walk through a tree that collects what it paints.
struct PaintWalk<'a, 'm> {
    commands: Vec<PaintCommand>,
    /// Where the element at hand is on screen.
    place: Place,
    /// The `PushTransform` and `PushClip` commands that put a focus ring at that
    /// place.
    pushes: Vec<PaintCommand>,
    /// What paints the focus ring in the tree at hand, if one is there, in points
    /// of the view. Nothing beside or after the focused element then covers it.
    focus_ring: Vec<PaintCommand>,
    /// The dialogs, popovers and tooltips met on the way, which are painted over
    /// the tree.
    dialogs: Vec<(&'a Element, &'a LayoutNode)>,
    tooltips: Vec<(&'a Element, &'a LayoutNode)>,
    motions: Option<&'m mut Motions>,
}

impl<'a, 'm> PaintWalk<'a, 'm> {
    fn new(layout: &LayoutNode, viewport: UiRect, motions: Option<&'m mut Motions>) -> Self {
        Self {
            // About one command for each element, so that the list seldom has to grow.
            commands: Vec::with_capacity(layout.count()),
            place: Place {
                viewport,
                clip: None,
                offset: UiPoint::ZERO,
                opacity: 1.0,
            },
            pushes: Vec::new(),
            focus_ring: Vec::new(),
            dialogs: Vec::new(),
            tooltips: Vec::new(),
            motions,
        }
    }

    fn paint(mut self, root: &'a Element, layout: &'a LayoutNode) -> (Vec<PaintCommand>, usize) {
        let around = &Around::default();
        self.scaled(root, layout, 1.0, around, None);
        self.leaving(1.0, around, |layer| *layer == Layer::Element(None));
        self.commands.append(&mut self.focus_ring);
        let floating = self.commands.len();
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
            self.commands.append(&mut self.focus_ring);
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
        (self.commands, floating)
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
        let (place, pushes) = (self.place, self.pushes.len());
        if look != Look::REST {
            self.enter_look(node, look);
        }
        self.at_rest(element, node, around, slide);
        self.place = place;
        self.pushes.truncate(pushes);
        if let Some((motions, (motion, id))) = self.motions.as_deref_mut().zip(animated) {
            if motion.leave.is_some() {
                let dim = node.dialog.as_ref().map(|dialog| dialog.dim);
                motions.keep_picture(id, &self.commands[start..], dim);
            }
            show(&mut self.commands, start, node.rect, look);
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

    /// Notes that what comes next is inside `node`, which an animation gives `look`.
    fn enter_look(&mut self, node: &LayoutNode, look: Look) {
        // The clip stays where it is while the element moves.
        self.push_clip();
        let transform = UiTransform {
            scale: look.scale,
            ..Default::default()
        };
        self.enter(node, transform, look.offset);
        self.place.opacity *= look.opacity;
    }

    /// Notes that what comes next is inside `node`, with `transform` around its
    /// middle and then moved by `offset`, in its units.
    fn enter(&mut self, node: &LayoutNode, transform: UiTransform, offset: UiPoint) {
        let offset = offset.scaled(node.scale);
        let middle = node.in_view(node.rect).center();
        let scale = transform.scale;
        let turned = [transform.rotate_x, transform.rotate_y, transform.rotate_z] != [0.0; 3];
        if turned || scale <= 0.0 {
            // No upright rectangle inside is the clip or the view, so they stay
            // around it.
            let Place { viewport, clip, .. } = self.place;
            let shown = clip.map_or(Some(viewport), |clip| intersect_rects(clip, viewport));
            self.place.clip = Some(shown.unwrap_or(UiRect::ZERO));
            self.push_clip();
            self.place.viewport = UiRect {
                min: UiPoint::new(f32::NEG_INFINITY, f32::NEG_INFINITY),
                max: UiPoint::new(f32::INFINITY, f32::INFINITY),
            };
        } else {
            let point_inside = |point: UiPoint| {
                UiPoint::new(
                    middle.x + (point.x - offset.x - middle.x) / scale,
                    middle.y + (point.y - offset.y - middle.y) / scale,
                )
            };
            let rect_inside = |rect: UiRect| UiRect {
                min: point_inside(rect.min),
                max: point_inside(rect.max),
            };
            self.place.clip = self.place.clip.map(rect_inside);
            self.place.viewport = rect_inside(self.place.viewport);
        }
        self.place.offset.x += offset.x;
        self.place.offset.y += offset.y;
        if !transform.is_identity() {
            let rect = node.rect;
            let mut push = PaintCommand::PushTransform { rect, transform };
            push.place(node.scale, self.place.offset);
            self.pushes.push(push);
        }
    }

    /// Turns the clip at hand into a command around what comes next.
    fn push_clip(&mut self) {
        if let Some(clip) = self.place.clip.take() {
            let mut push = PaintCommand::PushClip(clip);
            push.place(1.0, self.place.offset);
            self.pushes.push(push);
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
            show(&mut self.commands, start, element.rect, element.look);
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
        let transformed = !node.style.transform.is_identity();
        if transformed {
            let transform = node.style.transform;
            self.enter(node, transform, UiPoint::ZERO);
            let rect = node.rect;
            self.commands
                .push(PaintCommand::PushTransform { rect, transform });
        }
        if let Some(ring) = node.focus_ring {
            self.focus_ring = focus_ring(node, ring, self);
        }
        let commands = &mut self.commands;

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
        if node.style.clip {
            commands.push(PaintCommand::PushClip(node.content_rect));
            let clip = node.in_view(node.content_rect);
            self.place.clip = Some(self.place.clip.map_or(clip, |around| {
                intersect_rects(around, clip).unwrap_or(UiRect::ZERO)
            }));
        } else {
            commands.extend(border.clone());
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
            // Over the content, which can reach the edge and never sticks out.
            commands.extend(border);
        }
        if let Some(scroll) = &node.scroll {
            commands.extend(scroll.bar_paint(&node.style));
        }
        if transformed {
            commands.push(PaintCommand::PopTransform);
        }
    }
}

/// Gives what an element at `rect` painted from `start` on the `look` it has on
/// screen.
fn show(commands: &mut Vec<PaintCommand>, start: usize, rect: UiRect, look: Look) {
    if look == Look::REST || start == commands.len() {
        return;
    }
    if look.scale != 1.0 {
        let transform = UiTransform {
            scale: look.scale,
            ..Default::default()
        };
        let push = PaintCommand::PushTransform { rect, transform };
        commands.insert(start, push);
        commands.push(PaintCommand::PopTransform);
    }
    for command in &mut commands[start..] {
        command.place(1.0, look.offset);
        command.fade(look.opacity);
    }
}

/// What paints `ring`: an outline just outside the element, moved in where the view
/// ends. What clips the element cuts the ring only on the sides where it cuts the
/// element too.
fn focus_ring(node: &LayoutNode, ring: FocusRing, walk: &PaintWalk) -> Vec<PaintCommand> {
    let place = walk.place;
    let element = node.in_view(node.rect);
    let FocusRing { border, gap } = ring;
    let distance = gap + border.width;
    let outline = element.inset(EdgeInsets::all(-distance));
    let Some(rect) = intersect_rects(outline, place.viewport) else {
        return Vec::new();
    };
    let mut clip = rect;
    if let Some(shown) = place.clip {
        let seen = intersect_rects(shown, element);
        // One that only touches the edge shows nothing.
        if !seen.is_some_and(|seen| seen.width() > 0.0 && seen.height() > 0.0) {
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
    // A square corner stays square.
    let corner = |radius: f32| {
        if radius > 0.0 {
            radius * node.scale + distance
        } else {
            0.0
        }
    };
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
    let mut ring = [PaintCommand::PushClip(clip), stroke, PaintCommand::PopClip];
    for command in &mut ring {
        command.place(1.0, place.offset);
        command.fade(place.opacity);
    }
    let pops = walk.pushes.iter().rev().map(|push| match push {
        PaintCommand::PushClip(_) => PaintCommand::PopClip,
        _ => PaintCommand::PopTransform,
    });
    let pushes = walk.pushes.iter().cloned();
    pushes.chain(ring).chain(pops).collect()
}

#[cfg(test)]
mod tests;
