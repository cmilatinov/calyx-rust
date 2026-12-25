//! A sample of text fields that keep what the player typed, and of numbers that
//! change while the pointer drags them sideways. A click makes a number a text
//! field, which takes only numbers.

use std::collections::HashMap;

use calyx_ui::{
    row, text, AlignItems, Anchor, Border, CornerRadius, EdgeInsets, Element, TextField, Theme,
    UiCursor, UiFrame, UiKey, UiKeyboardEvent, UiLength,
};

use crate::design::{AXES, CONTROL_HEIGHT};
use crate::pages::Held;

/// How wide the name of an axis is, so that the numbers after them line up.
const AXIS_WIDTH: f32 = 9.0;
/// How far the pointer goes before a press on a number is no click.
const CLICK_SLOP: f32 = 3.0;
/// How many steps the stick of a gamepad takes in a second.
const STEPS_PER_SECOND: f32 = 30.0;

/// A number the player can change.
#[derive(Clone)]
pub struct Number {
    id: String,
    /// What it is until the player changes it.
    start: &'static str,
    /// How much it changes over one unit of the view.
    step: f32,
    least: f32,
    is_mixed: bool,
}

impl Number {
    pub fn new(id: impl Into<String>, start: &'static str, step: f32) -> Self {
        Self {
            id: id.into(),
            start,
            step,
            least: f32::NEG_INFINITY,
            is_mixed: false,
        }
    }

    pub fn at_least(self, least: f32) -> Self {
        Self { least, ..self }
    }

    /// Shows a dash, as the number stands for several that differ.
    pub fn mixed(self, is_mixed: bool) -> Self {
        Self { is_mixed, ..self }
    }

    fn edit_id(&self) -> String {
        format!("{}:edit", self.id)
    }

    /// `value` with the digits that a step has, or one more when it `is_fine`.
    fn written(&self, value: f32, is_fine: bool) -> String {
        // A whole number has no finer steps. The little less keeps a rounding error of
        // the logarithm from adding a digit.
        let digits = (-self.step.log10() - 0.001).ceil().max(0.0) as usize;
        let digits = digits + (is_fine && digits > 0) as usize;
        let shift = 10.0_f32.powi(digits as i32);
        // Adding zero turns -0 into 0.
        let value = (value.max(self.least) * shift).round() / shift + 0.0;
        let mut value = format!("{value:.digits$}");
        while value.contains('.') && value.ends_with('0') && !value.ends_with(".0") {
            value.pop();
        }
        value
    }
}

