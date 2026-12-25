//! A field that holds a number. The player drags across it, or clicks it and types.

use std::ops::RangeInclusive;

use super::context::UiContext;
use super::element::Element;
use super::geometry::UiSize;
use super::layout::LayoutNode;
use super::paint::PaintCommand;
use super::style::Style;
use super::text_field::{TextField, TextFieldWidget};
use super::theme::WidgetKind;
use super::widgets::{ElementId, UiLayoutKind, UiWidget};

/// The decimals of a field that sets none.
const DECIMALS: usize = 2;
/// The step of a field that sets none and has decimals.
const STEP: f64 = 0.1;
/// How much finer a step is with Shift held.
const FINE: f64 = 0.1;
/// How far the pointer moves for one step.
const DISTANCE_PER_STEP: f32 = 2.0;
/// How far the pointer moves before a press is a drag and no longer a click.
const DRAG_THRESHOLD: f32 = 3.0;

/// A number the player drags or types. The game builds it with the value it holds,
/// and stores the value that `Input::hud_number` reports when the player changes it.
///
/// Dragging right raises the number a step at a time and dragging left lowers it.
/// Shift makes the steps ten times finer. A click selects the number for typing.
/// Enter or a press elsewhere takes the text over, and Escape drops it. Text that is
/// no number changes nothing. The theme's `text_field` look colors the field.
///
/// `Input::hud_edit_ended` says when a drag or typing is over, so that an editor can
/// make one undo step of a whole drag.
///
/// ```ignore
/// // build_hud
/// NumberField::new("speed", self.speed).range(0.0..=20.0).step(0.5).build()
///
/// // update
/// if let Some(speed) = input.hud_number("speed") {
///     self.speed = speed;
/// }
/// ```
pub struct NumberField {
    id: ElementId,
    value: f64,
    min: f64,
    max: f64,
    step: Option<f64>,
    decimals: usize,
    leading: Option<Element>,
    trailing: Option<Element>,
}

impl NumberField {
    pub fn new(id: impl Into<ElementId>, value: f64) -> Self {
        Self {
            id: id.into(),
            value,
            min: f64::NEG_INFINITY,
            max: f64::INFINITY,
            step: None,
            decimals: DECIMALS,
            leading: None,
            trailing: None,
        }
    }

    /// The smallest and the largest number the player can set.
    pub fn range(self, range: RangeInclusive<f64>) -> Self {
        let (start, end) = range.into_inner();
        self.min(start.min(end)).max(start.max(end))
    }

    /// The smallest number the player can set.
    pub fn min(mut self, min: f64) -> Self {
        self.min = min;
        self
    }

    /// The largest number the player can set.
    pub fn max(mut self, max: f64) -> Self {
        self.max = max;
        self
    }

    /// How much a drag changes the number at a time: 0.1 unless this says otherwise,
    /// or 1 in a field without decimals.
    pub fn step(mut self, step: f64) -> Self {
        self.step = (step > 0.0).then_some(step);
        self
    }

    /// How many decimals the number can have, 2 unless this says otherwise. Zeros at
    /// the end do not show.
    pub fn decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals;
        self
    }

    /// Goes inside the box before the number, as
    /// [`TextField::leading`](super::TextField::leading) does.
    pub fn leading(mut self, part: Element) -> Self {
        self.leading = Some(part);
        self
    }

    /// Goes inside the box after the number, such as its unit.
    pub fn trailing(mut self, part: Element) -> Self {
        self.trailing = Some(part);
        self
    }

    /// The field as an element. Restyle it with the element's style methods.
    pub fn build(self) -> Element {
        let mut field = TextField::new(self.id, format_number(self.value, self.decimals));
        if let Some(part) = self.leading {
            field = field.leading(part);
        }
        if let Some(part) = self.trailing {
            field = field.trailing(part);
        }
        let (value, min, max, decimals) = (self.value, self.min, self.max, self.decimals);
        let step = self.step.unwrap_or(if decimals == 0 { 1.0 } else { STEP });
        field
            .single_value()
            .build_as(WidgetKind::NumberField, |text| NumberFieldWidget {
                text,
                value,
                min,
                max,
                step,
                decimals,
            })
    }
}

/// `value` with as many decimals as it needs, up to `decimals`.
fn format_number(value: f64, decimals: usize) -> String {
    let mut text = format!("{value:.decimals$}");
    if text.contains('.') {
        text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
    }
    if text == "-0" {
        text.remove(0);
    }
    text
}

/// The widget of a [`NumberField`]: the value the game built it with, and the values
/// it can have.
#[derive(Clone, Debug)]
pub struct NumberFieldWidget {
    text: TextFieldWidget,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub decimals: usize,
}

impl NumberFieldWidget {
    /// `value` with the decimals and in the range of the field.
    fn allowed(&self, value: f64) -> f64 {
        let digits = 10_f64.powi(self.decimals.min(300) as i32);
        let rounded = (value * digits).round() / digits;
        let rounded = if rounded.is_finite() { rounded } else { value };
        rounded.max(self.min).min(self.max)
    }

    /// The number `text` stands for, if it is one, as the field allows it.
    pub(super) fn parse(&self, text: &str) -> Option<f64> {
        let number: f64 = text.trim().parse().ok()?;
        number.is_finite().then(|| self.allowed(number))
    }
}

impl UiWidget for NumberFieldWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        self.text.layout_kind()
    }

    fn content_size(&self, ui: &UiContext, style: &Style, max: UiSize) -> UiSize {
        self.text.content_size(ui, style, max)
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        self.text.paint(node, commands);
    }

    fn text_field(&self) -> Option<&TextFieldWidget> {
        Some(&self.text)
    }

    fn number_field(&self) -> Option<&NumberFieldWidget> {
        Some(self)
    }
}

/// A number field held by the pointer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NumberDrag {
    pub(crate) id: ElementId,
    /// The number when the pointer went down.
    pub(crate) before: f64,
    /// Whether the pointer moved far enough to change the number.
    pub(crate) moves: bool,
    /// The number the steps count from, and where the pointer was then.
    from: (f64, f32),
    /// Where the pointer is, and whether Shift is held.
    at: (f32, bool),
    value: f64,
}

impl NumberDrag {
    /// Takes hold of the field `id` at `x`.
    pub(super) fn grab(id: &ElementId, field: &NumberFieldWidget, x: f32) -> Self {
        Self {
            id: id.clone(),
            before: field.value,
            moves: false,
            from: (field.value, x),
            at: (x, false),
            value: field.value,
        }
    }

    /// The number after the pointer went to `x`, unless it already was there. `fine`
    /// makes the steps finer.
    pub(super) fn drag_to(&mut self, field: &NumberFieldWidget, x: f32, fine: bool) -> Option<f64> {
        let (last, was_fine) = std::mem::replace(&mut self.at, (x, fine));
        if x == last && fine == was_fine {
            return None;
        }
        if !self.moves {
            let moved = x - self.from.1;
            if moved.abs() < DRAG_THRESHOLD {
                return None;
            }
            self.moves = true;
            self.from.1 += DRAG_THRESHOLD.copysign(moved);
        } else if fine != was_fine {
            self.from = (self.value, last);
        }
        let step = if fine { field.step * FINE } else { field.step };
        let steps = ((x - self.from.1) / DISTANCE_PER_STEP).trunc();
        let wanted = self.from.0 + f64::from(steps) * step;
        self.value = field.allowed(wanted);
        if wanted < field.min || wanted > field.max {
            // On the way back the number moves at once.
            self.from = (self.value, x);
        }
        Some(self.value)
    }
}

#[cfg(test)]
mod tests;
