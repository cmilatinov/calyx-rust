//! The console: the log of the editor, filtered by level and by text.

use std::collections::VecDeque;

use calyx_engine::logging::{self, LogEntry};
use calyx_engine::ui::{
    column, row, text, AlignItems, Combobox, CornerRadius, EdgeInsets, Element, FocusRequest, List,
    ListOption, OptionList, ScrollArea, ScrollRequest, Theme, UiColor, UiContext, UiCursor,
    UiFrame, UiInput, UiKey, UiKeyboardEvent, UiLength,
};

use log::{Level, LevelFilter};

use crate::actions::EditorAction;
use crate::panel::Panel;
use crate::ui::theme::{
    self, caption, field, hairline, quiet, row_look, search_field, searched, tool, CONTROL_HEIGHT,
    LINE_HEIGHT, POPUP_MOTION,
};
use crate::ui::{place_of, Held, Screen};
use crate::EditorAppState;

const PLACE: &str = "console";
const LEVEL: &str = "console/level";
const LEVELS: &str = "console/levels";
const SEARCH: &str = "console/search";
const LINES: &str = "console/lines";
const LINE: &str = "console/line/";
const WHOLE: &str = "console/whole";
const COPY: &str = "console/copy";
const CLOSE: &str = "console/close";

/// How many lines the console keeps.
const HISTORY: usize = 1000;
/// How many it keeps while the user reads older ones, which then stay in place.
const HISTORY_WHILE_READING: usize = 10 * HISTORY;

/// The levels to show, each with those above it.
const LEVEL_FILTERS: [(&str, LevelFilter); 5] = [
    ("Error", LevelFilter::Error),
    ("Warning", LevelFilter::Warn),
    ("Info", LevelFilter::Info),
    ("Debug", LevelFilter::Debug),
    ("Trace", LevelFilter::Trace),
];

/// The panel with the [`Console`].
#[derive(Default)]
pub struct PanelTerminal {
    console: Console,
}

impl Panel for PanelTerminal {
    fn screen(&self) -> Option<&dyn Screen> {
        Some(&self.console)
    }

    fn screen_mut(&mut self) -> Option<&mut dyn Screen> {
        Some(&mut self.console)
    }
}

/// A line of the log.
struct Line {
    /// Its place among all lines since the start, which its element is named after.
    number: u64,
    entry: LogEntry,
    /// The whole line in lower case, which the search looks in.
    folded: String,
}

struct Console {
    lines: VecDeque<Line>,
    /// The number of the line that comes next.
    next: u64,
    /// The indices of the lines that pass the filters.
    shown: Vec<usize>,
    level: LevelFilter,
    choosing_level: bool,
    query: String,
    /// The number of the selected line.
    selected: Option<u64>,
    /// Whether the list is at its end, where it follows new lines.
    follows: bool,
    /// The line that gets focus and comes into view next.
    focus: Option<u64>,
    /// How high the panel was in the last frame.
    height: f32,
}

impl Default for Console {
    fn default() -> Self {
        Self {
            lines: VecDeque::new(),
            next: 0,
            shown: Vec::new(),
            level: LevelFilter::Info,
            choosing_level: false,
            query: String::new(),
            selected: None,
            follows: true,
            focus: None,

            height: f32::INFINITY,
        }
    }
}

fn line_id(number: u64) -> String {
    format!("{LINE}{number}")
}

impl Console {
    fn add(&mut self, entries: impl IntoIterator<Item = (u64, LogEntry)>) {
        for (number, entry) in entries {
            self.next = number + 1;
            self.lines.push_back(Line {
                number,
                folded: entry.line().to_lowercase(),
                entry,
            });
        }
        let kept = if self.follows {
            HISTORY
        } else {
            HISTORY_WHILE_READING
        };
        let extra = self.lines.len().saturating_sub(kept);
        self.lines.drain(..extra);
    }

    fn filter(&mut self) {
        let query = self.query.to_lowercase();
        let passes =
            |line: &Line| line.entry.level <= self.level && line.folded.contains(query.as_str());
        let lines = self.lines.iter().enumerate();
        let shown = lines
            .filter(|(_, line)| passes(line))
            .map(|(index, _)| index);
        self.shown = shown.collect();
    }

    fn line(&self, number: u64) -> Option<&Line> {
        // Numbers are missing when more was logged than the engine keeps while the panel was hidden.
        let place = self.lines.binary_search_by_key(&number, |line| line.number);
        self.lines.get(place.ok()?)
    }

