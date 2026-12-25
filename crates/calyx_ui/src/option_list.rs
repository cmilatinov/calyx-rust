//! A popover with options to pick from, and a field that searches them.

mod row;

use std::ops::Range;

use super::context::UiContext;
use super::element::{column, container, custom_paint, text, Element};
use super::geometry::{EdgeInsets, UiPoint, UiRect};
use super::layout::LayoutNode;
use super::list::List;
use super::paint::PaintCommand;
use super::popover::{PopoverRole, PopoverSide, PopoverWidget};
use super::scroll_area::GAP_BEFORE_BAR;
use super::style::{Anchor, Border, CornerRadius, StylePatch, UiColor, UiLength};
use super::text_field::TextField;
use super::theme::{Theme, WidgetKind};
use super::widgets::{ElementId, UiLayoutKind, UiWidget};
use row::OptionRow;

/// A list with more options than this has a search field.
const MOST_WITHOUT_SEARCH: usize = 5;
/// The most rows that show without scrolling.
const MOST_ROWS: usize = 9;
/// How many show of a longer list. The cut one tells that there are more.
const ROWS_OF_MORE: f32 = 8.9;
/// The height of a row, unless the list sets one, in font sizes.
const ROW_HEIGHT: f32 = 2.15;
/// The widths a list can have on its own, in font sizes. The button it opens from can
/// make it wider.
const WIDTHS: Range<f32> = 15.4..30.0;
/// The height of the note that nothing matches, in rows.
const NOTE_ROWS: f32 = 1.5;
/// How many of the longest options decide the width.
const MEASURED_OPTIONS: usize = 16;
/// The side of the lens before the search field, in font sizes.
const LENS_SIDE: f32 = 1.1;
/// The circle of the lens and the ends of its handle, in sides of it.
const LENS_CENTER: f32 = 0.42;
const LENS_RADIUS: f32 = 0.33;
const LENS_HANDLE: [f32; 2] = [0.65, 0.93];
const LENS_LINE: f32 = 0.09;

/// One of the options of an [`OptionList`].
pub struct ListOption {
    id: String,
    label: String,
    group: Option<String>,
    hint: String,
    /// Why the player cannot pick it, if they cannot.
    disabled: Option<String>,
    // Boxed, as there can be thousands.
    leading: Option<Box<Element>>,
}

impl ListOption {
    /// An option with an id of its own in the list.
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            group: None,
            hint: String::new(),
            disabled: None,
            leading: None,
        }
    }

    /// The name over the options it is with. Options of one group follow each other.
    pub fn group(mut self, name: impl Into<String>) -> Self {
        self.group = Some(name.into());
        self
    }

    /// Quiet text at the end of the row, such as the folder of a file. It gives way
    /// to the label.
    pub fn hint(mut self, text: impl Into<String>) -> Self {
        self.hint = text.into();
        self
    }

    /// Keeps the player from picking the option, and shows `reason` in place of its hint
    /// and in a tooltip.
    pub fn disabled(mut self, reason: impl Into<String>) -> Self {
        self.disabled = Some(reason.into());
        self
    }

    /// The quiet text at the end of the row.
    fn note(&self) -> &str {
        self.disabled.as_ref().unwrap_or(&self.hint)
    }

    /// Goes before the label, such as an icon, a thumbnail or a
    /// [`color_swatch`](super::color_swatch).
    pub fn leading(mut self, part: Element) -> Self {
        self.leading = Some(Box::new(part));
        self
    }
}

