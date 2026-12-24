//! The single-line text field widget and the edits it takes from the keyboard.

use std::ops::Range;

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
const SELECTION_COLOR: UiColor = UiColor::rgba(80, 140, 255, 130);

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
        let edit = node.text_edit.as_ref();
        let value = edit.map_or(self.value.as_str(), |edit| edit.value.as_str());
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
            scroll: edit.map_or(0.0, |edit| edit.scroll),
            selection: edit.map_or(0..0, TextEditState::selection),
            selection_color: SELECTION_COLOR.with_alpha(opacity),
            caret: edit.map(|edit| edit.caret),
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

/// A text field's text, selection and caret for the backend to lay out.
#[derive(Clone, Debug, PartialEq)]
pub struct TextFieldText {
    pub rect: UiRect,
    pub text: String,
    pub font: UiFont,
    pub font_size: f32,
    pub color: UiColor,
    /// How far the text is moved left, in points, to keep the caret inside
    /// `rect`.
    pub scroll: f32,
    /// The selected characters, empty when nothing is selected.
    pub selection: Range<usize>,
    pub selection_color: UiColor,
    /// The caret's position in characters, while the field is focused.
    pub caret: Option<usize>,
    pub caret_color: UiColor,
}

/// The focused text field's value, caret and selection, kept by the runtime
/// between frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextEditState {
    pub value: String,
    /// Position in characters, from `0` to the value's character count.
    pub caret: usize,
    /// The end of the selection that stays while the caret moves, in
    /// characters. Nothing is selected when it is where the caret is.
    pub anchor: usize,
    /// How far the text is moved left, in points.
    pub scroll: f32,
}

/// What a frame's keyboard events did to a text field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TextEditOutcome {
    pub changed: bool,
    pub submitted: bool,
    /// Whether Enter or Escape ended the edit.
    pub ended: bool,
    /// The text copied or cut.
    pub copied: Option<String>,
}

impl TextEditState {
    /// Starts editing `value` with the caret at its end.
    pub fn new(value: &str) -> Self {
        let end = value.chars().count();
        Self {
            value: value.to_owned(),
            caret: end,
            anchor: end,
            scroll: 0.0,
        }
    }

    /// The selected characters, empty when nothing is selected.
    pub fn selection(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    /// Moves the caret and selects nothing.
    pub(crate) fn place_caret(&mut self, caret: usize) {
        self.caret = caret;
        self.anchor = caret;
    }

    /// Selects the word at `caret`, or the spaces or the punctuation there
    /// when no word touches it.
    pub(crate) fn select_word(&mut self, caret: usize) {
        #[derive(Clone, Copy, PartialEq)]
        enum Kind {
            Word,
            Space,
            Other,
        }
        let kinds: Vec<_> = self
            .value
            .chars()
            .map(|character| match character {
                _ if character.is_alphanumeric() || character == '_' => Kind::Word,
                _ if character.is_whitespace() => Kind::Space,
                _ => Kind::Other,
            })
            .collect();
        let (before, after) = kinds.split_at(caret.min(kinds.len()));
        let mut touching = after.first().into_iter().chain(before.last()).copied();
        let Some(nearest) = touching.next() else {
            return;
        };
        let kind = if touching.next() == Some(Kind::Word) {
            Kind::Word
        } else {
            nearest
        };
        let same = |other: &&Kind| **other == kind;
        self.anchor = before.len() - before.iter().rev().take_while(same).count();
        self.caret = before.len() + after.iter().take_while(same).count();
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
                    // With nothing selected, these select the character they
                    // remove.
                    UiKey::Backspace => {
                        if self.selection().is_empty() {
                            self.caret = self.caret.saturating_sub(1);
                        }
                        self.replace_selection("");
                    }
                    UiKey::Delete => {
                        if self.selection().is_empty() {
                            self.caret = (self.caret + 1).min(self.len());
                        }
                        self.replace_selection("");
                    }
                    // Without Shift, a selection ends at the side the key
                    // points to.
                    UiKey::ArrowLeft if !self.selection().is_empty() => {
                        self.place_caret(self.selection().start);
                    }
                    UiKey::ArrowRight if !self.selection().is_empty() => {
                        self.place_caret(self.selection().end);
                    }
                    UiKey::ArrowLeft => self.place_caret(self.caret.saturating_sub(1)),
                    UiKey::ArrowRight => self.place_caret((self.caret + 1).min(self.len())),
                    UiKey::Home => self.place_caret(0),
                    UiKey::End => self.place_caret(self.len()),
                    UiKey::ShiftArrowLeft => self.caret = self.caret.saturating_sub(1),
                    UiKey::ShiftArrowRight => self.caret = (self.caret + 1).min(self.len()),
                    UiKey::ShiftHome => self.caret = 0,
                    UiKey::ShiftEnd => self.caret = self.len(),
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
                UiKeyboardEvent::SelectAll => {
                    self.anchor = 0;
                    self.caret = self.len();
                }
                UiKeyboardEvent::Copy | UiKeyboardEvent::Cut => {
                    let selected = &self.value[self.selected_bytes()];
                    if !selected.is_empty() {
                        outcome.copied = Some(selected.to_owned());
                        if *event == UiKeyboardEvent::Cut {
                            self.replace_selection("");
                        }
                    }
                }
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

    fn selected_bytes(&self) -> Range<usize> {
        let selection = self.selection();
        self.byte_index(selection.start)..self.byte_index(selection.end)
    }

    /// Puts what `max_chars` leaves room for in place of the selection. Text
    /// without a character a field can hold changes nothing.
    fn insert(&mut self, text: &str, max_chars: Option<usize>) {
        let kept = self.len() - self.selection().len();
        let room = max_chars.map_or(usize::MAX, |max| max.saturating_sub(kept));
        let mut characters = text
            .chars()
            .filter(|character| !character.is_control())
            .peekable();
        if characters.peek().is_some() {
            self.replace_selection(&characters.take(room).collect::<String>());
        }
    }

    /// Puts `text` in place of the selection and the caret after it.
    fn replace_selection(&mut self, text: &str) {
        let start = self.selection().start;
        self.value.replace_range(self.selected_bytes(), text);
        self.place_caret(start + text.chars().count());
    }
}

#[cfg(test)]
mod tests;
