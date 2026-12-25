//! Lists and grids of many equally high rows, of which only those in view are
//! built.

use std::collections::HashMap;
use std::ops::Range;

use super::context::UiContext;
use super::element::{row, sized_box, Element};
use super::geometry::{EdgeInsets, UiSize};
use super::scroll_area::ScrollArea;
use super::style::{UiColor, UiLength};
use super::widgets::ElementId;

/// How many lines are built past each end of the view. Keyboard focus and a
/// gamepad go on to them, and the list then scrolls. Two, as a slow frame can hold
/// two repeats of Tab.
const LINES_AROUND_VIEW: usize = 2;

/// A [`ScrollArea`] of `count` rows of one height, which builds only the rows in
/// view and two more at each end. Tens of thousands of rows cost no more than a
/// hundred.
///
/// [`UiContext`] knows how far each list is scrolled and how large it is, so `build`
/// calls the function for the rows it needs and keeps nothing of it. The function
/// can borrow what it reads. A host builds a UI with lists through
/// [`UiRuntime::build_frame`](super::UiRuntime::build_frame), which builds it again
/// when a frame turns out to show other rows. The engine does.
///
/// The list fits its rows in height, so give it a height or a parent that limits it,
/// and a width. Give the rows ids made from what they show and not from their index,
/// so that focus stays with a row when others come before it.
///
/// While its scrollbar shows, the rows end before it.
///
/// ```ignore
/// List::new("objects", 28.0, self.objects.len())
///     .build(ui, |index| {
///         let object = &self.objects[index];
///         ListRow::new(text(&object.name)).build().id(format!("object-{}", object.id))
///     })
///     .width(UiLength::Fill)
///     .height(UiLength::Fill)
/// ```
pub struct List {
    id: ElementId,
    area: ScrollArea,
    rows: RowWindow,
}

impl List {
    /// A list of `count` rows, each `row_height` high.
    pub fn new(id: impl Into<ElementId>, row_height: f32, count: usize) -> Self {
        let id = id.into();
        Self {
            area: ScrollArea::new(id.clone()),
            id,
            rows: RowWindow {
                count,
                row_height: row_height.max(1.0),
                gap: 0.0,
                min_cell_width: None,
                columns: 1,
                built: 0..0,
            },
        }
    }

    /// A grid of `count` cells, each `cell_height` high, in as many equal columns as
    /// fit at `min_cell_width` or more. One column stays when even that does not fit.
    pub fn grid(
        id: impl Into<ElementId>,
        min_cell_width: f32,
        cell_height: f32,
        count: usize,
    ) -> Self {
        let mut list = Self::new(id, cell_height, count);
        list.rows.min_cell_width = Some(min_cell_width.max(1.0));
        list
    }

    /// The space between rows, and between the columns of a grid.
    pub fn gap(mut self, gap: f32) -> Self {
        self.rows.gap = gap.max(0.0);
        self
    }

    /// Starts at the end and stays there as rows are added; see
    /// [`ScrollArea::stick_to_end`].
    pub fn stick_to_end(mut self) -> Self {
        self.area = self.area.stick_to_end();
        self
    }

    /// See [`ScrollArea::bar_width`].
    pub fn bar_width(mut self, width: f32) -> Self {
        self.area = self.area.bar_width(width);
        self
    }

    /// See [`ScrollArea::bar_color`].
    pub fn bar_color(mut self, color: UiColor) -> Self {
        self.area = self.area.bar_color(color);
        self
    }

    /// The list as an element. `build_row` makes the row or the cell with an index.
    /// The list sets its width, height and margin.
    pub fn build(self, ui: &UiContext, mut build_row: impl FnMut(usize) -> Element) -> Element {
        let Self { id, area, mut rows } = self;
        let view = ui.list_view(&id);
        if let Some(view) = view {
            rows.columns = rows.columns_in(view);
            rows.built = rows.lines_around(view);
        }
        let painted = view.and_then(|view| view.painted.as_ref());
        let mut build_row = |index: usize| {
            let row = build_row(index);
            // One that was scrolled into view did not enter the list.
            let scrolled_in =
                painted.is_some_and(|before| index < before.count && !before.rows.contains(&index));
            if scrolled_in {
                settled(row)
            } else {
                row
            }
        };
        let lines = rows.lines();
        let (columns, built) = (rows.columns, rows.built.clone());
        let line_elements: Vec<_> = built
            .clone()
            .map(|line| {
                let cells = line * columns..((line + 1) * columns).min(rows.count);
                let element = if rows.min_cell_width.is_some() {
                    let missing = columns - cells.len();
                    let cells = cells.map(&mut build_row);
                    let cells = cells.chain((0..missing).map(|_| sized_box()));
                    row().gap(rows.gap).children(cells.map(|cell| {
                        cell.width(UiLength::Fill)
                            .height(UiLength::Fill)
                            .margin(EdgeInsets::ZERO)
                    }))
                } else {
                    build_row(line)
                };
                let last = line + 1 == lines;
                element
                    .width(UiLength::Fill)
                    .height(UiLength::Px(rows.row_height))
                    .margin(EdgeInsets {
                        bottom: if last { 0.0 } else { rows.gap },
                        ..EdgeInsets::ZERO
                    })
            })
            .collect();
        // Stands for the lines that are not built.
        let space = |height: f32| sized_box().height(UiLength::Px(height.max(0.0)));
        let above = built.start as f32 * rows.pitch();
        let below = rows.content_height() - built.end as f32 * rows.pitch();
        area.rows(rows)
            .build()
            .child(space(above))
            .children(line_elements)
            .child(space(below))
    }
}

