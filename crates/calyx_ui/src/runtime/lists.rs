//! Which rows of a [`List`](crate::List) a frame needs, and building the UI again
//! when it lacks some.

use std::sync::Arc;

use super::scrolling::scroll_at;
use super::UiRuntime;
use crate::context::UiContext;
use crate::element::Element;
use crate::events::ScrollRequest;
use crate::layout::LayoutNode;
use crate::list::{ListView, ListViews};

/// How often one step of a frame builds the UI again at most. The first time gives a
/// grid its columns, which can change how far it can be scrolled.
const MOST_BUILDS: usize = 3;

/// Makes the elements of a UI with the context it is given.
pub(super) type BuildUi<'a> = &'a mut dyn FnMut(&UiContext) -> Element;

impl UiRuntime {
    /// `ui` with what the lists of the last layout show and what the runtime keeps for
    /// the widgets.
    pub(super) fn context(&self, ui: &UiContext) -> UiContext {
        ui.with_kept(self.lists.clone(), self.memory.clone())
    }

    /// Builds the UI again until `layout` has every row in view, and returns the last
    /// tree it built with its layout. Without `build`, or when no row lacks, that is
    /// `layout` alone.
    pub(super) fn complete_rows(
        &mut self,
        mut layout: LayoutNode,
        ui: &UiContext,
        build: &mut Option<BuildUi>,
        lay_out: impl Fn(&Element, &Self) -> LayoutNode,
    ) -> (Option<Element>, LayoutNode) {
        let mut rebuilt = None;
        for _ in 0..MOST_BUILDS {
            if self.note_lists(&layout) {
                break;
            }
            let Some(build) = build else {
                break;
            };
            let root = build(&self.context(ui));
            layout = lay_out(&root, self);
            rebuilt = Some(root);
        }
        (rebuilt, layout)
    }

    /// Remembers what each list in `layout` shows, and returns whether all of them
    /// have the rows for it.
    fn note_lists(&mut self, layout: &LayoutNode) -> bool {
        let mut views = ListViews::new();
        let complete = self.note_lists_in(layout, &mut views);
        if *self.lists != views {
            self.lists = Arc::new(views);
        }
        complete
    }

    fn note_lists_in(&self, node: &LayoutNode, views: &mut ListViews) -> bool {
        let mut complete = true;
        let scroll = node.scroll.as_ref();
        let list = scroll.and_then(|scroll| Some((node.id.as_ref()?, scroll, scroll.rows()?)));
        if let Some((id, scroll, rows)) = list {
            let before = self.lists.get(id);
            let view = ListView {
                offset: scroll.offset,
                size: scroll.view.size(),
                bar_space: scroll.bar_space(),
                painted: before.and_then(|before| before.painted.clone()),
            };
            complete = rows.covers(&view);
            views.insert(id.clone(), view);
        }
        let tooltip = node.tooltip.as_deref();
        for inside in node.children.iter().chain(&node.dialogs).chain(tooltip) {
            complete &= self.note_lists_in(inside, views);
        }
        complete
    }

    /// Remembers which rows of the lists in `layout` are on screen.
    pub(super) fn note_painted_rows(&mut self, layout: &LayoutNode) {
        if self.lists.is_empty() {
            return;
        }
        for (id, view) in Arc::make_mut(&mut self.lists) {
            let scroll = scroll_at(layout, id);
            let rows = scroll.and_then(|(scroll, _)| scroll.rows());
            view.painted = rows.map(|rows| rows.painted(view));
        }
    }

    /// Scrolls the lists in `layout` to the rows the game asked to show, and returns
    /// whether it asked for any.
    pub(super) fn show_rows(&mut self, requests: &[ScrollRequest], layout: &LayoutNode) -> bool {
        for ScrollRequest { list, row } in requests {
            let scroll = scroll_at(layout, list).map(|(scroll, _)| scroll);
            let Some((scroll, rows)) = scroll.and_then(|it| Some((it, it.rows()?))) else {
                log::debug!("There is no HUD list '{}' to scroll", list.as_str());
                continue;
            };
            let offset = rows.offset_showing(*row, scroll.offset, scroll.view.height());
            let position = scroll.scrolled_to(offset);
            self.state.scroll_positions.insert(list.clone(), position);
        }
        !requests.is_empty()
    }
}
