//! What the player typed into the text fields of a page, and the numbers they set.

use std::collections::HashMap;

use calyx_ui::{
    Border, CornerRadius, EdgeInsets, Element, NumberChange, NumberField, TextField, Theme,
    UiFrame, UiLength, VectorField,
};

use crate::design::CONTROL_HEIGHT;

/// A number the player can change.
#[derive(Clone)]
pub struct Number {
    id: String,
    /// What it is until the player changes it.
    start: f64,
    /// How many decimals it is written with at least.
    min_decimals: usize,
    /// How much it changes over one unit of the view.
    step: f64,
    least: f64,
    is_mixed: bool,
}

impl Number {
    /// A number that is written as `start` at first.
    pub fn new(id: impl Into<String>, start: &str, step: f64) -> Self {
        let decimals = start.split_once('.').map_or("", |(_, decimals)| decimals);
        Self {
            id: id.into(),
            start: start.parse().unwrap_or(0.0),
            min_decimals: decimals.len(),
            step,
            least: f64::NEG_INFINITY,
            is_mixed: false,
        }
    }

    pub fn at_least(self, least: f64) -> Self {
        Self { least, ..self }
    }

    /// Shows a dash, as the number stands for several that differ.
    pub fn mixed(self, is_mixed: bool) -> Self {
        Self { is_mixed, ..self }
    }

    /// The decimals a step has, and one more for the finer steps with Shift. A whole
    /// number has none.
    fn decimals(&self) -> usize {
        // The little less keeps a rounding error of the logarithm from adding one.
        let decimals = (-self.step.log10() - 0.001).ceil().max(0.0) as usize;
        decimals + usize::from(decimals > 0)
    }
}

/// The numbers of the three axes.
pub fn vector(id: &str, start: [&str; 3], step: f64) -> [Number; 3] {
    // A vector field gives its parts these ids.
    let mut axes = ["x", "y", "z"].into_iter();
    start.map(|start| {
        let axis = axes.next().unwrap_or_default();
        Number::new(format!("{id}-{axis}"), start, step)
    })
}

/// What the player typed and dragged, by the id of the field.
#[derive(Clone, Default)]
pub struct Fields {
    texts: HashMap<String, String>,
    numbers: HashMap<String, f64>,
}

/// A text field as the playground shows it.
pub fn styled(theme: &Theme, field: Element) -> Element {
    field
        // Without a border of its own, a text field has the ring of any widget.
        .border(Border::none())
        .radius(CornerRadius::all(theme.corners.sm))
        .width(UiLength::Fill)
        .height(UiLength::Px(CONTROL_HEIGHT))
        .padding(EdgeInsets::symmetric(theme.spacing.md, theme.spacing.xs))
}

impl Fields {
    /// A field that holds `start` until the player changes it.
    pub fn text(&self, theme: &Theme, id: &str, start: &str, placeholder: &str) -> Element {
        let value = self.texts.get(id).map_or(start, String::as_str);
        let field = TextField::new(id, value).placeholder(placeholder);
        styled(theme, field.build())
    }

    pub fn number(&self, theme: &Theme, number: &Number) -> Element {
        let field = NumberField::new(&*number.id, self.now(number))
            .step(number.step)
            .min(number.least)
            .decimals(number.decimals())
            .min_decimals(number.min_decimals)
            .mixed(number.is_mixed);
        styled(theme, field.build())
    }

    /// The numbers of [`vector`] side by side, after the names of their axes.
    pub fn vector(&self, theme: &Theme, id: &str, numbers: &[Number]) -> Element {
        let values: Vec<_> = numbers.iter().map(|number| self.now(number)).collect();
        let first = &numbers[0];
        VectorField::new(id, &values)
            .step(first.step)
            .decimals(first.decimals())
            .min_decimals(first.min_decimals)
            .mixed(numbers.iter().map(|number| number.is_mixed))
            .build(theme)
            .width(UiLength::Fill)
            .height(UiLength::Px(CONTROL_HEIGHT))
    }

    /// What `number` is now.
    pub fn now(&self, number: &Number) -> f64 {
        self.numbers
            .get(&number.id)
            .copied()
            .unwrap_or(number.start)
    }

    /// What the player typed into the field `id`.
    pub fn value(&self, id: &str) -> &str {
        self.texts.get(id).map_or("", String::as_str)
    }

    pub fn set(&mut self, id: &str, value: &str) {
        self.texts.insert(id.to_owned(), value.to_owned());
    }

    /// Keeps what the player typed. Each number has its own
    /// [`update_number`](Self::update_number).
    pub fn update(&mut self, frame: &UiFrame) {
        for (id, response) in &frame.responses {
            if let Some(text) = &response.text {
                self.texts.insert(id.as_str().to_owned(), text.clone());
            }
        }
    }

    pub fn update_number(&mut self, frame: &UiFrame, number: &Number) -> Option<NumberChange> {
        let change = frame.number_change(&*number.id)?;
        self.apply(number, change);
        Some(change)
    }

    /// Changes `number` as another one was changed.
    pub fn apply(&mut self, number: &Number, change: NumberChange) {
        let value = match change {
            NumberChange::By(by) => self.now(number) + by,
            NumberChange::To(value) => value,
        };
        self.numbers
            .insert(number.id.clone(), value.max(number.least));
    }
}