    /// The row of the line `number`, when that shows.
    fn row_of(&self, number: u64) -> Option<usize> {
        let place = |&index: &usize| self.lines[index].number;
        self.shown.binary_search_by_key(&number, place).ok()
    }

    fn toolbar(&self, ui: &UiContext, theme: &Theme) -> Element {
        let level = LEVEL_FILTERS.iter().find(|(_, level)| *level == self.level);
        let name = level.map_or("", |(name, _)| *name);
        let levels = self.choosing_level.then(|| {
            let options = LEVEL_FILTERS.map(|(name, _)| ListOption::new(name, name));
            OptionList::new(LEVELS)
                .options(options)
                .chosen([name])
                .row_height(CONTROL_HEIGHT)
                .build(ui)
                .enter(POPUP_MOTION)
                .leave(POPUP_MOTION)
        });
        let level = field(theme, Combobox::new(LEVEL, name).build())
            .width(UiLength::Px(theme::SHORT_FIELD_WIDTH))
            .flex_shrink(0.0)
            .children(levels);
        row()
            .width(UiLength::Fill)
            .padding(EdgeInsets::all(theme.spacing.md))
            .gap(theme.spacing.md)
            .flex_shrink(0.0)
            .children([
                search_field(theme, SEARCH, &self.query, "Search the log"),
                level,
            ])
    }

    fn row(&self, theme: &Theme, line: &Line) -> Element {
        let Line { number, entry, .. } = line;
        // The seconds are enough here. The whole line has the rest.
        let time = entry.timestamp.split(' ').nth(1).unwrap_or_default();
        let time = time.split('.').next().unwrap_or_default();
        let message = entry.message.lines().next().unwrap_or_default();
        row()
            .id(line_id(*number))
            .cursor(UiCursor::Hand)
            .look(row_look(theme))
            .selected(self.selected == Some(*number))
            .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
            .gap(theme.spacing.lg)
            .align_items(AlignItems::Center)
            .radius(CornerRadius::all(theme.corners.sm))
            .children([
                quiet(theme, time)
                    .width(UiLength::Px(theme::LOG_TIME_WIDTH))
                    .flex_shrink(0.0),
                text(level_name(entry.level))
                    .text_color(level_color(theme, entry.level))
                    .width(UiLength::Px(theme::LOG_LEVEL_WIDTH))
                    .flex_shrink(0.0),
                text(message).width(UiLength::Fill),
            ])
    }

    /// The selected line with its whole text.
    fn whole(&self, theme: &Theme, line: &Line) -> Element {
        let LogEntry {
            timestamp,
            level,
            target,
            message,
        } = &line.entry;
        let from = row()
            .width(UiLength::Fill)
            .gap(theme.spacing.lg)
            .align_items(AlignItems::Center)
            .children([
                caption(theme, timestamp).flex_shrink(0.0),
                caption(theme, level_name(*level))
                    .text_color(level_color(theme, *level))
                    .flex_shrink(0.0),
                caption(theme, target).width(UiLength::Fill),
                tool(theme, "copy")
                    .id(COPY)
                    .tooltip(text("Copy the line"))
                    .flex_shrink(0.0),
                tool(theme, "close")
                    .id(CLOSE)
                    .tooltip(text("Close"))
                    .flex_shrink(0.0),
            ]);
        let message = text(message).text_wrap(true).width(UiLength::Fill);
        // Half of the panel stays with the log.
        let toolbar = CONTROL_HEIGHT + 2.0 * theme.spacing.md;
        let around = CONTROL_HEIGHT + 2.0 * theme.spacing.xs + theme.spacing.md;
        let room = 0.5 * (self.height - toolbar) - around;
        let height = room.clamp(LINE_HEIGHT, theme::WHOLE_LINE_HEIGHT);
        let message = ScrollArea::new(WHOLE)
            .build()
            .width(UiLength::Fill)
            .max_height(UiLength::Px(height))
            .child(message);
        column()
            .width(UiLength::Fill)
            .flex_shrink(0.0)
            .padding(EdgeInsets {
                left: theme::PANEL_MARGIN,
                top: theme.spacing.xs,
                right: theme.spacing.md,
                bottom: theme.spacing.md,
            })
            .gap(theme.spacing.xs)
            .children([from, message])
    }

    fn select(&mut self, number: Option<u64>) {
        self.selected = number;
    }

