//! A row of number fields for the parts of a vector.

use std::ops::RangeInclusive;

use super::element::{row, text, Element};
use super::geometry::EdgeInsets;
use super::number_field::NumberField;
use super::style::UiLength;
use super::theme::Theme;
use super::widgets::ElementId;

const LETTERS: [&str; 4] = ["X", "Y", "Z", "W"];
/// The width of a letter in font sizes, so that the numbers of several rows line up.
const LETTER_WIDTH: f32 = 0.7;

/// The parts of a vector side by side, each a [`NumberField`] with its letter inside,
/// in the theme's color for that axis. A vector has up to four parts.
///
/// The field of the first part of `position` has the id `position-x`, and the others
/// have `-y`, `-z` and `-w`. `Input::hud_vector` reads all of them at once.
///
/// ```ignore
/// // build_hud
/// VectorField::new("position", &self.position).step(0.5).build(ui.theme())
///
/// // update
/// if let Some(position) = input.hud_vector("position", self.position) {
///     self.position = position;
/// }
/// ```
pub struct VectorField {
    fields: Vec<NumberField>,
    disabled: bool,
}

impl VectorField {
    pub fn new(id: impl Into<ElementId>, values: &[f64]) -> Self {
        let id = id.into();
        let fields = axis_ids(&id).zip(values);
        Self {
            fields: fields
                .map(|(axis, value)| NumberField::new(axis, *value))
                .collect(),
            disabled: false,
        }
    }

    /// See [`NumberField::range`].
    pub fn range(self, range: RangeInclusive<f64>) -> Self {
        self.each(|field| field.range(range.clone()))
    }

    /// See [`NumberField::step`].
    pub fn step(self, step: f64) -> Self {
        self.each(|field| field.step(step))
    }

    /// See [`NumberField::decimals`].
    pub fn decimals(self, decimals: usize) -> Self {
        self.each(|field| field.decimals(decimals))
    }

    /// See [`NumberField::min_decimals`].
    pub fn min_decimals(self, decimals: usize) -> Self {
        self.each(|field| field.min_decimals(decimals))
    }

    /// See [`NumberField::unit`].
    pub fn unit(self, unit: &'static str) -> Self {
        self.each(|field| field.unit(unit))
    }

    /// Which of the parts are [mixed](NumberField::mixed).
    pub fn mixed(mut self, parts: impl IntoIterator<Item = bool>) -> Self {
        let fields = self.fields.into_iter();
        let mixed = parts.into_iter().chain(std::iter::repeat(false));
        self.fields = fields
            .zip(mixed)
            .map(|(field, mixed)| field.mixed(mixed))
            .collect();
        self
    }

    /// Whether the player cannot use the fields now.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    fn each(mut self, change: impl Fn(NumberField) -> NumberField) -> Self {
        self.fields = self.fields.into_iter().map(change).collect();
        self
    }

    /// The fields as one row, which shares its width among them.
    pub fn build(self, theme: &Theme) -> Element {
        let spacing = theme.spacing;
        let fields = self.fields.into_iter().zip(LETTERS).zip(theme.axes);
        let fields = fields.map(|((field, letter), color)| {
            let color = if self.disabled {
                theme.text_field.disabled.text
            } else {
                color
            };
            let letter = text(letter)
                .text_color(color)
                .width(UiLength::Px(theme.text.body.size * LETTER_WIDTH))
                .flex_shrink(0.0);
            field
                .leading(letter)
                .build()
                .disabled(self.disabled)
                .gap(spacing.sm)
                .padding(EdgeInsets {
                    left: spacing.md,
                    right: spacing.xs,
                    ..EdgeInsets::ZERO
                })
                .width(UiLength::Fill)
                .height(UiLength::Fill)
        });
        row().gap(spacing.xs).children(fields)
    }
}

/// The ids of the fields of the vector field `id`.
pub(super) fn axis_ids(id: &ElementId) -> impl Iterator<Item = ElementId> + '_ {
    let axis = |letter: &str| format!("{}-{}", id.as_str(), letter.to_lowercase());
    LETTERS.into_iter().map(move |letter| axis(letter).into())
}

/// `values` with the parts of the vector field `id` for which `number` gives the
/// number the player set, or `None` when they set none.
pub(super) fn changed_vector<const N: usize>(
    id: &ElementId,
    mut values: [f64; N],
    number: impl Fn(&ElementId) -> Option<f64>,
) -> Option<[f64; N]> {
    let mut changed = false;
    for (axis, value) in axis_ids(id).zip(&mut values) {
        if let Some(number) = number(&axis) {
            *value = number;
            changed = true;
        }
    }
    changed.then_some(values)
}

#[cfg(test)]
mod tests;
