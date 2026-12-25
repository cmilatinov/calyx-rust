//! The playground's pages. To add one, write its file under `pages/`, declare
//! the module here and add it to [`all`].

mod animation;
mod controls;
mod dialogs;
mod editor;
mod focus;
mod game;
mod layouts;
mod lists;
mod pointer_events;
mod samples;
mod scroll_areas;
mod text;
mod text_fields;
mod themes;

use calyx_ui::{
    column, row, AlignItems, EdgeInsets, Element, ScrollArea, Theme, UiFrame, UiLength, UiSize,
};

use crate::design::{self, caption, key_cap, quiet, strong};

/// One page of the playground. It keeps its own state between frames.
pub trait Page {
    fn title(&self) -> &'static str;

    /// One sentence for the bar at the top.
    fn description(&self) -> &'static str;

    /// The design system the playground has in a view of size `view` while the
    /// page is on screen.
    fn theme(&self, view: UiSize) -> Theme {
        design::theme(view)
    }

    /// What the button that opens the menu of pages says.
    fn heading(&self, theme: &Theme) -> Element {
        strong(theme, self.title())
    }

    /// The middle and the end of the bar at the top.
    fn bar(&self, view: PageView) -> [Element; 2] {
        let theme = view.theme;
        let hint = |keys: [&str; 2], action| {
            row()
                .gap(theme.spacing.xs)
                .align_items(AlignItems::Center)
                .children(keys.map(|key| key_cap(theme, key)))
                .child(caption(theme, action))
        };
        let hints = row().gap(theme.spacing.lg).children([
            hint(["Tab", "D-pad"], "Move"),
            hint(["LB", "RB"], "Turn the page"),
        ]);
        [quiet(theme, self.description()), hints]
    }

    fn build(&self, view: PageView) -> Element;

    /// Reads the clicks and text of the frame the page was just built for.
    fn update(&mut self, _frame: &UiFrame) {}

    /// Whether the view is dimmed under the dialogs of the page. The theme can only
    /// dim it for every dialog, the lists of comboboxes with them.
    fn dims(&self) -> bool {
        false
    }

    /// Lets `seconds` pass before the page is built.
    fn tick(&mut self, _seconds: f32) {}

    /// The element that is to have focus, once.
    fn take_focus(&mut self) -> Option<String> {
        None
    }

    /// The size the page asks the window to have.
    fn window_size(&self) -> Option<UiSize> {
        None
    }
}

/// How far the content of a page stays from the edges of its space.
const PAGE_MARGIN: f32 = 24.0;

/// What a page is built for.
#[derive(Clone, Copy)]
pub struct PageView<'a> {
    /// The space under the bar, in units of the page's theme.
    pub size: UiSize,
    /// Seconds since the playground started.
    pub time: f32,
    pub theme: &'a Theme,
    /// How many pixels a unit of the theme has.
    pub pixels: f32,
    /// The title of the page.
    pub title: &'static str,
}

impl PageView<'_> {
    /// `length` as the nearest number of whole pixels.
    pub fn whole_pixels(&self, length: f32) -> f32 {
        (length * self.pixels).round() / self.pixels
    }

    /// The width of what [`PageView::body`] holds.
    pub fn content_width(&self) -> f32 {
        self.size.width - 2.0 * PAGE_MARGIN
    }

    /// `groups` of parts in columns at least `least` wide, as many as fit. A
    /// column holds several groups when there are fewer columns.
    pub fn columns<const N: usize>(&self, least: f32, groups: [Vec<Element>; N]) -> Element {
        let gap = 2.0 * PAGE_MARGIN;
        let fit = ((self.content_width() + gap) / (least + gap)).floor() as usize;
        let count = fit.clamp(1, N);
        let mut columns: Vec<_> = (0..count)
            .map(|_| {
                column()
                    .width(UiLength::Fill)
                    .flex_basis(UiLength::Px(0.0))
                    .gap(1.5 * PAGE_MARGIN)
            })
            .collect();
        for (index, group) in groups.into_iter().enumerate() {
            let column = columns.remove(index % count).children(group);
            columns.insert(index % count, column);
        }
        row().width(UiLength::Fill).gap(gap).children(columns)
    }

    /// The content of a page, which scrolls when the view is too low for it.
    pub fn body(&self, children: impl IntoIterator<Item = Element>) -> Element {
        let top = PAGE_MARGIN - self.theme.spacing.xs;
        // The scrollbar lies over the right edge of the area, beside the content.
        let beside = self.theme.spacing.sm;
        let content = column()
            .width(UiLength::Fill)
            .padding(EdgeInsets {
                left: 0.0,
                top,
                right: PAGE_MARGIN - beside,
                bottom: PAGE_MARGIN,
            })
            .gap(PAGE_MARGIN)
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
        entry("Start", editor::Editor::default()),
        entry("Start", game::Game::default()),
        entry("Style", themes::Themes::default()),
        entry("Style", text::Text),
        entry("Style", animation::Animation::default()),
        entry("Layout", layouts::Layouts::default()),
        entry("Layout", scroll_areas::ScrollAreas::default()),
        entry("Widgets", controls::Controls::default()),
        entry("Widgets", lists::Lists::default()),
        entry("Widgets", text_fields::TextFields::default()),
        entry("Widgets", dialogs::Dialogs::default()),
        entry("Input", pointer_events::PointerEventsPage::default()),
        entry("Input", focus::Focus::default()),
    ]
}