/// The numbers of the three axes.
pub fn vector(id: &str, start: [&'static str; 3], step: f32) -> [Number; 3] {
    let mut start = start.into_iter();
    AXES.map(|(axis, _)| {
        Number::new(
            format!("{id}:{axis}"),
            start.next().unwrap_or_default(),
            step,
        )
    })
}

/// What the player did to a number.
#[derive(Clone, Copy)]
pub enum Change {
    By(f32),
    To(f32),
}

/// The number that is a text field for now.
struct Edit {
    id: String,
    draft: String,
    had_focus: bool,
}

/// What the player typed and dragged, by the id of the field.
#[derive(Default)]
pub struct Fields {
    values: HashMap<String, String>,
    held: Held,
    edit: Option<Edit>,
    /// The number the pointer holds, and how far the pointer went with it.
    pressed: Option<(String, f32)>,
    /// The number that changes now, with digits that do not show.
    exact: Option<(String, f32)>,
    /// What gets focus next.
    focus: Option<String>,
}

/// A copy has the values, and nothing the player is in the middle of.
impl Clone for Fields {
    fn clone(&self) -> Self {
        Self {
            values: self.values.clone(),
            ..Self::default()
        }
    }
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
        let value = self.values.get(id).map_or(start, String::as_str);
        let field = TextField::new(id, value).placeholder(placeholder);
        styled(theme, field.build())
    }

    pub fn number(&self, theme: &Theme, number: &Number) -> Element {
        self.number_after(theme, number, None)
    }

    /// The field of `number`, with `name` in front of the number.
    fn number_after(&self, theme: &Theme, number: &Number, name: Option<Element>) -> Element {
        let gap = theme.spacing.sm;
        let edit = self.edit.as_ref().filter(|edit| edit.id == number.id);
        if let Some(edit) = edit {
            let mut field = TextField::new(number.edit_id(), &edit.draft).placeholder("0");
            if let Some(name) = name {
                field = field.leading(name);
            }
            return styled(theme, field.build()).gap(gap);
        }
        let value = if number.is_mixed {
            "-"
        } else {
            self.shown(number)
        };
        let value = text(value).text_anchor(Anchor::CenterLeft);
        let field = match name {
            Some(name) => row()
                .align_items(AlignItems::Center)
                .gap(gap)
                .children([name, value]),
            None => value,
        };
        let field = field
            .id(&*number.id)
            .cursor(UiCursor::ResizeHorizontal)
            .look(theme.text_field);
        styled(theme, field)
    }

    /// Three numbers side by side, after the names of their axes.
    pub fn vector(&self, theme: &Theme, numbers: &[Number]) -> Element {
        let spacing = theme.spacing;
        let fields = numbers.iter().zip(AXES).map(|(number, (axis, color))| {
            let name = text(axis)
                .text_color(color)
                .width(UiLength::Px(AXIS_WIDTH))
                .flex_shrink(0.0);
            self.number_after(theme, number, Some(name))
                .flex_basis(UiLength::Px(0.0))
                .padding(EdgeInsets {
                    right: spacing.xs,
                    ..EdgeInsets::symmetric(spacing.md, spacing.xs)
                })
        });
        row().width(UiLength::Fill).gap(spacing.xs).children(fields)
    }

    /// `number` as it is written now.
    pub fn shown(&self, number: &Number) -> &str {
        self.values
            .get(&number.id)
            .map_or(number.start, String::as_str)
    }

    /// What the player typed into the field `id`.
    pub fn value(&self, id: &str) -> &str {
        self.values.get(id).map_or("", String::as_str)
    }

    pub fn set(&mut self, id: &str, value: &str) {
        self.values.insert(id.to_owned(), value.to_owned());
    }

    pub fn hold(&mut self, held: Held) {
        self.held = held;
    }

    /// Keeps what the player typed. Each number has its own
    /// [`update_number`](Self::update_number).
    pub fn update(&mut self, frame: &UiFrame) {
        for (id, response) in &frame.responses {
            if let Some(text) = &response.text {
                self.values.insert(id.as_str().to_owned(), text.clone());
            }
        }
    }

    pub fn update_number(&mut self, frame: &UiFrame, number: &Number) -> Option<Change> {
        let is_edited = self.edit.as_ref().is_some_and(|edit| edit.id == number.id);
        let change = if is_edited {
            self.typed(frame, number)
        } else {
            self.dragged(frame, number)
        }?;
        self.apply(number, change);
        Some(change)
    }

    /// Changes `number` as another one was changed.
    pub fn apply(&mut self, number: &Number, change: Change) {
        let value = match change {
            Change::By(by) => self.current(number) + by,
            Change::To(value) => value,
        };
        // It keeps a digit more than a step has, which a fine step may have set.
        self.values
            .insert(number.id.clone(), number.written(value, true));
    }

    fn current(&self, number: &Number) -> f32 {
        self.shown(number).parse().unwrap_or(0.0)
    }

    fn typed(&mut self, frame: &UiFrame, number: &Number) -> Option<Change> {
        let id = number.edit_id();
        let edit = self.edit.as_mut()?;
        let mut change = None;
        if let Some(text) = frame.text(&*id) {
            if text != edit.draft {
                edit.draft = text.to_owned();
                // A very large number is not finite any more once it is rounded.
                let is_finite = |value: &f32| {
                    let written = number.written(*value, true).parse();
                    written.is_ok_and(f32::is_finite)
                };
                change = text.parse().ok().filter(is_finite).map(Change::To);
            }
        }
        let has_focus = frame.response(&*id).focused;
        let is_sent = frame.submitted(&*id);
        if is_sent {
            self.focus = Some(number.id.clone());
        }
        if is_sent || edit.had_focus && !has_focus {
            self.edit = None;
        } else {
            edit.had_focus = has_focus;
        }
        change
    }

    fn dragged(&mut self, frame: &UiFrame, number: &Number) -> Option<Change> {
        let response = frame.response(&*number.id);
        let held = self.held;
        let is_own = |(id, _): &(String, f32)| *id == number.id;
        let mut travelled = self.pressed.take_if(|pressed| is_own(pressed));
        if response.pressed {
            let (_, far) = travelled.get_or_insert((number.id.clone(), 0.0));
            *far += held.moved.abs();
        }
        let is_drag = travelled
            .as_ref()
            .is_some_and(|(_, far)| *far >= CLICK_SLOP);
        if response.clicked && !is_drag {
            self.edit = Some(Edit {
                id: number.id.clone(),
                draft: self.shown(number).to_owned(),
                had_focus: false,
            });
            self.focus = Some(number.edit_id());
            return None;
        }
        let mut steps = 0.0;
        if response.pressed {
            self.pressed = travelled;
            if is_drag {
                steps += held.moved;
            }
        }
        if response.focus_visible {
            steps += held.turned * STEPS_PER_SECOND;
            for event in &response.keyboard {
                // Shift makes these ten times smaller too.
                steps += match event {
                    UiKeyboardEvent::Key(UiKey::ArrowRight | UiKey::ShiftArrowRight) => 1.0,
                    UiKeyboardEvent::Key(UiKey::ArrowLeft | UiKey::ShiftArrowLeft) => -1.0,
                    _ => 0.0,
                };
            }
        }
        let exact = self.exact.take_if(|exact| is_own(exact));
        let before = self.current(number);
        let mut value = exact.map_or(before, |(_, value)| value);
        if steps == 0.0 {
            // The rest of a step waits while the pointer rests.
            if response.pressed {
                self.exact = Some((number.id.clone(), value));
            }
            return None;
        }
        let share = if held.extends { 0.1 } else { 1.0 };
        value = (value + steps * share * number.step).max(number.least);
        self.exact = Some((number.id.clone(), value));
        let after = number.written(value, held.extends).parse().unwrap_or(value);
        (after != before).then_some(Change::By(after - before))
    }

    /// The element that is to have focus, once.
    pub fn take_focus(&mut self) -> Option<String> {
        self.focus.take()
    }
}