/// A [`Popover`](super::Popover) in which the player picks one of its options, or
/// several of them. It opens for as long as the game builds it, from the element it is
/// a child of: a [`Combobox`](super::Combobox) or any button.
///
/// A list of more than five options has a field that searches them. It holds focus while
/// the list is open, and the runtime keeps what the player types in it. An option matches
/// when its label has the text anywhere, in upper or lower case.
///
/// The arrows, the D-pad and the pointer mark an option, and Enter, A and a click pick
/// it, which `Input::hud_picked` reports with its id. The list asks to be closed after
/// that, unless it has [`multiple`](Self::multiple) choices, and as any popover does.
/// Focus then returns to the button.
///
/// The host has to build the UI through
/// [`UiRuntime::build_frame`](super::UiRuntime::build_frame), which the engine does.
///
/// ```ignore
/// // build_hud
/// button("Add component").id("add").children(self.adding.then(|| {
///     let options = COMPONENTS.map(|it| ListOption::new(it.id, it.name).group(it.group));
///     OptionList::new("components").options(options).build(ui)
/// }))
///
/// // update
/// if let Some(id) = input.hud_picked("components") {
///     self.add_component(id);
/// }
/// ```
pub struct OptionList {
    id: ElementId,
    options: Vec<ListOption>,
    chosen: Vec<String>,
    multiple: bool,
    placeholder: String,
    row_height: Option<f32>,
}

impl OptionList {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            options: Vec::new(),
            chosen: Vec::new(),
            multiple: false,
            placeholder: "Search".to_owned(),
            row_height: None,
        }
    }

    pub fn options(mut self, options: impl IntoIterator<Item = ListOption>) -> Self {
        self.options.extend(options);
        self
    }

    /// The ids of the chosen options, which have a check mark and a color of their own.
    /// The list opens where the first of them is.
    pub fn chosen(mut self, ids: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.chosen.extend(ids.into_iter().map(Into::into));
        self
    }

    /// Whether the list stays open after a pick, so that the player can choose several
    /// options. The game adds the picked option to those it passes as chosen, or takes it
    /// away from them.
    pub fn multiple(mut self, value: bool) -> Self {
        self.multiple = value;
        self
    }

    /// Shows, dimmed, in the empty search field. It is "Search" unless this says otherwise.
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    /// The height of every row, for example to make room for larger thumbnails.
    pub fn row_height(mut self, height: f32) -> Self {
        self.row_height = Some(height);
        self
    }

    /// The list as an element, to add to the one it opens from.
    pub fn build(mut self, ui: &UiContext) -> Element {
        let theme = ui.theme();
        let font_size = theme.text.body.size;
        let (border, padding) = (theme.borders.thin, theme.spacing.xs);
        let rows = Rows {
            height: self.row_height.unwrap_or(font_size * ROW_HEIGHT).max(1.0),
            gap: ui.whole_pixels(theme.option_gap) / ui.scale(),
        };
        let mut width = self.width(ui, rows.height) + 2.0 * (padding + border);
        let query = ui.memory().query(&self.id).to_owned();
        let mut leading: Vec<_> = self
            .options
            .iter_mut()
            .map(|it| it.leading.take())
            .collect();
        let mut widget = OptionListWidget {
            searchable: self.options.len() > MOST_WITHOUT_SEARCH,
            id: self.id,
            options: self.options,
            chosen: self.chosen,
            multiple: self.multiple,
            rows,
            full_height: 0.0,
        };
        let height = |lines: usize| rows.height_of(lines) + 2.0 * padding;
        let search_height = rows.height + 2.0 * theme.spacing.xs;
        let all: Vec<_> = (0..widget.options.len()).collect();
        let search_space = if widget.searchable {
            search_height + border
        } else {
            0.0
        };
        let all_lines = widget.lines(&all).len();
        widget.full_height = search_space + height(all_lines) + 2.0 * border;
        if all_lines > MOST_ROWS {
            width += theme.scroll_bar.width + GAP_BEFORE_BAR - padding;
        }
        let matches = widget.matches(&query);
        let lines = widget.lines(&matches);
        let search = widget.searchable.then(|| {
            let separator = container()
                .width(UiLength::Fill)
                .min_height(UiLength::Px(border))
                .background(theme.colors.border);
            let field = search_field(theme, &widget.id, &query, self.placeholder);
            [field.min_height(UiLength::Px(search_height)), separator]
        });
        let list = if lines.is_empty() {
            nothing_found(theme, &query)
        } else {
            let build_row = |line: usize| match lines[line] {
                Line::Header(name) => header(theme, name),
                Line::Option(index) => {
                    let option = &widget.options[index];
                    let id = widget.row_id(option);
                    let found = find_ignoring_case(&option.label, &folded(&query));
                    let row = OptionRow {
                        leading: leading[index].take().map(|part| *part),
                        label: option.label.clone(),
                        found: found.unwrap_or_default(),
                        hint: option.note().to_owned(),
                        chosen: widget.is_chosen(option),
                        disabled: option.disabled.is_some(),
                    };
                    let row = row.build(ui).id(id);
                    match option.disabled.as_deref() {
                        Some(reason) if !reason.is_empty() => row.tooltip(text(reason)),
                        _ => row,
                    }
                }
            };
            List::new(widget.rows_id(), rows.height, lines.len())
                .gap(rows.gap)
                .build(ui, build_row)
        };
        let list_height = if lines.is_empty() {
            NOTE_ROWS * rows.height + 2.0 * padding
        } else {
            height(lines.len())
        };
        let list = container()
            .width(UiLength::Fill)
            .height(UiLength::Px(list_height))
            .padding(EdgeInsets {
                // The scroll bar is at the side of the popover.
                right: if lines.len() > MOST_ROWS {
                    0.0
                } else {
                    padding
                },
                ..EdgeInsets::all(padding)
            })
            .child(list.width(UiLength::Fill).height(UiLength::Fill));
        let id = widget.id.clone();
        Element::new(widget)
            .kind(WidgetKind::Popover)
            .id(id)
            .tab_stop(false)
            .margin(EdgeInsets::all(padding))
            .padding(EdgeInsets::all(border))
            .gap(0.0)
            .width(UiLength::Px(width))
            .children(search.into_iter().flatten())
            .child(list)
    }

    /// The width that the longest options need, whatever the player searches for.
    fn width(&self, ui: &UiContext, row_height: f32) -> f32 {
        let theme = ui.theme();
        let (body, caption) = (theme.text.body, theme.text.caption);
        let longest =
            |option: &ListOption| std::cmp::Reverse(option.label.len() + option.note().len());
        let mut options: Vec<_> = self.options.iter().collect();
        if options.len() > MEASURED_OPTIONS {
            options.select_nth_unstable_by_key(MEASURED_OPTIONS, |option| longest(option));
            options.truncate(MEASURED_OPTIONS);
        }
        let gap = theme.spacing.md;
        let width = |option: &ListOption| {
            let label = ui.measure_text(body.font, body.size, &option.label).width;
            if option.note().is_empty() {
                return label;
            }
            label
                + gap
                + ui.measure_text(caption.font, caption.size, option.note())
                    .width
        };
        let texts = options.into_iter().map(width).fold(0.0, f32::max);
        let leading = self.options.iter().filter_map(|it| it.leading.as_ref());
        let leading = leading.map(|leading| match leading.style.width {
            Some(UiLength::Px(width)) => width + gap,
            // Others are hardly wider than the row is high.
            _ => row_height + gap,
        });
        let leading = leading.fold(0.0, f32::max);
        let mark = row::mark_side(theme) + gap;
        let width = texts + leading + mark + 2.0 * theme.spacing.md;
        width.clamp(body.size * WIDTHS.start, body.size * WIDTHS.end)
    }
}

