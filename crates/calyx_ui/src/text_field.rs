//! The single-line text field widget and the edits it takes from the keyboard.

use std::ops::Range;

use super::context::UiContext;
use super::element::{container, Element};
use super::events::{UiKey, UiKeyboardEvent};
use super::geometry::{UiRect, UiSize};
use super::layout::LayoutNode;
use super::paint::PaintCommand;
use super::style::{Style, UiColor, UiLength};
use super::text::UiFont;
use super::theme::WidgetKind;
use super::widgets::{ElementId, UiLayoutKind, UiWidget};

pub(super) const PLACEHOLDER_ALPHA: f32 = 0.45;
/// How far right of the caret the placeholder starts, in font sizes, so that the caret
/// does not touch its first letter.
const PLACEHOLDER_INDENT: f32 = 0.18;

/// A single-line text field. The game builds it with the value it holds. A
/// click, Tab or `InputState::focus_hud`
/// focuses it, and the keyboard edits a copy the runtime keeps until it
/// loses focus. The game reads that copy through
/// `Input::hud_text` and stores it, so the
/// field shows the stored value again once it loses focus.
///
/// ```ignore
/// TextField::new("host-address", &self.address).placeholder("host:port").build()
/// ```
pub struct TextField {
    id: ElementId,
    widget: TextFieldWidget,
    font: Option<UiFont>,
    leading: Option<Element>,
    trailing: Option<Element>,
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
                single_value: false,
                text_child: None,
            },
            font: None,
            leading: None,
            trailing: None,
        }
    }

    /// Text shown, dimmed, while the field is empty.
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.widget.placeholder = placeholder.into();
        self
    }

    /// The font of the value and the placeholder, in place of the theme's.
    pub fn font(mut self, font: UiFont) -> Self {
        self.font = Some(font);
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

    /// Goes inside the box before the text, such as an icon or a label. A press
    /// on it focuses the text, unless it has an id and takes the press itself, as
    /// a button does.
    ///
    /// ```ignore
    /// TextField::new("search", &self.search)
    ///     .leading(image("icons/search").width(UiLength::Px(16.0)).height(UiLength::Px(16.0)))
    ///     .trailing(icon_button("icons/close").id("search-clear"))
    ///     .build()
    /// ```
    pub fn leading(mut self, part: Element) -> Self {
        self.leading = Some(part);
        self
    }

    /// Goes inside the box after the text, as [`leading`](Self::leading) does
    /// before it.
    pub fn trailing(mut self, part: Element) -> Self {
        self.trailing = Some(part);
        self
    }

    /// Makes the text one value, such as a number: focus selects all of it, and
    /// Escape drops what was typed.
    pub(super) fn single_value(mut self) -> Self {
        self.widget.single_value = true;
        self
    }

    /// The field as an element with the look the theme has for text fields.
    /// Restyle it with the element's style methods.
    pub fn build(self) -> Element {
        self.build_as(WidgetKind::TextField, |widget| widget)
    }

    /// The field as an element of `kind` with the widget that `wrap` makes of its own.
    pub(super) fn build_as<W: UiWidget>(
        mut self,
        kind: WidgetKind,
        wrap: impl FnOnce(TextFieldWidget) -> W,
    ) -> Element {
        let has_parts = self.leading.is_some() || self.trailing.is_some();
        self.widget.text_child = has_parts.then_some(usize::from(self.leading.is_some()));
        let mut field = Element::new(wrap(self.widget)).kind(kind).id(self.id);
        field.style.font = self.font;
        if has_parts {
            let text = container().width(UiLength::Fill).height(UiLength::Fill);
            field = field
                .children(self.leading)
                .child(text)
                .children(self.trailing);
        }
        field
    }
}

/// The widget of a [`TextField`]: the value the game built it with.
#[derive(Clone, Debug)]
pub struct TextFieldWidget {
    pub value: String,
    pub placeholder: String,
    pub max_chars: Option<usize>,
    pub keep_focus_on_submit: bool,
    /// Whether the text is one value; see [`TextField::single_value`].
    pub(super) single_value: bool,
    /// The child that keeps the place of the text between the parts, when the
    /// field has any.
    text_child: Option<usize>,
}

impl TextFieldWidget {
    /// Where the text of the field `node` lies.
    pub(super) fn text_rect(&self, node: &LayoutNode) -> UiRect {
        let child = self.text_child.and_then(|index| node.children.get(index));
        child.map_or(node.content_rect, |text| text.rect)
    }
}

