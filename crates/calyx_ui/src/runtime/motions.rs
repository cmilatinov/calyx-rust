//! The elements that enter, leave and slide, and the pictures of those leaving.
//!
//! All of it happens while painting. The layout and the input know only where
//! elements end up.

use std::collections::HashMap;

use super::UiRuntime;
use crate::element::Element;
use crate::geometry::{UiPoint, UiRect};
use crate::layout::LayoutNode;
use crate::motion::{ElementMotion, Motion};
use crate::paint::{collect_animated, PaintCommand};
use crate::style::{lerp_f32, lerp_point, UiColor};
use crate::transition::Transition;
use crate::widgets::ElementId;

/// How far an element may miss its last place and still count as there, which
/// leaves rounding out.
const MOVE_EPSILON: f32 = 0.01;

/// How an element is painted compared to its place in the layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    pub(crate) opacity: f32,
    pub(crate) scale: f32,
    pub(crate) offset: UiPoint,
    /// How much of the element's dialog dim shows, which follows the time and
    /// not the opacity.
    pub(crate) dim: f32,
}

impl Look {
    pub(crate) const REST: Self = Self {
        opacity: 1.0,
        scale: 1.0,
        offset: UiPoint::ZERO,
        dim: 1.0,
    };

    fn outside(motion: &Motion) -> Self {
        Self {
            opacity: motion.opacity,
            scale: motion.scale,
            offset: motion.offset,
            dim: 0.0,
        }
    }

    fn lerp(from: Self, to: Self, amount: f32) -> Self {
        Self {
            opacity: lerp_f32(from.opacity, to.opacity, amount),
            scale: lerp_f32(from.scale, to.scale, amount),
            offset: lerp_point(from.offset, to.offset, amount),
            dim: lerp_f32(from.dim, to.dim, amount),
        }
    }

    pub(crate) fn moved(self, by: UiPoint) -> Self {
        Self {
            offset: add(self.offset, by),
            ..self
        }
    }
}

fn add(a: UiPoint, b: UiPoint) -> UiPoint {
    UiPoint::new(a.x + b.x, a.y + b.y)
}

fn subtract(a: UiPoint, b: UiPoint) -> UiPoint {
    UiPoint::new(a.x - b.x, a.y - b.y)
}

/// A look that eases to another one.
#[derive(Clone, Debug)]
struct EasedLook {
    shown: Look,
    /// `None` while it rests.
    change: Option<LookChange>,
}

#[derive(Clone, Debug)]
struct LookChange {
    from: Look,
    to: Look,
    transition: Transition,
    /// In seconds.
    elapsed: f32,
}

impl EasedLook {
    const REST: Self = Self {
        shown: Look::REST,
        change: None,
    };

    /// Starts a change from `from` to `to`.
    fn change(&mut self, from: Look, to: Look, transition: Transition) {
        self.shown = from;
        self.change = Some(LookChange {
            from,
            to,
            transition,
            elapsed: 0.0,
        });
    }

    fn advance(&mut self, delta_time: f32) {
        let Some(change) = &mut self.change else {
            return;
        };
        change.elapsed += delta_time;
        match change.transition.progress(change.elapsed) {
            Some(amount) => self.shown = Look::lerp(change.from, change.to, amount),
            None => {
                self.shown = change.to;
                self.change = None;
            }
        }
    }
}

/// What an element that turned an animation on needs from one frame to the next.
#[derive(Clone, Debug)]
struct MovingElement {
    /// Its way in or out.
    presence: EasedLook,
    /// Its way to its place.
    slide: EasedLook,
    /// Its rectangle in the last layout it was in.
    rect: UiRect,
    /// How many points a unit of its HUD took there.
    scale: f32,
    /// What took it along, and how far that was.
    base: Option<ElementId>,
    origin: UiPoint,
    /// How far from their places the elements around it were painted.
    carried: UiPoint,
    /// How far the layout has moved it since it entered.
    travel: UiPoint,
    /// The list it is in, and how far that was scrolled.
    list: Option<(ElementId, f32)>,
    leave: Option<Motion>,
    /// Its last paint commands, at its place, when it has a `leave`. Its widget
    /// is gone: its code may be in a project assembly that a reload replaces.
    picture: Vec<PaintCommand>,
    dim: Option<UiColor>,
    layer: Layer,
    /// The nearest element around it with a `leave`, whose picture it is in.
    around: Option<ElementId>,
    /// Counts up over everything painted, so that what was in front stays there.
    order: u64,
    in_tree: bool,
    leaving: bool,
}

