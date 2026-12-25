//! The playground's pages. To add one, write its file under `pages/`, declare
//! the module here and add it to [`all`].

mod animation;
mod controls;
mod dialogs;
mod dragging;
mod editor;
mod focus;
mod game;
mod layouts;
mod lists;
mod menus;
mod pointer_events;
mod samples;
mod scroll_areas;
mod text;
mod text_fields;
mod themes;

use calyx_ui::{
    column, row, AlignItems, Element, ScrollArea, ScrollRequest, Theme, UiContext, UiFrame,
    UiLength, UiSize,
};

use crate::design::{caption, hairline, key_cap, quiet, strong};

/// What the player holds down and moves, which a [`UiFrame`] does not say.
#[derive(Clone, Copy, Debug, Default)]
pub struct Held {
    /// Ctrl, or the left trigger of a gamepad.
    pub adds: bool,
    /// Shift, or the right trigger.
    pub extends: bool,
    /// How far the pointer went to the right in this frame, in units of the view.
    pub moved: f32,
    /// How far the right stick is to the right, from -1 to 1, times the seconds of
    /// the frame.
    pub turned: f32,
}

/// One page of the playground. It keeps its own state between frames.
pub trait Page {
    fn title(&self) -> &'static str;

    /// One sentence for the bar at the top.
    fn description(&self) -> &'static str;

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
        // A narrow bar has room for the keys only.
        let description = if view.is_narrow() {
            ""
        } else {
            self.description()
        };
        [quiet(theme, description), hints]
    }

    fn build(&self, view: PageView) -> Element;

    /// Takes what the player holds in the frame that [`update`](Page::update) is
    /// called for next.
    fn hold(&mut self, _held: Held) {}

    /// Reads the clicks and text of the frame the page was just built for.
    fn update(&mut self, _frame: &UiFrame) {}

    /// Lets `seconds` pass before the page is built.
    fn tick(&mut self, _seconds: f32) {}

    /// The element that is to have focus, once.
    fn take_focus(&mut self) -> Option<String> {
        None
    }

    /// The row of a list that is to come into view, once.
    fn take_scroll(&mut self) -> Option<ScrollRequest> {
        None
    }

    /// The size the page asks the window to have, in pixels.
    fn window_size(&self) -> Option<UiSize> {
        None
    }
}

/// What a page is built for.
#[derive(Clone, Copy)]
pub struct PageView<'a> {
    /// The space under the bar, in units of the page's theme.
    pub size: UiSize,
    /// Seconds since the playground started.
    pub time: f32,
    /// What a [`List`](calyx_ui::List) is built with.
    pub ui: &'a UiContext,
    pub theme: &'a Theme,
    /// How many pixels a unit of the theme has.
    pub pixels: f32,
    /// The title of the page.
    pub title: &'static str,
}

/// The width under which the bar at the top leaves something out.
const NARROW: f32 = 960.0;

impl PageView<'_> {
    pub fn is_narrow(&self) -> bool {
        self.size.width < NARROW
    }

    /// How many pixels the window has.
    pub fn window(&self) -> String {
        let height = self.size.height + crate::app::BAR_HEIGHT;
        let pixels = |length: f32| (length * self.pixels).round();
        let (width, height) = (pixels(self.size.width), pixels(height));
        format!("The window has {width} x {height} pixels.")
    }

    /// `length` as the nearest number of whole pixels.
    pub fn whole_pixels(&self, length: f32) -> f32 {
        (length * self.pixels).round() / self.pixels
    }

    /// `groups` of parts in columns at least `least` wide, as many as fit. A
    /// column holds several groups when there are fewer columns.
    pub fn columns<const N: usize>(&self, least: f32, groups: [Vec<Element>; N]) -> Element {
        let count = ((self.size.width / least).floor() as usize).clamp(1, N);
        let mut columns: Vec<Vec<Element>> = (0..count).map(|_| Vec::new()).collect();
        for (index, group) in groups.into_iter().enumerate() {
            columns[index % count].extend(group);
        }
        let columns = columns.into_iter().map(|parts| {
            self.column(parts)
                .width(UiLength::Fill)
                .flex_basis(UiLength::Px(0.0))
        });
        self.panels(columns.collect())
    }

    /// Two columns, the second of them `width` wide. The parts of a view narrower
    /// than `least` are all in one.
    pub fn beside(
        &self,
        main: Vec<Element>,
        side: Vec<Element>,
        width: f32,
        least: f32,
    ) -> Element {
        if self.size.width < least {
            return self.panels(vec![self.column(main.into_iter().chain(side).collect())]);
        }
        let side = self
            .column(side)
            .width(UiLength::Px(width))
            .flex_shrink(0.0);
        self.panels(vec![self.column(main), side])
    }

    /// Parts under each other, with a line between them.
    fn column(&self, parts: Vec<Element>) -> Element {
        let lines = parts.into_iter().enumerate().flat_map(|(index, part)| {
            let line = (index > 0).then(|| hairline(self.theme));
            line.into_iter().chain([part])
        });
        column()
            .width(UiLength::Fill)
            .background(self.theme.colors.surface.color)
            .children(lines)
    }

    /// Columns as high as the view, which scroll together when it is too low.
    fn panels(&self, columns: Vec<Element>) -> Element {
        ScrollArea::new(format!("body:{}", self.title))
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .child(
                row()
                    .width(UiLength::Fill)
                    .min_height(UiLength::Px(self.size.height))
                    .gap(self.theme.borders.thin)
                    .align_items(AlignItems::Stretch)
                    .background(self.theme.colors.border)
                    .children(columns),
            )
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
        entry("Layout", dragging::Dragging::default()),
        entry("Widgets", controls::Controls::default()),
        entry("Widgets", lists::Lists::default()),
        entry("Widgets", text_fields::TextFields::default()),
        entry("Widgets", dialogs::Dialogs::default()),
        entry("Widgets", menus::Menus::default()),
        entry("Input", pointer_events::PointerEventsPage::default()),
        entry("Input", focus::Focus::default()),
    ]
}
