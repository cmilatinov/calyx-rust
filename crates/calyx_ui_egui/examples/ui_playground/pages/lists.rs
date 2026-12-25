//! A list of ten thousand rows and a grid of a thousand tiles, which build only what
//! is in view.

use calyx_ui::{
    button, column, image, panel, row, text, Anchor, CornerRadius, EdgeInsets, Element,
    FocusRequest, JustifyContent, List, ListRow, ScrollRequest, TextField, Theme, UiFrame, UiInput,
    UiLength,
};

use super::{Page, PageView};
use crate::editor_theme::editor_theme;

const LIST: &str = "lists-objects";
const GRID: &str = "lists-assets";
const RENAME: &str = "lists-rename";
const ROW: f32 = 28.0;
const TILE: f32 = 92.0;
/// The buttons that go to a row: the id and the label of each, and the row.
const PLACES: [(&str, &str, usize); 3] = [
    ("lists-first", "First", 0),
    ("lists-middle", "Row 5,000", 5_000),
    ("lists-last", "Last", 9_999),
];

pub struct Lists {
    objects: Vec<String>,
    selected: Option<usize>,
    /// The object whose name is a text field.
    renamed: Option<usize>,
    asset: Option<usize>,
    /// What the next frame scrolls to and focuses.
    show: Option<usize>,
    focus: bool,
}

impl Default for Lists {
    fn default() -> Self {
        let kinds = ["Cube", "Light", "Rock", "Tree"];
        let object = |index: usize| format!("{} {index}", kinds[index % kinds.len()]);
        Self {
            objects: (0..10_000).map(object).collect(),
            selected: Some(2),
            renamed: None,
            asset: Some(1),
            show: None,
            focus: false,
        }
    }
}

fn object_id(index: usize) -> String {
    format!("lists-object-{index}")
}

fn asset_id(index: usize) -> String {
    format!("lists-asset-{index}")
}

/// The index in an id that `object_id` or `asset_id` made.
fn clicked_index(frame: &UiFrame, prefix: &str) -> Option<usize> {
    let mut ids = frame.clicked_ids();
    ids.find_map(|id| id.as_str().strip_prefix(prefix)?.parse().ok())
}

impl Lists {
    fn object(&self, theme: &Theme, index: usize) -> Element {
        let name = &self.objects[index];
        if self.renamed == Some(index) {
            return TextField::new(RENAME, name).build();
        }
        let icon = image("flag")
            .text_color(theme.colors.muted.on)
            .width(UiLength::Px(16.0))
            .height(UiLength::Px(16.0));
        ListRow::new(text(name))
            .leading(icon)
            .build()
            .id(object_id(index))
            .gap(theme.spacing.md)
            .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
            .selected(self.selected == Some(index))
    }

    fn asset(&self, theme: &Theme, index: usize) -> Element {
        let icon = image("play")
            .text_color(theme.colors.muted.on)
            .width(UiLength::Px(32.0))
            .height(UiLength::Px(32.0));
        let name = text(format!("Asset {index}"))
            .text_style(theme.text.caption)
            .text_anchor(Anchor::Center)
            .width(UiLength::Fill);
        column()
            .id(asset_id(index))
            .look(theme.list_row)
            .selected(self.asset == Some(index))
            .radius(CornerRadius::all(theme.corners.sm))
            .align_items(calyx_ui::AlignItems::Center)
            .justify_content(JustifyContent::Center)
            .gap(theme.spacing.md)
            .children([icon, name])
    }
}

impl Page for Lists {
    fn title(&self) -> &'static str {
        "Lists"
    }

    fn theme(&self) -> Theme {
        editor_theme()
    }

    fn build(&self, view: PageView) -> Element {
        let theme = &self.theme();
        let caption = |value: &str| text(value).text_style(theme.text.caption);
        let filled = |element: Element| element.width(UiLength::Fill).height(UiLength::Fill);
        let list = List::new(LIST, ROW, self.objects.len())
            .build(view.ui, |index| self.object(theme, index));
        let grid = List::grid(GRID, TILE, TILE, 1_000)
            .gap(theme.spacing.md)
            .build(view.ui, |index| self.asset(theme, index));
        let places = PLACES.map(|(id, label, _)| button(label).id(id));
        let objects = filled(panel()).padding(EdgeInsets::all(theme.spacing.lg));
        let objects = objects.gap(theme.spacing.md).children([
            text("10,000 objects").text_style(theme.text.title),
            caption("Click a selected row to rename it."),
            row().gap(theme.spacing.md).children(places),
            filled(list),
        ]);
        let assets = filled(panel()).padding(EdgeInsets::all(theme.spacing.lg));
        let assets = assets.gap(theme.spacing.md).children([
            text("1,000 assets").text_style(theme.text.title),
            caption("As many columns as fit."),
            filled(grid),
        ]);
        row()
            .width(UiLength::Px(view.size.width))
            .height(UiLength::Px(view.size.height))
            .padding(EdgeInsets::all(theme.spacing.lg))
            .gap(theme.spacing.lg)
            .children([objects, assets])
    }

    fn prepare(&mut self, input: &mut UiInput) {
        if let Some(row) = self.show.take() {
            let list = LIST.into();
            input.scroll_requests.push(ScrollRequest { list, row });
        }
        if std::mem::take(&mut self.focus) {
            input.focus_request = Some(FocusRequest::Focus(RENAME.into()));
        }
    }

    fn update(&mut self, frame: &UiFrame) {
        if let Some((name, renamed)) = frame.text(RENAME).zip(self.renamed) {
            name.clone_into(&mut self.objects[renamed]);
            // It was submitted, or lost focus to a press or by scrolling away.
            if !frame.response(RENAME).focused {
                self.renamed = None;
            }
        }
        if let Some(index) = clicked_index(frame, "lists-object-") {
            if self.selected == Some(index) {
                self.renamed = Some(index);
                self.focus = true;
            }
            self.selected = Some(index);
        }
        if let Some(index) = clicked_index(frame, "lists-asset-") {
            self.asset = Some(index);
        }
        for (id, _, row) in PLACES {
            if frame.clicked(id) {
                self.show = Some(row);
                self.selected = Some(row);
            }
        }
    }
}
