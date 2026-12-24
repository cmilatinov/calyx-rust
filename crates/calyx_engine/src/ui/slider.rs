//! The slider: a number in a range that the player drags. The game holds the
//! number, and the runtime reports what the player changes it to.

use std::ops::RangeInclusive;

use super::context::UiContext;
use super::element::Element;
use super::geometry::{UiPoint, UiRect, UiSize};
use super::layout::LayoutNode;
use super::paint::PaintCommand;
use super::style::Style;
use super::theme::WidgetKind;
use super::widgets::{border_insets, ElementId, UiWidget};

/// The width of a slider without a width of its own.
const WIDTH: f32 = 240.0;
/// The side of the thumb in font sizes, which is the height of a line of text.
const THUMB_SIDE: f32 = 1.2;
/// The height of the track in font sizes.
const TRACK_HEIGHT: f32 = 0.4;
/// The part of the range a key press moves a slider without steps.
const KEY_STEP: f32 = 0.05;
/// How close to a step, in steps, a value counts as being on it.
const ON_STEP: f32 = 0.01;

/// A number the player picks from a range. The game builds it with the value it
/// holds, and stores the value that
/// [`Input::hud_slider`](crate::input::Input::hud_slider) reports when the player
/// changes it.
///
/// The thumb can be dragged, also with the pointer off the track, and a press
/// elsewhere on the slider brings it there. Left and Right move it while the
/// slider visibly holds focus. The theme's `slider` look colors it.
///
/// ```ignore
/// // build_hud
/// Slider::new("volume", self.volume, 0.0..=100.0).step(5.0).build()
///
/// // update
/// if let Some(volume) = input.hud_slider("volume") {
///     self.volume = volume;
/// }
/// ```
#[derive(Clone, Debug)]
pub struct Slider {
    id: ElementId,
    widget: SliderWidget,
}

impl Slider {
    /// A slider at `value`, or at the end of `range` nearest to it.
    pub fn new(id: impl Into<ElementId>, value: f32, range: RangeInclusive<f32>) -> Self {
        let (start, end) = range.into_inner();
        let (min, max) = (start.min(end), start.max(end));
        Self {
            id: id.into(),
            widget: SliderWidget {
                value: value.max(min).min(max),
                min,
                max,
                step: None,
            },
        }
    }

    /// The distance between the values the player can pick, counted from the
    /// start of the range. The end of the range can always be picked. Left and
    /// Right move one step, or a 20th of the range without one.
    pub fn step(mut self, step: f32) -> Self {
        self.widget.step = (step > 0.0).then_some(step);
        self
    }

    /// The slider as an element.
    pub fn build(self) -> Element {
        Element::new(self.widget)
            .kind(WidgetKind::Slider)
            .id(self.id)
    }
}

/// The widget of a [`Slider`]: the value the game built it with, and the values
/// it can have.
#[derive(Clone, Debug, PartialEq)]
pub struct SliderWidget {
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub step: Option<f32>,
}

impl SliderWidget {
    /// The value one step above or below `value`.
    pub(super) fn stepped(&self, value: f32, up: bool) -> f32 {
        let Some(step) = self.step else {
            let distance = (self.max - self.min) * KEY_STEP;
            return self.limit(if up {
                value + distance
            } else {
                value - distance
            });
        };
        let steps = (value - self.min) / step;
        let next = if up {
            (steps + ON_STEP).floor() + 1.0
        } else {
            (steps - ON_STEP).ceil() - 1.0
        };
        self.limit(self.min + next * step)
    }

    /// The value the player picks at `fraction` of the way along the track.
    fn value_at(&self, fraction: f32) -> f32 {
        if fraction >= 1.0 {
            return self.max;
        }
        let distance = (self.max - self.min) * fraction.max(0.0);
        let distance = match self.step {
            Some(step) => (distance / step).round() * step,
            None => distance,
        };
        self.limit(self.min + distance)
    }