/// What a leaving element is painted over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Layer {
    /// The other children of this element, or the whole tree without one.
    Element(Option<ElementId>),
    /// A dialog, over as many others.
    Dialog(usize),
    Tooltip,
}

/// What the elements around an element mean to its animations.
#[derive(Clone, Copy, Default)]
pub(crate) struct Around<'a> {
    /// The nearest element with an id, which paints it when it leaves.
    parent: Option<&'a ElementId>,
    /// The nearest element with a `leave`.
    leaver: Option<&'a ElementId>,
    /// The nearest element that slides or scrolls and takes it along, and how far
    /// it did.
    base: Option<&'a ElementId>,
    origin: UiPoint,
    /// How far from their places the elements around it are painted, before and
    /// after they moved on in this frame.
    before: UiPoint,
    after: UiPoint,
    /// The nearest list, and how far it is scrolled.
    list: Option<(&'a ElementId, f32)>,
}

/// How an element with a `movement` takes along what is inside it.
#[derive(Clone, Copy)]
pub(crate) struct Slide {
    travel: UiPoint,
    /// How far from its place it is painted, before and after it moved on in
    /// this frame.
    before: UiPoint,
    after: UiPoint,
}

impl<'a> Around<'a> {
    /// The same for the children of `element`, which slides by `slide`.
    pub(crate) fn inside(
        &self,
        element: &'a Element,
        node: &LayoutNode,
        slide: Option<Slide>,
    ) -> Self {
        // A HUD component has units of its own.
        let around = if element.theme.is_some() {
            Self {
                parent: self.parent,
                leaver: self.leaver,
                ..Self::default()
            }
        } else {
            *self
        };
        let Some(id) = &element.id else {
            return around;
        };
        let mut inside = Self {
            parent: Some(id),
            ..around
        };
        let motion = element.motion.as_deref();
        if motion.is_some_and(|motion| motion.leave.is_some()) {
            inside.leaver = Some(id);
        }
        if let Some(slide) = slide {
            inside.base = Some(id);
            inside.origin = slide.travel;
            inside.before = add(around.before, slide.before);
            inside.after = add(around.after, slide.after);
        }
        if let Some(scroll) = &node.scroll {
            inside.base = Some(id);
            inside.origin.y -= scroll.offset;
            if scroll.rows().is_some() {
                inside.list = Some((id, scroll.offset));
            }
        }
        inside
    }
}

/// The animations of a HUD's elements, by id. An element that turned none on is
/// not in here.
#[derive(Clone, Debug, Default)]
pub(crate) struct Motions {
    elements: HashMap<ElementId, MovingElement>,
    /// The elements leaving on their own, from back to front.
    leaving: Vec<ElementId>,
    view: UiRect,
    /// Whether the view is another one than in the last frame.
    resized: bool,
    delta_time: f32,
    painted: u64,
}

impl UiRuntime {
    /// What `root` paints in `layout`, with its elements where their animations
    /// have them after `delta_time`, and the elements still leaving. Also returns where
    /// the commands of dialogs, popovers and tooltips start.
    pub(super) fn paint(
        &mut self,
        root: &Element,
        layout: &LayoutNode,
        view: UiRect,
        delta_time: f32,
    ) -> (Vec<PaintCommand>, usize) {
        self.motions.start_frame(root, layout, view, delta_time);
        collect_animated(root, layout, view, &mut self.motions)
    }
}

impl Motions {
    /// Moves the leaving elements on, those that left with this frame included.
    fn start_frame(&mut self, root: &Element, layout: &LayoutNode, view: UiRect, delta_time: f32) {
        self.resized = self.view != view;
        self.view = view;
        self.delta_time = delta_time.max(0.0);
        self.leaving.clear();
        if self.elements.is_empty() {
            return;
        }
        for element in self.elements.values_mut() {
            element.in_tree = false;
        }
        self.find_in_tree(root, layout);
        // One that is still there only lost its animations.
        self.elements.retain(|id, element| {
            element.in_tree
                || (element.leave.is_some()
                    && layout.find(id).is_none()
                    && !element.is_scrolled_away(layout))
        });

        let gone = self.elements.iter().filter(|(_, it)| !it.in_tree);
        let (carried, mut leaving): (Vec<_>, Vec<_>) = gone
            .map(|(id, it)| (id.clone(), self.carrier(it).cloned(), it.order))
            .partition(|(_, carrier, _)| carrier.is_some());
        leaving.sort_by_key(|(.., order)| *order);
        for (id, ..) in leaving {
            let Some(element) = self.elements.get_mut(&id) else {
                continue;
            };
            if element.leave(self.delta_time) {
                if let Layer::Element(parent) = &mut element.layer {
                    parent.take_if(|parent| layout.find(parent).is_none());
                }
                self.leaving.push(id);
            } else {
                self.elements.remove(&id);
            }
        }
        for (id, carrier, _) in carried {
            if carrier.is_some_and(|carrier| !self.elements.contains_key(&carrier)) {
                self.elements.remove(&id);
            }
        }
    }