fn search_field(theme: &Theme, list: &ElementId, query: &str, placeholder: String) -> Element {
    let color = theme.colors.muted.on;
    let side = UiLength::Px(theme.text.body.size * LENS_SIDE);
    let lens = custom_paint(move |rect| lens(rect, color).into());
    // It always holds focus, so a ring around it would tell nothing.
    TextField::new(search_id(list), query)
        .placeholder(placeholder)
        .leading(lens.width(side).height(side))
        .build()
        .focus_style(StylePatch::default())
        .background(UiColor::TRANSPARENT)
        .border(Border::default())
        .padding(EdgeInsets::symmetric(
            theme.spacing.xs + theme.spacing.sm,
            0.0,
        ))
        .width(UiLength::Fill)
}

/// A magnifying glass in the square `rect`.
fn lens(rect: UiRect, color: UiColor) -> [PaintCommand; 2] {
    let side = rect.width();
    let at = |part: f32| UiPoint::new(rect.min.x + part * side, rect.min.y + part * side);
    let circle = UiRect {
        min: at(LENS_CENTER - LENS_RADIUS),
        max: at(LENS_CENTER + LENS_RADIUS),
    };
    let width = LENS_LINE * side;
    let [start, end] = LENS_HANDLE.map(at);
    [
        PaintCommand::StrokeRect {
            rect: circle,
            border: Border::solid(color, width),
            radius: CornerRadius::all(LENS_RADIUS * side),
        },
        PaintCommand::Line {
            start,
            end,
            color,
            width,
        },
    ]
}