    /// Carries out the keys that the line with focus got.
    fn act_on_keys(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        let focused = frame.focused().and_then(|id| number_of(id.as_str()));
        let Some(row) = focused.and_then(|number| self.row_of(number)) else {
            return;
        };
        let number = self.lines[self.shown[row]].number;
        for event in frame.response(line_id(number)).keyboard {
            let next = match event {
                UiKeyboardEvent::Key(UiKey::ArrowDown) => Some(row + 1),
                UiKeyboardEvent::Key(UiKey::ArrowUp) => row.checked_sub(1),
                UiKeyboardEvent::Copy => {
                    self.copy(state, self.selected.unwrap_or(number));
                    None
                }
                _ => None,
            };
            let next = next.and_then(|row| self.shown.get(row));
            if let Some(number) = next.map(|&index| self.lines[index].number) {
                self.select(Some(number));
                self.focus = Some(number);
            }
        }
    }

    fn copy(&self, state: &mut EditorAppState, number: u64) {
        if let Some(line) = self.line(number) {
            state.request(EditorAction::CopyText(line.entry.line()));
        }
    }
}

fn number_of(id: &str) -> Option<u64> {
    id.strip_prefix(LINE)?.parse().ok()
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Error => "Error",
        Level::Warn => "Warning",
        Level::Info => "Info",
        Level::Debug => "Debug",
        Level::Trace => "Trace",
    }
}

fn level_color(theme: &Theme, level: Level) -> UiColor {
    match level {
        Level::Error => theme::ERROR,
        Level::Warn => theme::WARNING,
        _ => theme.colors.muted.on,
    }
}

impl Screen for Console {
    fn prepare(&mut self, input: &mut UiInput, _held: Held, _state: &mut EditorAppState) {
        self.add(logging::log_entries_from(self.next));
        self.filter();
        if let Some(number) = self.focus.take() {
            input.focus_request = Some(FocusRequest::Focus(line_id(number).into()));
            let row = self.row_of(number);
            let request = row.map(|row| ScrollRequest {
                list: LINES.into(),
                row,
            });
            input.scroll_requests.extend(request);
        }
    }

    fn build(&self, ui: &UiContext, theme: &Theme, _state: &EditorAppState) -> Element {
        let lines = List::new(LINES, LINE_HEIGHT, self.shown.len())
            .stick_to_end()
            .build(ui, |row| self.row(theme, &self.lines[self.shown[row]]))
            .width(UiLength::Fill)
            .height(UiLength::Fill);
        let lines = column()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .padding(EdgeInsets::symmetric(theme.spacing.md, theme.spacing.xs))
            .child(if self.shown.is_empty() {
                let note = if self.lines.is_empty() {
                    "Nothing is logged yet."
                } else {
                    "No line passes the filters."
                };
                quiet(theme, note).padding(EdgeInsets::all(theme.spacing.md))
            } else {
                lines
            });
        let selected = self.selected.and_then(|number| self.line(number));
        column()
            .id(PLACE)
            .tab_stop(false)
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .children([self.toolbar(ui, theme), hairline(theme), lines])
            .children(
                selected
                    .into_iter()
                    .flat_map(|line| [hairline(theme), self.whole(theme, line)]),
            )
    }

    fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        if let Some(place) = place_of(frame, PLACE) {
            self.height = place.height();
        }
        let list = frame.layout.find(&LINES.into());
        // Without the list there is nothing to read in place.
        self.follows = list.and_then(|list| list.scroll.as_ref()).is_none_or(|it| {
            // The same distance counts as the end for the list.
            it.offset >= it.max_offset() - 0.5
        });
        if let Some(query) = searched(frame, SEARCH, &self.query) {
            self.query = query;
        }
        if frame.clicked(LEVEL) {
            self.choosing_level = true;
        }
        if frame.close_requested(LEVELS) {
            self.choosing_level = false;
        }
        let picked = frame.picked(LEVELS);
        if let Some((_, level)) = LEVEL_FILTERS.iter().find(|(name, _)| Some(*name) == picked) {
            self.level = *level;
        }
        self.act_on_keys(frame, state);
        let mut clicked = frame.clicked_ids().map(|id| id.as_str());
        if let Some(number) = clicked.find_map(number_of) {
            self.select((self.selected != Some(number)).then_some(number));
        }
        if frame.clicked(CLOSE) {
            self.select(None);
        }
        if let Some(number) = self.selected.filter(|_| frame.clicked(COPY)) {
            self.copy(state, number);
        }
    }
}

#[cfg(test)]
mod tests;
