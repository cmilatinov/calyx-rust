//! Text fields: one that saves its value and one that sends it to a scrolling
//! log, as a chat does.

use calyx_engine::ui::{
    column, EdgeInsets, Element, PointerEvents, ScrollArea, TextField, UiFrame, UiLength,
};

use super::{Page, PageView};
use crate::look::{text, Palette};

const NAME: &str = "name-field";
const CHAT: &str = "chat-field";

#[derive(Default)]
pub struct TextFields {
    name: String,
    draft: String,
    messages: Vec<String>,
}

impl Page for TextFields {
    fn title(&self) -> &'static str {
        "Text fields"
    }

    fn description(&self) -> &'static str {
        "Typing, selecting, copying and submitting."
    }

    fn icon(&self) -> &'static str {
        "field"
    }

    fn build(&self, _view: PageView) -> Element {
        let palette = Palette::default();
        let title =
            text("fields-title", "Text Fields", palette.title_text()).height(UiLength::Px(36.0));
        let hint = text(
            "fields-hint",
            "Click or press Tab to focus, Escape to leave. Drag or double-click to select.",
            palette.label_text(),
        )
        .height(UiLength::Px(18.0));
        let name = TextField::new(NAME, &self.name)
            .placeholder("Your name")
            .max_chars(24)
            .build()
            .width(UiLength::Px(320.0));
        let saved = text(
            "name-value",
            format!("Name: {}", self.name),
            palette.label_text(),
        )
        .height(UiLength::Px(18.0));
        let chat = TextField::new(CHAT, &self.draft)
            .placeholder("Type a message and press Enter")
            .keep_focus_on_submit()
            .build()
            .width(UiLength::Px(320.0));
        let messages: Vec<_> = self
            .messages
            .iter()
            .enumerate()
            .map(|(index, message)| {
                text(format!("message-{index}"), message, palette.label_text())
                    .height(UiLength::Px(18.0))
            })
            .collect();
        let log = ScrollArea::new("chat-log")
            .stick_to_end()
            .build()
            .background(palette.empty_bar)
            .padding(EdgeInsets::all(8.0))
            .width(UiLength::Px(320.0))
            .height(UiLength::Px(110.0))
            .children(messages);

        column()
            .id("text-fields")
            .tab_stop(false)
            .style(palette.panel_style())
            .width(UiLength::Px(480.0))
            .height(UiLength::Px(362.0))
            .margin(EdgeInsets::all(28.0))
            .pointer_events(PointerEvents::None)
            .children([title, hint, name, saved, log, chat])
    }

    fn update(&mut self, frame: &UiFrame) {
        if let Some(name) = frame.text(NAME) {
            self.name = name.to_owned();
        }
        if let Some(draft) = frame.text(CHAT) {
            self.draft = draft.to_owned();
        }
        if frame.submitted(CHAT) && !self.draft.is_empty() {
            self.messages.push(std::mem::take(&mut self.draft));
        }
    }
}