/// The name of a group over its options.
fn header(theme: &Theme, name: &str) -> Element {
    text(name)
        .text_style(theme.text.caption)
        .text_color(theme.colors.muted.on)
        .text_anchor(Anchor::BottomLeft)
        .padding(EdgeInsets {
            bottom: (theme.spacing.xs - theme.borders.thin).max(0.0),
            ..EdgeInsets::symmetric(theme.spacing.md, 0.0)
        })
}

fn nothing_found(theme: &Theme, query: &str) -> Element {
    let message = if query.trim().is_empty() {
        "There is nothing to pick".to_owned()
    } else {
        format!("Nothing matches \"{}\"", query.trim())
    };
    let message = text(message)
        .text_color(theme.colors.muted.on)
        .text_anchor(Anchor::CenterLeft)
        .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0));
    column().child(message.width(UiLength::Fill).height(UiLength::Fill))
}

/// The id of the search field of the list `id`.
pub(super) fn search_id(id: &ElementId) -> ElementId {
    format!("{}-search", id.as_str()).into()
}

/// The height of the rows and the space between them.
#[derive(Clone, Copy)]
struct Rows {
    height: f32,
    gap: f32,
}

impl Rows {
    /// The distance from one row to the next.
    fn pitch(self) -> f32 {
        self.height + self.gap
    }

    /// The height in which `count` rows show, or as many as show at most.
    fn height_of(self, count: usize) -> f32 {
        if count > MOST_ROWS {
            ROWS_OF_MORE * self.pitch()
        } else {
            count.max(1) as f32 * self.pitch() - self.gap
        }
    }
}

/// What a row of the list shows.
#[derive(Clone, Copy)]
enum Line<'a> {
    Header(&'a str),
    /// The option with this index.
    Option(usize),
}

/// The widget of an [`OptionList`].
pub struct OptionListWidget {
    id: ElementId,
    options: Vec<ListOption>,
    chosen: Vec<String>,
    pub(super) multiple: bool,
    pub(super) searchable: bool,
    rows: Rows,
    /// How high the popover is while every option matches, up to its limit.
    pub(super) full_height: f32,
}

impl OptionListWidget {
    fn is_chosen(&self, option: &ListOption) -> bool {
        self.chosen.contains(&option.id)
    }

    fn row_id(&self, option: &ListOption) -> ElementId {
        format!("{}-option-{}", self.id.as_str(), option.id).into()
    }

    pub(super) fn row_pitch(&self) -> f32 {
        self.rows.pitch()
    }

    /// The id of the [`List`] with the rows.
    pub(super) fn rows_id(&self) -> ElementId {
        format!("{}-rows", self.id.as_str()).into()
    }

    /// The indices of the options that match `query`.
    fn matches(&self, query: &str) -> Vec<usize> {
        let query = folded(query);
        let options = self.options.iter().enumerate();
        options
            .filter(|(_, option)| find_ignoring_case(&option.label, &query).is_some())
            .map(|(index, _)| index)
            .collect()
    }

