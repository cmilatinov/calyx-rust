//! Text fields: one that saves its value and one that sends it to a scrolling
//! log, as a chat does.

use calyx_engine::ui::{
    EdgeInsets, PointerEvents, ScrollArea, TextField, UiArena, UiFrame, UiLength, UiNodeHandle,
    Widget,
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

    fn build(&self, ui: &mut UiArena, _view: PageView) -> UiNodeHandle {
        let palette = Palette::default();
        let title = text(ui, "fields-title", "Text Fields", palette.title_text())
            .height(ui, UiLength::Px(36.0));
        let hint = text(
            ui,
            "fields-hint",
            "Click a field or press Tab to focus it. Escape releases focus.",
            palette.label_text(),
        )
        .height(ui, UiLength::Px(18.0));
        let name = TextField::new(NAME, &self.name)
            .placeholder("Your name")
            .max_chars(24)
            .build(ui)
            .width(ui, UiLength::Px(320.0));
        let saved = text(
            ui,
            "name-value",
            format!("Name: {}", self.name),
            palette.label_text(),
        )
        .height(ui, UiLength::Px(18.0));
        let chat = TextField::new(CHAT, &self.draft)
            .placeholder("Type a message and press Enter")
            .keep_focus_on_submit()
            .build(ui)
            .width(ui, UiLength::Px(320.0));
        let messages: Vec<_> = self
            .messages
            .iter()
            .enumerate()
            .map(|(index, message)| {
                text(
                    ui,
                    format!("message-{index}"),
                    message,
                    palette.label_text(),
                )
                .height(ui, UiLength::Px(18.0))
            })
            .collect();
        let log = ScrollArea::new("chat-log")
            .stick_to_end()
            .build(ui)
            .background(ui, palette.empty_bar)
            .padding(ui, EdgeInsets::all(8.0))
            .width(ui, UiLength::Px(320.0))
            .height(ui, UiLength::Px(110.0))
            .children(ui, messages);

        ui.column()
            .id(ui, "text-fields")
            .style(ui, palette.panel_style())
            .width(ui, UiLength::Px(480.0))
            .height(ui, UiLength::Px(362.0))
            .margin(ui, EdgeInsets::all(28.0))
            .pointer_events(ui, PointerEvents::None)
            .children(ui, [title, hint, name, saved, log, chat])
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