    /// Marks the elements of `element` that are animated.
    fn find_in_tree(&mut self, element: &Element, node: &LayoutNode) {
        if let Some(id) = element.id.as_ref().filter(|_| element.motion.is_some()) {
            if let Some(element) = self.elements.get_mut(id) {
                element.in_tree = true;
            }
        }
        let children = element.children.iter().zip(&node.children);
        let dialogs = element.shown_dialogs(node);
        let tooltip = element.tooltip.as_deref().zip(node.tooltip.as_deref());
        for (element, node) in children.chain(dialogs).chain(tooltip) {
            self.find_in_tree(element, node);
        }
    }

    /// The outermost element that left with `element` inside it, and takes it
    /// along in its picture.
    fn carrier(&self, element: &MovingElement) -> Option<&ElementId> {
        let mut carrier = None;
        let mut around = element.around.as_ref();
        // Bounded, as a tree that uses an id twice could lead in a circle.
        for _ in 0..self.elements.len() {
            let Some((id, element)) = around.and_then(|id| self.elements.get_key_value(id)) else {
                break;
            };
            if element.in_tree {
                break;
            }
            carrier = Some(id);
            around = element.around.as_ref();
        }
        carrier
    }

    /// Moves on the element `id`, which is in the tree, and returns how to paint
    /// it and how it slides.
    pub(crate) fn advance(
        &mut self,
        id: &ElementId,
        motion: &ElementMotion,
        node: &LayoutNode,
        around: &Around,
        layer: Option<&Layer>,
    ) -> (Look, Option<Slide>) {
        self.painted += 1;
        let element = self.elements.entry(id.clone()).or_insert_with(|| {
            let mut presence = EasedLook::REST;
            if let Some(enter) = motion.enter.as_ref().filter(|_| !motion.settled) {
                presence.change(Look::outside(enter), Look::REST, enter.transition);
            }
            MovingElement {
                presence,
                slide: EasedLook::REST,
                rect: node.rect,
                scale: node.scale,
                base: around.base.cloned(),
                origin: around.origin,
                carried: around.before,
                travel: UiPoint::ZERO,
                list: None,
                leave: None,
                picture: Vec::new(),
                dim: None,
                layer: Layer::Element(None),
                around: None,
                order: 0,
                in_tree: true,
                leaving: false,
            }
        });
        let returns = std::mem::take(&mut element.leaving);
        if returns && motion.settled {
            element.presence = EasedLook::REST;
        } else if returns {
            // Without a way in, it comes back the way it left.
            let back = motion.enter.as_ref().or(element.leave.as_ref());
            let transition = back.map_or(Transition::NONE, |back| back.transition);
            let shown = element.presence.shown;
            element.presence.change(shown, Look::REST, transition);
        }
        match motion.movement {
            // The whole HUD changes with the view, and nothing in it moved.
            Some(transition) if !self.resized && element.scale == node.scale => {
                let by = element.move_to(node.rect, around);
                if by.x.abs() > MOVE_EPSILON || by.y.abs() > MOVE_EPSILON {
                    let shown = element.slide.shown.moved(by);
                    element.slide.change(shown, Look::REST, transition);
                }
            }
            _ => element.slide = EasedLook::REST,
        }
        element.rect = node.rect;
        element.scale = node.scale;
        element.origin = around.origin;
        element.carried = around.after;
        element.leave = motion.leave;
        element.order = self.painted;
        // Copies the ids only when they change.
        let set = |old: &mut Option<ElementId>, new: Option<&ElementId>| {
            if old.as_ref() != new {
                *old = new.cloned();
            }
        };
        set(&mut element.base, around.base);
        set(&mut element.around, around.leaver);
        match (&mut element.list, around.list) {
            (Some((id, offset)), Some((list, scrolled))) if id == list => *offset = scrolled,
            (old, list) => *old = list.map(|(id, offset)| (id.clone(), offset)),
        }
        match (layer, &mut element.layer) {
            (None, Layer::Element(parent)) => set(parent, around.parent),
            (None, old) => *old = Layer::Element(around.parent.cloned()),
            (Some(layer), old) => *old = layer.clone(),
        }
        element.presence.advance(self.delta_time);
        let before = element.slide.shown.offset;
        element.slide.advance(self.delta_time);
        let slide = motion.movement.map(|_| Slide {
            travel: element.travel,
            before,
            after: element.slide.shown.offset,
        });
        (element.look(), slide)
    }

