//! The place of a page that is not built yet.

use calyx_engine::ui::Element;

use super::{Page, PageView};
use crate::design::section;

pub struct Planned {
    pub title: &'static str,
    pub description: &'static str,
    pub icon: &'static str,
}

impl Page for Planned {
    fn title(&self) -> &'static str {
        self.title
    }

    fn description(&self) -> &'static str {
        self.description
    }

    fn icon(&self) -> &'static str {
        self.icon
    }

    fn build(&self, view: PageView) -> Element {
        view.body([section(
            view.theme,
            "Not built yet",
            "This page follows once the look is approved.",
        )])
    }
}
