//! Text fields with an icon, a label or a button in their box.

use calyx_ui::{
    column, icon_button, image, panel, row, text, Anchor, EdgeInsets, Element, TextField, Theme,
    UiColor, UiFrame, UiLength,
};

use super::{Page, PageView};
use crate::editor_theme::editor_theme;

const SEARCH: &str = "parts-search";
const CLEAR: &str = "parts-search-clear";
const DELAY: &str = "parts-delay";
const AXES: [(&str, &str, UiColor); 3] = [
    ("parts-x", "X", UiColor::rgba(226, 125, 116, 255)),
    ("parts-y", "Y", UiColor::rgba(147, 207, 142, 255)),
    ("parts-z", "Z", UiColor::rgba(120, 169, 226, 255)),
];

pub struct FieldParts {
    search: String,
    delay: String,
    position: [String; 3],
}

impl Default for FieldParts {
    fn default() -> Self {
        Self {
            search: String::new(),
            delay: "250".to_owned(),
            position: ["12.5", "0", "-3.75"].map(str::to_owned),
        }
    }
}

/// A search field, with a button that clears it while it holds text.
fn search_field(theme: &Theme, id: &str, value: &str, disabled: bool) -> Element {
    let color = if disabled {
        theme.text_field.disabled.text
    } else {
        theme.colors.muted.on
    };
    let icon = image("search").text_color(color);
    let field = TextField::new(id, value)
        .placeholder("Search")
        .leading(sized(icon, 16.0, 16.0));
    let field = if value.is_empty() {
        field
    } else {
        let clear = icon_button("close").look(theme.list_row);
        let clear = clear.padding(EdgeInsets::all(1.0));
        field.trailing(clear.id(format!("{id}-clear")))
    };
    field.build().disabled(disabled)
}

fn sized(element: Element, width: f32, height: f32) -> Element {
    element
        .width(UiLength::Px(width))
        .height(UiLength::Px(height))
}

fn labeled(theme: &Theme, label: &str, field: Element) -> Element {
    let label = text(label)
        .text_color(theme.colors.muted.on)
        .text_anchor(Anchor::CenterLeft);
    row().width(UiLength::Fill).gap(theme.spacing.lg).children([
        sized(label, 80.0, 28.0),
        field.width(UiLength::Fill).height(UiLength::Px(28.0)),
    ])
}

impl Page for FieldParts {
    fn title(&self) -> &'static str {
        "Field parts"
    }

    fn theme(&self) -> Theme {
        editor_theme()
    }

    fn build(&self, _view: PageView) -> Element {
        let theme = &self.theme();
        let caption = |value: &str| text(value).text_style(theme.text.caption);
        let axis = |((id, letter, color), value): (_, &String)| {
            TextField::new(id, value)
                .leading(text(letter).text_color(color))
                .build()
                .width(UiLength::Fill)
                .height(UiLength::Fill)
        };
        let axes = AXES.into_iter().zip(&self.position).map(axis);
        let vector = row().gap(theme.spacing.sm).children(axes);
        let delay = TextField::new(DELAY, &self.delay)
            .trailing(caption("ms"))
            .build();
        let square = search_field(theme, "parts-square", "", false).radius(Default::default());
        let off = search_field(theme, "parts-off", "", true);
        let fields = panel()
            .width(UiLength::Px(420.0))
            .gap(theme.spacing.md)
            .children([
                text("Fields with parts").text_style(theme.text.title),
                caption(
                    "Press anywhere in a box to edit its text. Ctrl+Z and Ctrl+Y undo and redo.",
                ),
                labeled(
                    theme,
                    "Search",
                    search_field(theme, SEARCH, &self.search, false),
                ),
                labeled(theme, "Position", vector),
                labeled(theme, "Delay", delay),
                labeled(theme, "Square", square),
                labeled(theme, "Disabled", off),
            ]);
        column().padding(EdgeInsets::all(28.0)).child(fields)
    }

    fn update(&mut self, frame: &UiFrame) {
        let [x, y, z] = &mut self.position;
        let fields = [
            (SEARCH, &mut self.search),
            (DELAY, &mut self.delay),
            (AXES[0].0, x),
            (AXES[1].0, y),
            (AXES[2].0, z),
        ];
        for (id, value) in fields {
            if let Some(text) = frame.text(id) {
                text.clone_into(value);
            }
        }
        if frame.clicked(CLEAR) {
            self.search.clear();
        }
    }
}
