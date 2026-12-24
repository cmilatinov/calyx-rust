//! A sample of text and number fields that keep what the player typed. A number
//! field takes only numbers: it goes back to the last one when it loses focus.

use std::collections::HashMap;

use calyx_engine::ui::{
    stack, Anchor, Border, EdgeInsets, Element, PointerEvents, TextField, Theme, UiFrame, UiLength,
    UiPoint,
};

use crate::design::{quiet, CONTROL_HEIGHT};

/// What the ids of number fields start with.
const NUMBER: &str = "number:";
/// How far the number starts after the name of its axis.
const AXIS_WIDTH: f32 = 15.0;

/// What the player typed, by the id of the field.
#[derive(Clone, Default)]
pub struct Fields(HashMap<String, String>);

impl Fields {
    /// A field that holds `start` until the player changes it.
    pub fn text(&self, theme: &Theme, id: &str, start: &str, placeholder: &str) -> Element {
        let value = self.0.get(id).map_or(start, String::as_str);
        TextField::new(id, value)
            .placeholder(placeholder)
            .build()
            // Without a border of its own, the field has the ring of any widget.
            .border(Border::none())
            .width(UiLength::Fill)
            .height(UiLength::Px(CONTROL_HEIGHT))
            .padding(EdgeInsets::symmetric(theme.spacing.md, theme.spacing.xs))
    }

    /// A number, after the name of its axis when it has one.
    pub fn number(&self, theme: &Theme, id: &str, axis: Option<&str>, start: &str) -> Element {
        let field = self.text(theme, &format!("{NUMBER}{id}"), start, "0");
        let Some(axis) = axis else {
            return field;
        };
        let spacing = theme.spacing;
        let name = quiet(theme, axis)
            .anchor(Anchor::CenterLeft)
            .offset(UiPoint::new(spacing.md, 0.0))
            .pointer_events(PointerEvents::None);
        stack().width(UiLength::Fill).children([
            field.padding(EdgeInsets {
                left: spacing.md + AXIS_WIDTH,
                right: spacing.xs,
                ..EdgeInsets::symmetric(0.0, spacing.xs)
            }),
            name,
        ])
    }

    /// Three numbers side by side.
    pub fn vector(&self, theme: &Theme, id: &str, start: [&str; 3]) -> Element {
        let axes = ["X", "Y", "Z"].into_iter().zip(start);
        calyx_engine::ui::row()
            .width(UiLength::Fill)
            .gap(theme.spacing.xs)
            .children(axes.map(|(axis, start)| {
                self.number(theme, &format!("{id}:{axis}"), Some(axis), start)
                    .flex_basis(UiLength::Px(0.0))
            }))
    }

    /// What the player typed into the field `id`.
    pub fn value(&self, id: &str) -> &str {
        self.0.get(id).map_or("", String::as_str)
    }

    pub fn set(&mut self, id: &str, value: &str) {
        self.0.insert(id.to_owned(), value.to_owned());
    }

    pub fn update(&mut self, frame: &UiFrame) {
        for (id, response) in &frame.responses {
            let Some(text) = &response.text else {
                continue;
            };
            if !id.as_str().starts_with(NUMBER) || text.parse::<f32>().is_ok() {
                self.0.insert(id.as_str().to_owned(), text.clone());
            }
        }
    }
}
