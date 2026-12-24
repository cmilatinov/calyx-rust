//! Clickable rows that hold buttons: one button keeps its clicks from the row
//! and one lets them through. A list shows where each event went.

use calyx_engine::ui::{
    column, row, EdgeInsets, Element, EventPhase, PointerEventKind, PointerEvents, StylePatch,
    UiEventRecord, UiFrame, UiLength,
};

use super::{Page, PageView};
use crate::look::{button, text, Palette};

const ROWS: [&str; 2] = ["row-1", "row-2"];
const EVENTS_SHOWN: usize = 18;

#[derive(Default)]
pub struct PointerEventsPage {
    row_clicks: [u32; ROWS.len()],
    keep_clicks: u32,
    share_clicks: u32,
    /// The latest events, each as a line of text.
    events: Vec<String>,
}

fn keep_id(row: &str) -> String {
    format!("{row}-keep")
}

fn share_id(row: &str) -> String {
    format!("{row}-share")
}

impl PointerEventsPage {
    fn clickable_row(&self, index: usize, palette: Palette) -> Element {
        let id = ROWS[index];
        let label = text(
            format!("{id}-label"),
            format!("{id} clicked: {}", self.row_clicks[index]),
            palette.body_text(),
        )
        .width(UiLength::Px(130.0))
        .height(UiLength::Px(36.0));
        let keep = button(keep_id(id), "Keeps clicks", palette, palette.amber)
            .width(UiLength::Px(130.0))
            .stop_going_up(PointerEventKind::Click);
        let share = button(share_id(id), "Shares clicks", palette, palette.green)
            .width(UiLength::Px(130.0));
        row()
            .id(id)
            .gap(10.0)
            .padding(EdgeInsets::all(10.0))
            .background(palette.panel_alt)
            .hover_style(StylePatch::default().background(palette.empty_bar))
            .width(UiLength::Px(440.0))
            .height(UiLength::Px(56.0))
            .children([label, keep, share])
    }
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

impl Page for PointerEventsPage {
    fn title(&self) -> &'static str {
        "Pointer events"
    }

    fn description(&self) -> &'static str {
        "How a press travels down to an element and back up."
    }

    fn icon(&self) -> &'static str {
        "pointer"
    }

    fn build(&self, _view: PageView) -> Element {
        let palette = Palette::default();
        let line = |id: &str, value: String| {
            text(id, value, palette.label_text()).height(UiLength::Px(18.0))
        };
        let panel = |id: &str| {
            column()
                .id(id)
                .style(palette.panel_style())
                .width(UiLength::Px(476.0))
                .pointer_events(PointerEvents::None)
        };
        let rows = panel("events-rows")
            .height(UiLength::Px(290.0))
            .child(
                text("events-title", "Pointer events", palette.title_text())
                    .height(UiLength::Px(36.0)),
            )
            .child(line(
                "events-hint",
                "Click a row or its buttons, or press Tab and then Enter.".to_owned(),
            ))
            .children((0..ROWS.len()).map(|index| self.clickable_row(index, palette)))
            .child(line(
                "events-buttons",
                format!(
                    "Keeps clicks: {}    Shares clicks: {}",
                    self.keep_clicks, self.share_clicks
                ),
            ));
        let log = panel("events-log")
            .gap(6.0)
            .height(UiLength::Px(500.0))
            .child(line(
                "events-log-title",
                "Element, event, phase, element it started on".to_owned(),
            ))
            .children(self.events.iter().enumerate().map(|(index, event)| {
                line(&format!("event-{index}"), event.clone()).text_color(palette.text)
            }));
        row()
            .id("pointer-events")
            .height(UiLength::Px(500.0))
            .gap(20.0)
            .margin(EdgeInsets::all(28.0))
            .pointer_events(PointerEvents::None)
            .children([rows, log])
    }

    fn update(&mut self, frame: &UiFrame) {
        for (id, clicks) in ROWS.iter().zip(&mut self.row_clicks) {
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
            format!(
                "{}   {:?}   {:?}   {}",
                event.element_id.as_str(),
                event.kind,
                event.phase,
                event.target.as_str()
            )
        }));
        let extra = self.events.len().saturating_sub(EVENTS_SHOWN);
        self.events.drain(..extra);
    }
}