    fn limit(&self, value: f32) -> f32 {
        value.max(self.min).min(self.max)
    }

    /// The thumb of a slider laid out as `node`.
    fn thumb(&self, node: &LayoutNode) -> UiRect {
        let content = node.content_rect;
        let side = thumb_side(node);
        let range = self.max - self.min;
        let fraction = if range > 0.0 {
            (self.value - self.min) / range
        } else {
            0.0
        };
        let min = UiPoint::new(
            content.min.x + fraction * (content.width() - side),
            content.min.y + 0.5 * (content.height() - side),
        );
        UiRect::from_min_size(min, UiSize::new(side, side))
    }

    /// The value that puts the middle of the thumb at `x`.
    fn value_under(&self, node: &LayoutNode, x: f32) -> f32 {
        let content = node.content_rect;
        let side = thumb_side(node);
        let room = content.width() - side;
        if room <= 0.0 {
            return self.value;
        }
        self.value_at((x - content.min.x - 0.5 * side) / room)
    }
}

fn thumb_side(node: &LayoutNode) -> f32 {
    let content = node.content_rect;
    (node.style.font_size * THUMB_SIDE)
        .min(content.width())
        .min(content.height())
}

impl UiWidget for SliderWidget {
    fn content_size(&self, _ui: &UiContext, style: &Style, max: UiSize) -> UiSize {
        UiSize::new(
            (WIDTH - style.padding.horizontal()).clamp(0.0, max.width),
            style.font_size * THUMB_SIDE,
        )
    }

    /// The track, which ends where the thumb can go no further.
    fn box_rect(&self, node: &LayoutNode) -> UiRect {
        let content = node.content_rect;
        let height = (node.style.font_size * TRACK_HEIGHT).min(content.height());
        let top = content.min.y + 0.5 * (content.height() - height);
        UiRect::from_min_size(
            UiPoint::new(content.min.x, top),
            UiSize::new(content.width(), height),
        )
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        let style = &node.style;
        let color = style.text_color.with_alpha(style.opacity);
        let (track, thumb) = (self.box_rect(node), self.thumb(node));
        let groove = track.inset(border_insets(style));
        let filled = UiRect {
            max: UiPoint::new(0.5 * (thumb.min.x + thumb.max.x), groove.max.y),
            ..groove
        };
        for rect in [filled, thumb] {
            commands.push(PaintCommand::FillRect {
                rect,
                color,
                radius: style.radius,
            });
        }
    }

    fn slider(&self) -> Option<&SliderWidget> {
        Some(self)
    }
}

/// A slider held by the pointer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SliderDrag {
    pub(crate) id: ElementId,
    /// How far right of the middle of the thumb the pointer holds it.
    grip: f32,
    /// Where the pointer last put the thumb. There is none until it moves a thumb
    /// it took hold of.
    x: Option<f32>,
}

impl SliderDrag {
    /// Takes hold of the slider `id` at `x`. A thumb that is there stays where it
    /// is, and another comes to the pointer.
    pub(super) fn grab(id: &ElementId, slider: &SliderWidget, node: &LayoutNode, x: f32) -> Self {
        let thumb = slider.thumb(node);
        let on_thumb = (thumb.min.x..=thumb.max.x).contains(&x);
        Self {
            id: id.clone(),
            grip: if on_thumb {
                x - 0.5 * (thumb.min.x + thumb.max.x)
            } else {
                0.0
            },
            x: on_thumb.then_some(x),
        }
    }

    /// The value after the pointer went to `x`, unless it already was there.
    pub(super) fn drag_to(
        &mut self,
        slider: &SliderWidget,
        node: &LayoutNode,
        x: f32,
    ) -> Option<f32> {
        let moved = self.x.replace(x) != Some(x);
        moved.then(|| slider.value_under(node, x - self.grip))
    }
}

#[cfg(test)]
mod tests;
