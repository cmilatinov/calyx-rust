//! The option list in front: which option is marked, what the player searches for, and
//! picking an option. What a list shows is in [`option_list`](crate::option_list).

use std::sync::Arc;

use super::scrolling::scroll_at;
use super::{FrameContext, InteractionState, UiRuntime};
use crate::events::{UiInput, UiKey};
use crate::gamepad::GamepadDirection;
use crate::option_list::{search_id, OptionListWidget};
use crate::widgets::ElementId;

impl InteractionState {
    /// Whether the row `id` is that of the marked option.
    pub(crate) fn marks_option(&self, id: &ElementId) -> bool {
        self.marked_option.as_ref() == Some(id)
    }
}

/// The option list in front.
#[derive(Clone, Copy)]
pub(super) struct FrontList<'a> {
    id: &'a ElementId,
    widget: &'a OptionListWidget,
}

impl<'a> FrameContext<'a> {
    pub(super) fn option_list(&self) -> Option<FrontList<'a>> {
        // Only a popover holds one, and without one the whole HUD is in front.
        self.top.dialog.as_ref()?;
        let id = self.top.id.as_ref()?;
        let widget = self.root.find(id)?.widget.option_list()?;
        Some(FrontList { id, widget })
    }
}

impl UiRuntime {
    /// Takes over an option list that `opened` in this frame: it marks and shows the
    /// chosen option, and gives focus to the search field. After that the option at the
    /// end of `path`, the path to the element under the pointer, is marked when the
    /// pointer moves to it.
    pub(super) fn refresh_options(
        &mut self,
        input: &UiInput,
        path: &[ElementId],
        opened: bool,
        frame: &mut FrameContext,
    ) {
        let Some(list) = frame.option_list() else {
            self.state.marked_option = None;
            if self.memory.search.is_some() {
                Arc::make_mut(&mut self.memory).search = None;
            }
            return;
        };
        if opened {
            if list.widget.searchable {
                self.set_focus(Some(search_id(list.id)), true, frame);
            }
            self.state.marked_option = list.widget.first(self.query(list), true);
            self.scroll_to_marked(list, true, frame);
        }
        let under = path.last().filter(|_| self.pointer_moved(input) && !opened);
        if let Some(row) = under.filter(|row| list.widget.option_id(row).is_some()) {
            self.state.marked_option = Some(row.clone());
        }
        let query = self.query(list);
        let marked = self.state.marked_option.as_ref();
        if !marked.is_some_and(|row| list.widget.shows(row, query)) {
            self.state.marked_option = list.widget.first(query, false);
        }
    }

    fn query(&self, list: FrontList) -> &str {
        self.memory.query(list.id)
    }

    /// Searches for the text in the search field of the list in front, after a key
    /// changed it.
    pub(super) fn follow_search(&mut self, frame: &FrameContext) {
        let (Some(list), Some(edit)) = (frame.option_list(), &self.state.text_edit) else {
            return;
        };
        if self.query(list) == edit.value {
            return;
        }
        let search = Some((list.id.clone(), edit.value.clone()));
        Arc::make_mut(&mut self.memory).search = search;
        self.state.marked_option = list.widget.first(self.query(list), false);
        let rows = list.widget.rows_id();
        self.state.scroll_positions.remove(&rows);
    }

    /// Marks the next option with Up and Down and picks the marked one with Enter, or
    /// with Space where the player cannot search. Returns whether `key` did either.
    pub(super) fn option_key(&mut self, key: UiKey, frame: &mut FrameContext) -> bool {
        let Some(list) = frame.option_list() else {
            return false;
        };
        match key {
            UiKey::ArrowUp => self.steer_options(GamepadDirection::Up, frame),
            UiKey::ArrowDown => self.steer_options(GamepadDirection::Down, frame),
            UiKey::Enter => self.pick_marked(frame),
            UiKey::Space if !list.widget.searchable => self.pick_marked(frame),
            _ => return false,
        }
        true
    }

    /// Marks the option above or below the marked one, wrapping around, and scrolls to
    /// it.
    pub(super) fn steer_options(&mut self, direction: GamepadDirection, frame: &FrameContext) {
        let up = match direction {
            GamepadDirection::Up => true,
            GamepadDirection::Down => false,
            GamepadDirection::Left | GamepadDirection::Right => return,
        };
        let Some(list) = frame.option_list() else {
            return;
        };
        let marked = self.state.marked_option.as_ref();
        self.state.marked_option = list.widget.next(marked, self.query(list), up);
        self.scroll_to_marked(list, false, frame);
    }

    /// Scrolls the list as little as it takes to show the marked option, or puts that in
    /// the middle.
    fn scroll_to_marked(&mut self, list: FrontList, centered: bool, frame: &FrameContext) {
        let rows = list.widget.rows_id();
        let marked = self.state.marked_option.as_ref();
        let span = marked.and_then(|row| list.widget.span(row, self.query(list)));
        let scroll = scroll_at(frame.layout, &rows).map(|(scroll, _)| scroll);
        let Some(((top, bottom), scroll)) = span.zip(scroll) else {
            return;
        };
        let height = scroll.view.height();
        let offset = if centered {
            // The row at the top is a whole one.
            let row = list.widget.row_pitch();
            (0.5 * (top + bottom - height) / row).round() * row
        } else {
            let now = self.state.scroll_position(&rows);
            let now = now.map_or(scroll.offset, |position| position.offset);
            now.max(bottom - height).min(top)
        };
        let position = scroll.scrolled_to(offset);
        self.state.scroll_positions.insert(rows, position);
    }

    pub(super) fn pick_marked(&mut self, frame: &mut FrameContext) {
        if let Some(row) = self.state.marked_option.clone() {
            self.pick_option(&row, frame);
        }
    }

    /// Picks the option whose row was clicked.
    pub(super) fn pick_clicked_option(&mut self, frame: &mut FrameContext) {
        let Some(list) = frame.option_list() else {
            return;
        };
        let clicked = frame.responses.iter().filter(|(_, it)| it.clicked);
        let mut rows = clicked.map(|(id, _)| id);
        let row = rows.find(|id| list.widget.option_id(id).is_some()).cloned();
        if let Some(row) = row {
            self.pick_option(&row, frame);
        }
    }

    /// Reports the option of `row` as picked, and asks the game to close the list unless
    /// the player can choose more.
    fn pick_option(&mut self, row: &ElementId, frame: &mut FrameContext) {
        let Some(list) = frame.option_list() else {
            return;
        };
        if let Some(option) = list.widget.option_id(row) {
            frame.response(list.id).picked = Some(option.to_owned());
            frame.close_requested |= !list.widget.multiple;
        }
    }
}