    /// Keeps `commands`, what the element `id` paints at its place, to paint it
    /// with once it leaves.
    pub(crate) fn keep_picture(
        &mut self,
        id: &ElementId,
        commands: &[PaintCommand],
        dim: Option<UiColor>,
    ) {
        if let Some(element) = self.elements.get_mut(id) {
            element.picture.clear();
            element.picture.extend_from_slice(commands);
            element.dim = dim;
        }
    }

    /// The elements that leave in a layer `is_in` picks, from back to front.
    /// `around` is what the elements of that layer have around them.
    pub(crate) fn leaving<'a>(
        &'a self,
        around: &'a Around<'a>,
        is_in: impl Fn(&Layer) -> bool + 'a,
    ) -> impl Iterator<Item = LeavingElement<'a>> + 'a {
        let elements = self.leaving.iter().filter_map(|id| self.elements.get(id));
        let elements = elements.filter(move |element| is_in(&element.layer));
        elements.map(move |element| {
            // It goes along with what scrolls or slides under it.
            let by = if element.base.as_ref() == around.base {
                subtract(around.origin, element.origin)
            } else {
                // What took it along is gone, and it stays where that had it.
                subtract(element.carried, around.after)
            };
            LeavingElement {
                picture: &element.picture,
                rect: element.rect,
                scale: element.scale,
                look: element.look().moved(by),
                dim: element.dim.map(|dim| (self.view, dim)),
            }
        })
    }

    /// Whether anything is painted that is no longer in the tree.
    pub(crate) fn any_leaving(&self) -> bool {
        !self.leaving.is_empty()
    }
}

/// An element that is no longer in the tree, and how to paint it.
pub(crate) struct LeavingElement<'a> {
    pub(crate) picture: &'a [PaintCommand],
    pub(crate) rect: UiRect,
    /// How many points a unit of its picture takes.
    pub(crate) scale: f32,
    pub(crate) look: Look,
    /// The view in points and the color a dialog dims it with.
    pub(crate) dim: Option<(UiRect, UiColor)>,
}

impl MovingElement {
    /// Whether its place in its list lies out of the list's view, so that it went by
    /// scrolling.
    fn is_scrolled_away(&self, layout: &LayoutNode) -> bool {
        let Some((id, offset)) = &self.list else {
            return false;
        };
        let list = layout.find(id).and_then(|list| list.scroll.as_ref());
        list.is_some_and(|list| {
            let moved = offset - list.offset;
            let (top, bottom) = (self.rect.min.y + moved, self.rect.max.y + moved);
            bottom <= list.view.min.y || top >= list.view.max.y
        })
    }

    /// Goes on leaving, and returns whether there is anything left to paint.
    fn leave(&mut self, delta_time: f32) -> bool {
        let Some(leave) = &self.leave else {
            return false;
        };
        if !std::mem::replace(&mut self.leaving, true) {
            let shown = self.presence.shown;
            let outside = Look::outside(leave);
            self.presence.change(shown, outside, leave.transition);
        }
        self.presence.advance(delta_time);
        self.slide.advance(delta_time);
        self.presence.change.is_some()
    }

    fn look(&self) -> Look {
        self.presence.shown.moved(self.slide.shown.offset)
    }

    /// Counts the way to `rect`, the element's new place, and returns how far from
    /// there it was painted beyond what takes it along. An element that keeps an
    /// edge or its middle in place along an axis only changed its size.
    fn move_to(&mut self, rect: UiRect, around: &Around) -> UiPoint {
        let same_base = self.base.as_ref() == around.base;
        let along = if same_base {
            subtract(around.origin, self.origin)
        } else {
            UiPoint::ZERO
        };
        let nearest = |a: f32, b: f32| if b.abs() < a.abs() { b } else { a };
        let distance = |start: f32, end: f32| nearest(nearest(start, (start + end) * 0.5), end);
        let start = add(subtract(self.rect.min, rect.min), along);
        let end = add(subtract(self.rect.max, rect.max), along);
        let by = UiPoint::new(distance(start.x, end.x), distance(start.y, end.y));
        self.travel = add(self.travel, subtract(along, by));
        if same_base {
            by
        } else {
            // It slides over from another list, and either may slide itself.
            add(by, subtract(self.carried, around.before))
        }
    }
}

#[cfg(test)]
mod tests;