/// `element` with everything in it at rest when it appears.
fn settled(mut element: Element) -> Element {
    if let Some(motion) = &mut element.motion {
        motion.settled = true;
    }
    element.children = element.children.into_iter().map(settled).collect();
    element
}

/// The rows of a list and which of them are built. A line is a row of a list, or a
/// row of cells in a grid.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RowWindow {
    count: usize,
    row_height: f32,
    gap: f32,
    /// Only a grid has one.
    min_cell_width: Option<f32>,
    columns: usize,
    /// The lines that are built.
    built: Range<usize>,
}

impl RowWindow {
    /// The distance from one line to the next.
    fn pitch(&self) -> f32 {
        self.row_height + self.gap
    }

    fn lines(&self) -> usize {
        self.count.div_ceil(self.columns)
    }

    fn content_height(&self) -> f32 {
        self.content_height_in(self.columns)
    }

    fn content_height_in(&self, columns: usize) -> f32 {
        let lines = self.count.div_ceil(columns);
        (lines as f32 * self.pitch() - self.gap).max(0.0)
    }

    /// How many columns fit in `view`, beside the bar if the lines need one.
    fn columns_in(&self, view: &ListView) -> usize {
        let Some(min) = self.min_cell_width else {
            return 1;
        };
        let UiSize { width, height } = view.size;
        let fitting = |width: f32| (((width + self.gap) / (min + self.gap)) as usize).max(1);
        let columns = fitting(width);
        if self.content_height_in(columns) <= height {
            columns
        } else {
            fitting(width - view.bar_space)
        }
    }

    /// The lines of which a part is in `view`.
    fn lines_in(&self, view: &ListView) -> Range<usize> {
        let height = view.size.height;
        let offset = view.offset.min(self.content_height() - height).max(0.0);
        let end = ((offset + height) / self.pitch()).ceil() as usize;
        let end = end.min(self.lines());
        ((offset / self.pitch()) as usize).min(end)..end
    }

    fn lines_around(&self, view: &ListView) -> Range<usize> {
        let shown = self.lines_in(view);
        let end = (shown.end + LINES_AROUND_VIEW).min(self.lines());
        shown.start.saturating_sub(LINES_AROUND_VIEW)..end
    }

    /// Whether every line in `view` is built, in the columns that fit there.
    pub(crate) fn covers(&self, view: &ListView) -> bool {
        let shown = self.lines_in(view);
        let built = &self.built;
        self.columns == self.columns_in(view)
            && (shown.is_empty() || (built.start <= shown.start && shown.end <= built.end))
    }

    /// The rows with a part in `view`.
    pub(crate) fn painted(&self, view: &ListView) -> PaintedRows {
        let lines = self.lines_in(view);
        PaintedRows {
            rows: lines.start * self.columns..lines.end * self.columns,
            count: self.count,
        }
    }

    /// How far a list `height` high and scrolled by `offset` has to be scrolled to
    /// show the row `index`, or the last one when there are fewer. It moves as
    /// little as it can.
    pub(crate) fn offset_showing(&self, index: usize, offset: f32, height: f32) -> f32 {
        let line = index.min(self.count.saturating_sub(1)) / self.columns;
        let top = line as f32 * self.pitch();
        let lowest = top + self.row_height - height;
        offset.max(lowest).min(top)
    }
}

/// What the runtime knows of a list when the next frame is built.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ListView {
    /// How far the list is scrolled.
    pub(crate) offset: f32,
    /// The size of the part its rows show in.
    pub(crate) size: UiSize,
    /// What the rows leave of its width for the bar while that shows.
    pub(crate) bar_space: f32,
    /// The rows that were on screen in the last frame.
    pub(crate) painted: Option<PaintedRows>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PaintedRows {
    rows: Range<usize>,
    /// How many rows the list had.
    count: usize,
}

pub(crate) type ListViews = HashMap<ElementId, ListView>;

#[cfg(test)]
mod tests;