    /// The rows for the options with the indices `matches`.
    fn lines(&self, matches: &[usize]) -> Vec<Line<'_>> {
        let mut lines = Vec::with_capacity(matches.len());
        let mut group = None;
        for &index in matches {
            let next = self.options[index].group.as_deref();
            if next != group {
                lines.extend(next.map(Line::Header));
                group = next;
            }
            lines.push(Line::Option(index));
        }
        lines
    }

    /// The id of the option whose row is `row`.
    pub(super) fn option_id(&self, row: &ElementId) -> Option<&str> {
        let prefix = self.id.as_str();
        let id = row
            .as_str()
            .strip_prefix(prefix)?
            .strip_prefix("-option-")?;
        let option = self.options.iter().find(|option| option.id == id);
        option.map(|option| option.id.as_str())
    }

    /// Whether `row` is the row of an option that the player can pick.
    pub(super) fn can_pick(&self, row: &ElementId) -> bool {
        let id = self.option_id(row);
        let mut options = self.options.iter();
        options.any(|option| Some(&*option.id) == id && option.disabled.is_none())
    }

    /// Whether `row` is the row of an option that matches `query` and can be picked.
    pub(super) fn shows(&self, row: &ElementId, query: &str) -> bool {
        let Some(id) = self.option_id(row) else {
            return false;
        };
        let option = self.options.iter().find(|option| option.id == id);
        option.is_some_and(|it| {
            it.disabled.is_none() && find_ignoring_case(&it.label, &folded(query)).is_some()
        })
    }

    /// The indices of the options that match `query` and can be picked.
    fn choices(&self, query: &str) -> Vec<usize> {
        let mut matches = self.matches(query);
        matches.retain(|&index| self.options[index].disabled.is_none());
        matches
    }

    /// The row to mark first: that of the first chosen option when the list `opens`, or
    /// else that of the first match.
    pub(super) fn first(&self, query: &str, opens: bool) -> Option<ElementId> {
        let matches = self.choices(query);
        let mut options = matches.iter().map(|&index| &self.options[index]);
        let chosen = options
            .clone()
            .find(|option| opens && self.is_chosen(option));
        chosen.or(options.next()).map(|it| self.row_id(it))
    }

    /// The row after `row`, or the one before it when `up`, wrapping around.
    pub(super) fn next(&self, row: Option<&ElementId>, query: &str, up: bool) -> Option<ElementId> {
        let matches = self.choices(query);
        let id = row.and_then(|row| self.option_id(row));
        let at = matches
            .iter()
            .position(|&it| Some(self.options[it].id.as_str()) == id);
        let count = matches.len();
        let next = match at {
            Some(at) if up => (at + count - 1) % count,
            Some(at) => (at + 1) % count,
            None if up => count.checked_sub(1)?,
            None => 0,
        };
        let index = *matches.get(next)?;
        Some(self.row_id(&self.options[index]))
    }

    /// Where the option `row` lies in the content of the list, from its top to its
    /// bottom, with the name of the group over it if it is the first one there.
    pub(super) fn span(&self, row: &ElementId, query: &str) -> Option<(f32, f32)> {
        let id = self.option_id(row)?;
        let lines = self.lines(&self.matches(query));
        let is_row = |line: &Line| matches!(line, Line::Option(it) if self.options[*it].id == id);
        let line = lines.iter().position(is_row)?;
        let has_header = line > 0 && matches!(lines[line - 1], Line::Header(_));
        let top = |line: usize| line as f32 * self.rows.pitch();
        let start = top(line - usize::from(has_header));
        Some((start, top(line) + self.rows.height))
    }
}

impl UiWidget for OptionListWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Column
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}

    fn popover(&self) -> Option<&PopoverWidget> {
        const POPOVER: PopoverWidget = PopoverWidget {
            side: PopoverSide::Below,
            at: None,
            role: PopoverRole::Options,
        };
        Some(&POPOVER)
    }

    fn option_list(&self) -> Option<&OptionListWidget> {
        Some(self)
    }
}

/// `query` as [`find_ignoring_case`] looks for it.
fn folded(query: &str) -> Vec<char> {
    query.trim().chars().flat_map(char::to_lowercase).collect()
}

/// The first part of `label` that is `query` in upper or lower case. An empty query is
/// in every label.
fn find_ignoring_case(label: &str, query: &[char]) -> Option<Range<usize>> {
    let mut starts = label.char_indices().map(|(start, _)| start);
    if query.is_empty() {
        return Some(0..0);
    }
    starts.find_map(|start| {
        let mut left = query.iter();
        for (at, char) in label[start..].char_indices() {
            for lower in char.to_lowercase() {
                match left.next() {
                    Some(wanted) if *wanted == lower => {}
                    // The query ends within what one character stands for.
                    None => break,
                    Some(_) => return None,
                }
            }
            if left.len() == 0 {
                return Some(start..start + at + char.len_utf8());
            }
        }
        None
    })
}

#[cfg(test)]
mod tests;
