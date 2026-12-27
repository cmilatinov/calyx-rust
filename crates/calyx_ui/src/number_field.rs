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

/// How far the pointer moves before a press is a drag and no longer a click.
const DRAG_THRESHOLD: f32 = 3.0;

/// A number the player drags or types. The game builds it with the value it holds,
/// and stores the value that `Input::hud_number` reports when the player changes it.
///
/// Dragging right raises the number by a step for each point and dragging left lowers
/// it. Up and Down and the right stick of a gamepad do the same in the field with
/// focus. Shift makes the steps ten times finer. A click selects the number for typing.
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
    format: NumberFormat,
    mixed: bool,
    leading: Option<Element>,
}

impl NumberField {
    pub fn new(id: impl Into<ElementId>, value: f64) -> Self {
        Self {
            id: id.into(),
            value,
            min: f64::NEG_INFINITY,
            max: f64::INFINITY,
            step: None,
            format: NumberFormat {
                decimals: DECIMALS,
                min_decimals: 0,
                unit: "",
            },
            mixed: false,
            leading: None,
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

    /// How much a drag changes the number for each point: 0.1 unless this says
    /// otherwise, or 1 in a field without decimals.
    pub fn step(mut self, step: f64) -> Self {
        self.step = (step > 0.0).then_some(step);
        self
    }

    /// How many decimals the number can have, 2 unless this says otherwise. Zeros at
    /// the end do not show, unless [`min_decimals`](Self::min_decimals) keeps them.
    pub fn decimals(mut self, decimals: usize) -> Self {
        self.format.decimals = decimals;
        self
    }

    /// How many decimals always show, such as 1 for "2.0".
    pub fn min_decimals(mut self, decimals: usize) -> Self {
        self.format.min_decimals = decimals;
        self
    }

    /// What the number is in, such as "°" or "ms". It shows after the number, with a
    /// space before a letter, and not while the player types. They can type it too.
    pub fn unit(mut self, unit: &'static str) -> Self {
        self.format.unit = unit;
        self
    }

    /// Whether the field stands for several numbers that differ, such as those of
    /// several selected objects. It then shows a dash in place of the number, which is
    /// one of them, and nothing while the player types.
    ///
    /// [`UiFrame::number_change`](super::UiFrame::number_change) says how to change the
    /// others.
    pub fn mixed(mut self, mixed: bool) -> Self {
        self.mixed = mixed;
        self
    }

    /// Goes inside the box before the number, as
    /// [`TextField::leading`](super::TextField::leading) does.
    pub fn leading(mut self, part: Element) -> Self {
        self.leading = Some(part);
        self
    }

    /// The field as an element. Restyle it with the element's style methods.
    pub fn build(self) -> Element {
        let format = NumberFormat {
            decimals: self.format.decimals.max(self.format.min_decimals),
            ..self.format
        };
        let mut field = TextField::new(self.id, format.text(self.value));
        if let Some(part) = self.leading {
            field = field.leading(part);
        }
        let (value, min, max, mixed) = (self.value, self.min, self.max, self.mixed);
        let whole = format.decimals == 0;
        let step = self.step.unwrap_or(if whole { 1.0 } else { STEP });
        field
            .single_value()
            .build_as(WidgetKind::NumberField, |text| NumberFieldWidget {
                text,
                value,
                min,
                max,
                step,
                format,
                mixed,
            })
    }
}

/// How many decimals a number shows at most and at least, and its unit.
#[derive(Clone, Copy, Debug)]
struct NumberFormat {
    decimals: usize,
    min_decimals: usize,
    unit: &'static str,
}

impl NumberFormat {
    /// `value` with as many decimals as it needs.
    fn text(self, value: f64) -> String {
        let decimals = self.decimals;
        let mut text = format!("{value:.decimals$}");
        if let Some(point) = text.find('.') {
            let least = match self.min_decimals {
                0 => point,
                decimals => point + 1 + decimals,
            };
            let needed = text.trim_end_matches('0').trim_end_matches('.').len();
            text.truncate(needed.max(least));
        }
        let is_zero = !text.contains(|digit| ('1'..='9').contains(&digit));
        if is_zero && text.starts_with('-') {
            text.remove(0);
        }
        text
    }

    /// `value` with its unit.
    fn text_with_unit(self, value: f64) -> String {
        let space = if self.unit.starts_with(char::is_alphabetic) {
            " "
        } else {
            ""
        };
        format!("{}{space}{}", self.text(value), self.unit)
    }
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
    format: NumberFormat,
    /// Whether it stands for several numbers that differ.
    pub mixed: bool,
}

impl NumberFieldWidget {
    /// `value` with the decimals and in the range of the field.
    pub(super) fn allowed(&self, value: f64) -> f64 {
        let digits = self.digits();
        let rounded = (value * digits).round() / digits;
        self.limited(if rounded.is_finite() { rounded } else { value })
    }

    fn limited(&self, value: f64) -> f64 {
        value.max(self.min).min(self.max)
    }

    /// How many of its last decimal make 1.
    fn digits(&self) -> f64 {
        10_f64.powi(self.format.decimals.min(300) as i32)
    }

    /// The number `text` stands for, with or without the unit, if it is one, as the
    /// field allows it.
    pub(super) fn parse(&self, text: &str) -> Option<f64> {
        let text = text.trim();
        let text = text.strip_suffix(self.format.unit).unwrap_or(text);
        let number: f64 = text.trim_end().parse().ok()?;
        number.is_finite().then(|| self.allowed(number))
    }

    /// `number` after one step `up` or down, which is ten times smaller when it is
    /// `fine`. It is at least 1 in the last decimal, so that the number moves.
    pub(super) fn stepped(&self, number: f64, up: bool, fine: bool) -> f64 {
        let step = self.step_size(fine).max(1.0 / self.digits());
        self.allowed(if up { number + step } else { number - step })
    }

    /// `number` after `steps`, within the limits but not rounded.
    pub(super) fn turned(&self, number: f64, steps: f64, fine: bool) -> f64 {
        self.limited(number + steps * self.step_size(fine))
    }

    /// `number` as the player edits it, without the unit.
    pub(super) fn text(&self, number: f64) -> String {
        self.format.text(number)
    }

    /// What the field shows while its text is not edited.
    fn at_rest(&self) -> TextFieldWidget {
        let mut text = self.text.clone();
        text.value = if self.mixed {
            "-".to_owned()
        } else {
            self.format.text_with_unit(self.value)
        };
        text
    }

    fn step_size(&self, fine: bool) -> f64 {
        if fine {
            self.step * FINE
        } else {
            self.step
        }
    }
}

impl UiWidget for NumberFieldWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        self.text.layout_kind()
    }

    fn content_size(&self, ui: &UiContext, style: &Style, max: UiSize) -> UiSize {
        self.at_rest().content_size(ui, style, max)
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        if node.text_edit.is_none() {
            self.at_rest().paint(node, commands);
        } else {
            self.text.paint(node, commands);
        }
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
    /// Whether it changed the number.
    pub(crate) changed: bool,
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
            changed: false,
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
        let steps = (x - self.from.1).trunc();
        let wanted = self.from.0 + f64::from(steps) * field.step_size(fine);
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
