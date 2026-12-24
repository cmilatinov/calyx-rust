//! The playground's pages. To add one, write its file under `pages/`, declare
//! the module here and add it to [`all`].

mod arranging;
mod controls;
mod dialogs;
mod overview;
mod planned;
mod pointer_events;
mod sizing;
mod text;
mod text_fields;
mod themes;
mod transitions;
mod widgets;

use calyx_engine::ui::{column, EdgeInsets, Element, ScrollArea, Theme, UiFrame, UiLength, UiSize};

use crate::app::PAGE_MARGIN;
use crate::design;
use planned::Planned;

/// One page of the playground. It keeps its own state between frames.
pub trait Page {
    fn title(&self) -> &'static str;

    /// One sentence under the title.
    fn description(&self) -> &'static str;

    /// The name of the page's icon in `icons.rs`.
    fn icon(&self) -> &'static str;

    /// The design system the playground has while the page is on screen.
    fn theme(&self) -> Theme {
        design::theme()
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
pub struct PageView<'a> {
    /// The space under the page's title, in units of the page's theme.
    pub size: UiSize,
    /// Seconds since the playground started.
    pub time: f32,
    pub theme: &'a Theme,
    /// The title of the page.
    pub title: &'static str,
}

impl PageView<'_> {
    /// The width of what [`PageView::body`] holds.
    pub fn content_width(&self) -> f32 {
        self.size.width - 2.0 * PAGE_MARGIN
    }

    /// The content of a page, which scrolls when the view is too low for it.
    pub fn body(&self, children: impl IntoIterator<Item = Element>) -> Element {
        // The scrollbar lies over the right edge of the area, beside the content.
        let beside = self.theme.spacing.sm;
        let content = column()
            .width(UiLength::Fill)
            .padding(EdgeInsets {
                right: PAGE_MARGIN - beside,
                bottom: self.theme.spacing.xl,
                ..EdgeInsets::ZERO
            })
            .gap(self.theme.spacing.lg)
            .children(children);
        ScrollArea::new(format!("body:{}", self.title))
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .padding(EdgeInsets {
                left: PAGE_MARGIN,
                right: beside,
                ..EdgeInsets::ZERO
            })
            .child(content)
    }
}

/// A page and the subject it is listed under.
pub struct Entry {
    pub group: &'static str,
    pub page: Box<dyn Page>,
}

/// Every page, in the order of the navigation.
pub fn all() -> Vec<Entry> {
    fn entry(group: &'static str, page: impl Page + 'static) -> Entry {
        let page = Box::new(page);
        Entry { group, page }
    }
    vec![
        entry("Start", overview::Overview::default()),
        entry(
            "Start",
            Planned {
                title: "Game screen",
                description: "A match in progress that uses everything here at once.",
                icon: "game",
            },
        ),
        entry("Style", themes::Themes::default()),
        entry("Style", text::Text),
        entry("Layout", arranging::Arranging::default()),
        entry("Layout", sizing::Sizing::default()),
        entry(
            "Layout",
            Planned {
                title: "Scroll areas",
                description: "Content higher than its space, with the wheel, a bar and focus.",
                icon: "scroll",
            },
        ),
        entry("Widgets", controls::Controls::default()),
        entry("Widgets", text_fields::TextFields::default()),
        entry("Widgets", widgets::Widgets::default()),
        entry("Widgets", dialogs::Dialogs::default()),
        entry(
            "Input and motion",
            pointer_events::PointerEventsPage::default(),
        ),
        entry(
            "Input and motion",
            Planned {
                title: "Focus",
                description: "Moving around with the keyboard and a gamepad.",
                icon: "focus",
            },
        ),
        entry("Input and motion", transitions::Transitions::default()),
    ]
}
