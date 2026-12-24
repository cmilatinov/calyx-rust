//! Children in columns, row after row.

use super::wrapping_row::line_height;
use super::{length_in, place_in, resolve_length, Axis, LayoutNode, FIT_EPSILON};
use crate::ui::element::Element;
use crate::ui::geometry::{UiPoint, UiRect, UiSize};
use crate::ui::runtime::InteractionState;
use crate::ui::style::{Style, UiLength};

/// The columns of a grid.
#[derive(Clone, Debug, PartialEq)]
pub enum GridColumns {
    /// One column for each width: `Px` and `Percent` are fixed, `Auto` fits the
    /// widest cell of the column, and `Fill` columns share what is left.
    Widths(Vec<UiLength>),
    /// As many equal columns as there is room for at this width or more, but
    /// no more than there are cells and at least one.
    AtLeast(f32),
}

impl GridColumns {
    /// The width of each column in a grid with `cells` and a content `width`.
    fn resolve(&self, style: &Style, cells: &[LayoutNode], width: f32) -> Vec<UiLength> {
        match self {
            Self::Widths(widths) => widths.clone(),
            Self::AtLeast(min) => {
                let count = (width + style.gap + FIT_EPSILON) / (min + style.gap);
                vec![UiLength::Fill; (count as usize).clamp(1, cells.len().max(1))]
            }
        }
    }
}

/// The size that fits `cells` in a grid at most `width` wide.
pub(super) fn fitting_size(
    grid: &GridColumns,
    style: &Style,
    cells: &[LayoutNode],
    width: f32,
) -> UiSize {
    let columns = grid.resolve(style, cells, width);
    let fits = widest_cells(cells, columns.len());
    // Columns that share are equally wide, so each fits the widest of them.
    let least = match grid {
        GridColumns::Widths(_) => 0.0,
        GridColumns::AtLeast(min) => *min,
    };
    let shared = columns
        .iter()
        .zip(&fits)
        .filter(|(column, _)| **column == UiLength::Fill)
        .map(|(_, &fit)| fit)
        .fold(least, f32::max);
    let widths = columns
        .iter()
        .zip(&fits)
        .map(|(column, &fit)| match column {
            UiLength::Px(width) => width.max(0.0),
            UiLength::Fill => shared,
            UiLength::Auto | UiLength::Percent(_) => fit,
        });
    let rows = cells.chunks(columns.len());
    let row_gaps = style.line_gap * rows.len().saturating_sub(1) as f32;
    UiSize::new(
        widths.sum::<f32>() + column_gaps(style, columns.len()),
        rows.map(line_height).sum::<f32>() + row_gaps,
    )
}

/// The widths of `cells` in a grid with a content `width`.
pub(super) fn child_widths(
    grid: &GridColumns,
    style: &Style,
    cells: &[LayoutNode],
    width: f32,
) -> Vec<f32> {
    let widths = column_widths(grid, style, cells, width);
    cells
        .iter()
        .zip(widths.iter().cycle())
        .map(|(cell, &column)| length_in(cell, Axis::Horizontal, column))
        .collect()
}

/// Places the children of `node` in its cells. A child lies in its cell as in
/// a stack.
pub(super) fn place_children(
    grid: &GridColumns,
    element: &Element,
    node: &mut LayoutNode,
    state: &InteractionState,
) {
    let (style, content) = (&node.style, node.content_rect);
    let widths = column_widths(grid, style, &node.children, content.width());
    let mut top = content.min.y;
    let rows = node.children.chunks_mut(widths.len());
    for (elements, cells) in element.children.chunks(widths.len()).zip(rows) {
        let height = line_height(cells);
        let mut left = content.min.x;
        for ((element, cell), &width) in elements.iter().zip(cells).zip(&widths) {
            let area = UiRect::from_min_size(UiPoint::new(left, top), UiSize::new(width, height));
            let anchor = cell.style.anchor;
            place_in(element, cell, area, anchor, state);
            left += width + style.gap;
        }
        top += height + style.line_gap;
    }
}

/// The width of each column in a grid with a content `width`. When there is too
/// little, `Auto` columns give way in proportion to their widths, and `Fill`
/// columns get nothing.
fn column_widths(grid: &GridColumns, style: &Style, cells: &[LayoutNode], width: f32) -> Vec<f32> {
    let columns = grid.resolve(style, cells, width);
    let mut widths = widest_cells(cells, columns.len());
    let (mut fixed, mut fitting, mut sharing) = (column_gaps(style, columns.len()), 0.0, 0.0);
    for (column, size) in columns.iter().zip(&mut widths) {
        match resolve_length(*column, width, 0.0) {
            None => fitting += *size,
            Some(length) => {
                *size = length;
                fixed += length;
                sharing += f32::from(*column == UiLength::Fill);
            }
        }
    }
    let room = (width - fixed).max(0.0);
    let kept = if fitting > room { room / fitting } else { 1.0 };
    for (column, size) in columns.iter().zip(&mut widths) {
        match column {
            UiLength::Auto => *size *= kept,
            UiLength::Fill => *size = (room - fitting).max(0.0) / sharing,
            UiLength::Px(_) | UiLength::Percent(_) => {}
        }
    }
    widths
}

/// The width of the widest cell of each of the `columns`, with its margin.
fn widest_cells(cells: &[LayoutNode], columns: usize) -> Vec<f32> {
    let mut widths = vec![0.0_f32; columns];
    for row in cells.chunks(columns) {
        for (cell, width) in row.iter().zip(&mut widths) {
            *width = width.max(cell.fit.width + cell.style.margin.horizontal());
        }
    }
    widths
}

fn column_gaps(style: &Style, columns: usize) -> f32 {
    style.gap * columns.saturating_sub(1) as f32
}
