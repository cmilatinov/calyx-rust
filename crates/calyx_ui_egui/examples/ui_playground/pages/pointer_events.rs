//! Clickable rows that hold buttons: one button keeps its clicks from the row
//! and one lets them through. A list shows where each event went.

use calyx_ui::{
    column, container, grid, row, text, AlignItems, Border, CornerRadius, EdgeInsets, Element,
    EventPhase, PointerEventKind, PointerEvents, ScrollArea, StylePatch, Theme, UiCursor,
    UiEventRecord, UiFrame, UiLength,
};

use super::{Page, PageView};
use crate::design::{
    action, caption, floating_edge, look_while, part, quiet, readable, readable_part, strong, tile,
};

const ROWS: [(&str, &str); 2] = [("row-1", "First row"), ("row-2", "Second row")];
const CLEAR: &str = "events-clear";
/// What the panel has beside the list, and the least height of the list.
const AROUND_LIST: f32 = 204.0;
const LEAST_HEIGHT: f32 = 220.0;
const MOST_EVENTS: usize = 200;
const COLUMNS: [&str; 4] = ["Element", "Event", "Phase", "Started on"];

#[derive(Default)]
pub struct PointerEventsPage {
    row_clicks: [u32; ROWS.len()],
    keep_clicks: u32,
    share_clicks: u32,
    /// The latest events, by the columns of the list.
    events: Vec<[String; COLUMNS.len()]>,
}

fn keep_id(row: &str) -> String {
    format!("{row}-keep")
}

fn share_id(row: &str) -> String {
    format!("{row}-share")
}

/// Whether `event` belongs in the list: one of this page's, and not one that
/// comes with every pointer movement.
fn is_listed(event: &UiEventRecord) -> bool {
    event.element_id.as_str().starts_with("row-")
        && !matches!(
            event.kind,
            PointerEventKind::PointerMove | PointerEventKind::Drag
        )
}

impl PointerEventsPage {
    fn clickable_row(&self, theme: &Theme, index: usize) -> Element {
        let (id, name) = ROWS[index];
        let buttons = row().gap(theme.spacing.md).children([
            action(theme, "Keeps its clicks")
                .id(keep_id(id))
                .stop_going_up(PointerEventKind::Click),
            action(theme, "Shares its clicks").id(share_id(id)),
        ]);
        let clicks = quiet(theme, format!("Clicks: {}", self.row_clicks[index]));
        let head = row()
            .width(UiLength::Fill)
            .align_items(AlignItems::Center)
            .children([strong(theme, name).width(UiLength::Fill), clicks]);
        let content = column()
            .width(UiLength::Fill)
            .gap(theme.spacing.lg)
            .children([head, buttons]);
        // Only its edge changes, so that the buttons on it stand out.
        let lit = StylePatch::default().border(Border::solid(
            theme.colors.primary.color,
            theme.borders.thin,
        ));
        container()
            .id(id)
            .cursor(UiCursor::Hand)
            .width(UiLength::Fill)
            .padding(EdgeInsets::all(theme.spacing.lg))
            .border(floating_edge(theme))
            .radius(CornerRadius::all(theme.corners.md))
            .hover_style(lit)
            .child(content)
    }

    fn list(&self, theme: &Theme, height: f32) -> Element {
        let heads = COLUMNS.map(|name| caption(theme, name));
        let cells = self.events.iter().enumerate().flat_map(|(line, values)| {
            values.iter().enumerate().map(move |(place, value)| {
                let cell = text(value).width(UiLength::Fill);
                if place == 0 {
                    // The list scrolls to the line with focus.
                    readable(theme, format!("events-line:{line}"), cell)
                } else {
                    cell
                }
            })
        });
        let table = |cells: Vec<Element>| {
            grid([UiLength::Fill; COLUMNS.len()])
                .width(UiLength::Fill)
                .gap(theme.spacing.md)
                .line_gap(theme.spacing.xs)
                .children(cells)
        };
        let events = ScrollArea::new("events-log")
            .stick_to_end()
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Px(height))
            .child(table(cells.collect()));
        let nothing = self
            .events
            .is_empty()
            .then(|| quiet(theme, "Move the pointer over a row."));
        let content = column()
            .width(UiLength::Fill)
            .gap(theme.spacing.md)
            .child(table(heads.into()))
            .children(nothing)
            .child(events);
        tile(theme, content).width(UiLength::Fill)
    }
}

impl Page for PointerEventsPage {
    fn title(&self) -> &'static str {
        "Pointer events"
    }

    fn description(&self) -> &'static str {
        "How a press travels down to an element and back up."
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        let counts = format!("Kept: {}. Shared: {}.", self.keep_clicks, self.share_clicks);
        let rows = column()
            .width(UiLength::Fill)
            .gap(theme.spacing.md)
            .pointer_events(PointerEvents::None)
            .children((0..ROWS.len()).map(|index| self.clickable_row(theme, index)))
            .child(quiet(theme, counts));
        let phases = [
            (
                "Capture",
                "The event goes down from the page to the element.",
            ),
            ("Target", "It is at the element it is for."),
            ("Bubble", "It goes back up, unless something stops it."),
        ];
        let phases = phases.into_iter().flat_map(|(name, note)| {
            [
                text(name),
                quiet(theme, note).width(UiLength::Fill).text_wrap(true),
            ]
        });
        let phases = grid([UiLength::Px(64.0), UiLength::Fill])
            .width(UiLength::Fill)
            .gap(theme.spacing.lg)
            .line_gap(theme.spacing.sm)
            .children(phases);
        let first = vec![
            part(
                theme,
                "Rows with buttons",
                "Click a row and its buttons, or press Tab and then Enter.",
                rows,
            ),
            readable_part(
                theme,
                "Phases",
                "Each element on the way sees the event.",
                phases,
            ),
        ];
        let height = (view.size.height - AROUND_LIST).max(LEAST_HEIGHT);
        let look = look_while(theme.buttons.secondary, self.events.is_empty());
        let clear = action(theme, "Clear the list").id(CLEAR).look(look);
        let second = vec![part(
            theme,
            "Events",
            "Movement is left out, as it comes with every frame.",
            column()
                .width(UiLength::Fill)
                .gap(theme.spacing.lg)
                .children([clear, self.list(theme, height)]),
        )];
        view.columns(400.0, [first, second])
    }

    fn update(&mut self, frame: &UiFrame) {
        for ((id, _), clicks) in ROWS.iter().zip(&mut self.row_clicks) {
            *clicks += frame
                .events
                .iter()
                .filter(|event| event.element_id.as_str() == *id)
                .filter(|event| event.kind == PointerEventKind::Click)
                .filter(|event| event.phase != EventPhase::Capture)
                .count() as u32;
            self.keep_clicks += frame.clicked(keep_id(id)) as u32;
            self.share_clicks += frame.clicked(share_id(id)) as u32;
        }
        let listed = frame.events.iter().filter(|event| is_listed(event));
        self.events.extend(listed.map(|event| {
            [
                event.element_id.as_str().to_owned(),
                format!("{:?}", event.kind),
                format!("{:?}", event.phase),
                event.target.as_str().to_owned(),
            ]
        }));
        let extra = self.events.len().saturating_sub(MOST_EVENTS);
        self.events.drain(..extra);
        if frame.clicked(CLEAR) {
            self.events.clear();
        }
    }
}
