//! The single-line text field widget and the edits it takes from the keyboard.

use super::context::UiContext;
use super::element::Element;
use super::events::{UiKey, UiKeyboardEvent};
use super::geometry::{EdgeInsets, UiRect, UiSize};
use super::layout::LayoutNode;
use super::paint::{PaintCommand, FOCUS_COLOR};
use super::style::{Border, CornerRadius, Style, UiColor};
use super::text::UiFont;
use super::widgets::{ElementId, UiWidget};

const PLACEHOLDER_ALPHA: f32 = 0.45;

/// A single-line text field. The game builds it with the value it holds. A
/// click, Tab or [`InputState::focus_hud`](crate::input::InputState::focus_hud)
/// focuses it, and the keyboard edits a copy the runtime keeps until it
/// loses focus. The game reads that copy through
/// [`Input::hud_text`](crate::input::Input::hud_text) and stores it, so the
/// field shows the stored value again once it loses focus.
///
/// ```ignore
/// TextField::new("host-address", &self.address).placeholder("host:port").build()
/// ```
#[derive(Clone, Debug)]
pub struct TextField {
    id: ElementId,
    widget: TextFieldWidget,
}

impl TextField {
    pub fn new(id: impl Into<ElementId>, value: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            widget: TextFieldWidget {
                value: value.into(),
                placeholder: String::new(),
                max_chars: None,
                keep_focus_on_submit: false,
                font: UiFont::default(),
            },
        }
    }

    /// Text shown, dimmed, while the field is empty.
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.widget.placeholder = placeholder.into();
        self
    }

    /// The font of the value and the placeholder.
    pub fn font(mut self, font: UiFont) -> Self {
        self.widget.font = font;
        self
    }

    /// The most characters typing can make the value hold.
    pub fn max_chars(mut self, max_chars: usize) -> Self {
        self.widget.max_chars = Some(max_chars);
        self
    }

    /// Keeps the field focused when Enter submits it, as a chat does. In the
    /// next frame it starts over from the value the game builds it with, so a
    /// game that builds it empty after a submit clears it.
    pub fn keep_focus_on_submit(mut self) -> Self {
        self.widget.keep_focus_on_submit = true;
        self
    }

    /// The field as an element with a default look: a dark fill, a thin border
    /// and padding. Restyle it with the element's style methods.
    pub fn build(self) -> Element {
        Element::new(self.widget)
            .id(self.id)
            .padding(EdgeInsets::symmetric(10.0, 6.0))
            .background(UiColor::rgba(10, 12, 16, 200))
            .border(Border::solid(UiColor::rgba(255, 255, 255, 90), 1.0))
            .radius(CornerRadius::all(4.0))
            .clip(true)
    }
}

/// The widget of a [`TextField`]: the value the game built it with.
#[derive(Clone, Debug)]
pub struct TextFieldWidget {
    pub value: String,
    pub placeholder: String,
    pub max_chars: Option<usize>,
    pub keep_focus_on_submit: bool,
    pub font: UiFont,
}

impl UiWidget for TextFieldWidget {
    fn content_size(&self, _ui: &UiContext, style: &Style, max: UiSize) -> UiSize {
        UiSize::new(
            (240.0 - style.padding.horizontal()).clamp(0.0, max.width),
            style.font_size * 1.4,
        )
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        let opacity = node.style.opacity;
        let (value, caret) = match &node.text_edit {
            Some(edit) => (edit.value.as_str(), Some(edit.caret)),
            None => (self.value.as_str(), None),
        };
        let (text, color) = if value.is_empty() {
            (
                self.placeholder.clone(),
                node.style
                    .text_color
                    .with_alpha(opacity * PLACEHOLDER_ALPHA),
            )
        } else {
            (value.to_owned(), node.style.text_color.with_alpha(opacity))
        };
        commands.push(PaintCommand::TextField(TextFieldText {
            rect: node.content_rect,
            text,
            font: self.font,
            font_size: node.style.font_size,
            color,
            caret: caret.map(|caret| if value.is_empty() { 0 } else { caret }),
            caret_color: node.style.text_color.with_alpha(opacity),
        }));
    }

    fn border(&self, node: &LayoutNode) -> Border {
        if !node.focus_ring {
            return node.style.border;
        }
        Border {
            width: node.style.border.width.max(1.0),
            color: FOCUS_COLOR.with_alpha(node.style.opacity),
        }
    }

    fn text_field(&self) -> Option<&TextFieldWidget> {
        Some(self)
    }
}

/// A text field's text and caret for the backend to lay out. The backend
/// measures the caret's position and scrolls the text so the caret stays
/// inside `rect`.
#[derive(Clone, Debug, PartialEq)]
pub struct TextFieldText {
    pub rect: UiRect,
    pub text: String,
    pub font: UiFont,
    pub font_size: f32,
    pub color: UiColor,
    /// The caret's position in characters, while the field is focused.
    pub caret: Option<usize>,
    pub caret_color: UiColor,
}

/// The focused text field's value and caret, kept by the runtime between
/// frames.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextEditState {
    pub value: String,
    /// Position in characters, from `0` to the value's character count.
    pub caret: usize,
}

/// What a frame's keyboard events did to a text field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TextEditOutcome {
    pub changed: bool,
    pub submitted: bool,
    /// Whether Enter or Escape ended the edit.
    pub ended: bool,
}

impl TextEditState {
    /// Starts editing `value` with the caret at its end.
    pub fn new(value: &str) -> Self {
        Self {
            value: value.to_owned(),
            caret: value.chars().count(),
        }
    }

    /// Applies `events` in order. Enter submits and Escape cancels focus; the
    /// events after either are not the field's.
    pub(crate) fn apply(
        &mut self,
        events: &[UiKeyboardEvent],
        max_chars: Option<usize>,
    ) -> TextEditOutcome {
        let mut outcome = TextEditOutcome::default();
        let before = self.value.clone();
        for event in events {
            match event {
                UiKeyboardEvent::Text(text) => self.insert(text, max_chars),
                UiKeyboardEvent::Key(key) => match key {
                    UiKey::Backspace if self.caret > 0 => {
                        self.caret -= 1;
                        self.remove_at(self.caret);
                    }
                    UiKey::Delete if self.caret < self.len() => self.remove_at(self.caret),
                    UiKey::ArrowLeft => self.caret = self.caret.saturating_sub(1),
                    UiKey::ArrowRight => self.caret = (self.caret + 1).min(self.len()),
                    UiKey::Home => self.caret = 0,
                    UiKey::End => self.caret = self.len(),
                    UiKey::Enter => {
                        outcome.submitted = true;
                        outcome.ended = true;
                        break;
                    }
                    UiKey::Escape => {
                        outcome.ended = true;
                        break;
                    }
                    _ => {}
                },
            }
        }
        outcome.changed = self.value != before;
        outcome
    }

    fn len(&self) -> usize {
        self.value.chars().count()
    }

    fn byte_index(&self, caret: usize) -> usize {
        self.value
            .char_indices()
            .nth(caret)
            .map_or(self.value.len(), |(index, _)| index)
    }

    fn insert(&mut self, text: &str, max_chars: Option<usize>) {
        for character in text.chars().filter(|character| !character.is_control()) {
            if max_chars.is_some_and(|max| self.len() >= max) {
                return;
            }
            let index = self.byte_index(self.caret);
            self.value.insert(index, character);
            self.caret += 1;
        }
    }

    fn remove_at(&mut self, caret: usize) {
        let index = self.byte_index(caret);
        self.value.remove(index);
    }
}

#[cfg(test)]
mod tests;
