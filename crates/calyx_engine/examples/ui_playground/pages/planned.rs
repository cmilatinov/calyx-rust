//! The place of a page that is not built yet.

use calyx_engine::ui::Element;

use super::{Page, PageView};
use crate::design::quiet;

pub struct Planned {
    pub title: &'static str,
    pub description: &'static str,
}

impl Page for Planned {
    fn title(&self) -> &'static str {
        self.title
    }

    fn description(&self) -> &'static str {
        self.description
    }

    fn build(&self, view: PageView) -> Element {
        let note = "This page follows once the look is approved.";
        view.body([quiet(view.theme, note)])
    }
}
