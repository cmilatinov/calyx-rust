//! The playground's pages. To add one, write its file under `pages/`, declare
//! the module here and add it to [`all`].

mod animations;
mod arranging;
mod controls;
mod dashboard;
mod dialogs;
mod field_parts;
mod menus;
mod pointer_events;
mod sizing;
mod text;
mod text_fields;
mod themes;
mod transitions;
mod widgets;

use calyx_ui::{Element, Theme, UiFrame, UiSize};

/// One page of the playground. It keeps its own state between frames.
pub trait Page {
    /// The label of the page's button.
    fn title(&self) -> &'static str;

    /// The design system the playground has while the page is on screen.
    fn theme(&self) -> Theme {
        Theme::default()
    }

    fn build(&self, view: PageView) -> Element;

    /// Reads the clicks and text of the frame the page was just built for.
    fn update(&mut self, _frame: &UiFrame) {}

    /// The size the page asks the window to have.
    fn window_size(&self) -> Option<UiSize> {
        None
    }
}

/// What a page is built for.
#[derive(Clone, Copy)]
pub struct PageView {
    /// The space under the page buttons, in units of the page's theme.
    pub size: UiSize,
    /// Seconds since the playground started.
    pub time: f32,
}

/// Every page, in the order of their buttons.
pub fn all() -> Vec<Box<dyn Page>> {
    vec![
        Box::new(dashboard::Dashboard::default()),
        Box::new(sizing::Sizing::default()),
        Box::new(arranging::Arranging::default()),
        Box::new(text::Text),
        Box::new(text_fields::TextFields::default()),
        Box::new(field_parts::FieldParts::default()),
        Box::new(menus::Menus::default()),
        Box::new(pointer_events::PointerEventsPage::default()),
        Box::new(themes::Themes::default()),
        Box::new(widgets::Widgets::default()),
        Box::new(controls::Controls::default()),
        Box::new(dialogs::Dialogs::default()),
        Box::new(transitions::Transitions::default()),
        Box::new(animations::Animations::default()),
    ]
}