impl UiWidget for TextFieldWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        match self.text_child {
            Some(_) => UiLayoutKind::Row,
            None => UiLayoutKind::Leaf,
        }
    }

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
        let text_color = node.style.text_color;
        let (text, color, indent) = if value.is_empty() {
            let color = text_color.with_alpha(opacity * PLACEHOLDER_ALPHA);
            let indent = PLACEHOLDER_INDENT * node.style.font_size;
            (self.placeholder.clone(), color, indent)
        } else {
            (value.to_owned(), text_color.with_alpha(opacity), 0.0)
        };
        let rect = self.text_rect(node);
        commands.push(PaintCommand::PushClip(rect));
        commands.push(PaintCommand::TextField(TextFieldText {
            rect,
            text,
            font: node.style.font,
            font_size: node.style.font_size,
            color,
            indent,
            scroll: edit.map_or(0.0, |edit| edit.scroll),
            selection: edit.map_or(0..0, TextEditState::selection),
            selection_color: node.selection_color.with_alpha(opacity),
            caret: edit.map(|edit| edit.caret),
            caret_color: node.style.text_color.with_alpha(opacity),
        }));
        commands.push(PaintCommand::PopClip);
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
    /// How far right of its usual place the text is painted, in points. The caret and
    /// the selection stay where they are.
    pub indent: f32,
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
    /// How far the text is moved left, in units of the HUD.
    pub scroll: f32,
}

/// What a character counts as when the caret moves by words.
#[derive(Clone, Copy, PartialEq)]
enum CharacterKind {
    Word,
    Space,
    Other,
}

impl CharacterKind {
    fn of(character: char) -> Self {
        match character {
            _ if character.is_alphanumeric() || character == '_' => Self::Word,
            _ if character.is_whitespace() => Self::Space,
            _ => Self::Other,
        }
    }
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

    /// Selects everything, with the caret at the end.
    pub(crate) fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.len();
    }

    /// Moves the caret and selects nothing.
    pub(crate) fn place_caret(&mut self, caret: usize) {
        self.caret = caret;
        self.anchor = caret;
    }

    /// Selects the word at `caret`, or the spaces or the punctuation there
    /// when no word touches it.
    pub(crate) fn select_word(&mut self, caret: usize) {
        let kinds = self.kinds();
        let (before, after) = kinds.split_at(caret.min(kinds.len()));
        let mut touching = after.first().into_iter().chain(before.last()).copied();
        let Some(nearest) = touching.next() else {
            return;
        };
        let kind = if touching.next() == Some(CharacterKind::Word) {
            CharacterKind::Word
        } else {
            nearest
        };
        let same = |other: &&CharacterKind| **other == kind;
        self.anchor = before.len() - before.iter().rev().take_while(same).count();
        self.caret = before.len() + after.iter().take_while(same).count();
    }

    fn kinds(&self) -> Vec<CharacterKind> {
        self.value.chars().map(CharacterKind::of).collect()
    }

    /// The start of the word before the caret, or of the punctuation there.
    fn word_before(&self) -> usize {
        let kinds = self.kinds();
        let mut before = kinds[..self.caret].iter().rev().copied().peekable();
        while before.next_if_eq(&CharacterKind::Space).is_some() {}
        if let Some(kind) = before.next() {
            while before.next_if_eq(&kind).is_some() {}
        }
        before.count()
    }

    /// The start of the word after the one the caret is in, or of the
    /// punctuation there.
    fn word_after(&self) -> usize {
        let kinds = self.kinds();
        let mut after = kinds[self.caret..].iter().copied().peekable();
        if let Some(kind) = after.next_if(|kind| *kind != CharacterKind::Space) {
            while after.next_if_eq(&kind).is_some() {}
        }
        while after.next_if_eq(&CharacterKind::Space).is_some() {}
        kinds.len() - after.count()
    }

    /// Removes the selection, or what is between the caret and `to` without one.
    fn remove(&mut self, to: usize) {
        if self.selection().is_empty() {
            self.caret = to;
        }
        self.replace_selection("");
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
                    UiKey::Backspace => self.remove(self.caret.saturating_sub(1)),
                    UiKey::Delete => self.remove((self.caret + 1).min(self.len())),
                    UiKey::CtrlBackspace => self.remove(self.word_before()),
                    UiKey::CtrlDelete => self.remove(self.word_after()),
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
                    UiKey::CtrlArrowLeft => self.place_caret(self.word_before()),
                    UiKey::CtrlArrowRight => self.place_caret(self.word_after()),
                    UiKey::CtrlShiftArrowLeft => self.caret = self.word_before(),
                    UiKey::CtrlShiftArrowRight => self.caret = self.word_after(),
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
                UiKeyboardEvent::SelectAll => self.select_all(),
                UiKeyboardEvent::Copy | UiKeyboardEvent::Cut => {
                    let selected = &self.value[self.selected_bytes()];
                    if !selected.is_empty() {
                        outcome.copied = Some(selected.to_owned());
                        if *event == UiKeyboardEvent::Cut {
                            self.replace_selection("");
                        }
                    }
                }
                // The runtime keeps the values these go back and forth between.
                UiKeyboardEvent::Undo | UiKeyboardEvent::Redo => {}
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
