//! Children anchored in a stack, a row that wraps and grids. The page never
//! reads the window's size: the cards go from three columns to one as the
//! window narrows.

use calyx_engine::ui::{
    auto_grid, column, grid, stack, wrapping_row, Anchor, Border, CornerRadius, EdgeInsets,
    Element, PointerEvents, ScrollArea, UiColor, UiFrame, UiLength, UiPoint,
};

use super::{Page, PageView};
use crate::look::{button, text, Palette};

const ADD: &str = "add-item";
const REMOVE: &str = "remove-item";
/// The narrowest a card gets while another fits beside it.
const CARD_WIDTH: f32 = 300.0;
/// How far the overlays stay from the edges of the view.
const EDGE: f32 = 12.0;
const ITEMS: [&str; 6] = [
    "Rope",
    "Smoke grenade",
    "Repair kit",
    "Map",
    "Long-range scope",
    "Tea",
];
const PLAYERS: [(&str, u32, u32); 4] = [
    ("Ada", 12, 1450),
    ("Maximiliane", 9, 980),
    ("Li", 7, 865),
    ("Bartholomew the Third", 0, 40),
];

pub struct Arranging {
    items: usize,
}

impl Default for Arranging {
    fn default() -> Self {
        Self { items: 9 }
    }
}

impl Page for Arranging {
    fn title(&self) -> &'static str {
        "Layouts"
    }

    fn description(&self) -> &'static str {
        "Rows, columns, grids and anchors that follow the space they get."
    }

    fn icon(&self) -> &'static str {
        "layout"
    }

    fn build(&self, _view: PageView) -> Element {
        let cards = auto_grid(CARD_WIDTH)
            .width(UiLength::Fill)
            .gap(16.0)
            .line_gap(16.0)
            .pointer_events(PointerEvents::None)
            .children([self.inventory(), scoreboard(), slots()]);
        ScrollArea::new("arranging")
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .padding(EdgeInsets::all(28.0))
            .gap(16.0)
            .children([overlays(), cards])
    }

    fn update(&mut self, frame: &UiFrame) {
        if frame.clicked(ADD) {
            self.items += 1;
        }
        if frame.clicked(REMOVE) {
            self.items = self.items.saturating_sub(1);
        }
    }
}

impl Arranging {
    fn inventory(&self) -> Element {
        let palette = Palette::default();
        let items = (0..self.items).map(|index| {
            let name = ITEMS[index % ITEMS.len()];
            chip(format!("item-{index}"), name, palette.blue)
        });
        let buttons = [(ADD, "Add", palette.green), (REMOVE, "Remove", palette.red)];
        let buttons = buttons.map(|(id, label, accent)| {
            button(id, label, palette, accent)
                .width(UiLength::Auto)
                .height(UiLength::Auto)
        });
        card("inventory", "A row that wraps").child(
            wrapping_row()
                .gap(8.0)
                .line_gap(8.0)
                .children(buttons)
                .children(items),
        )
    }
}

/// A view with an element at each of its anchors, moved in from the edges.
fn overlays() -> Element {
    let palette = Palette::default();
    let anchors = [
        (Anchor::TopLeft, "Top left", EDGE, EDGE),
        (Anchor::TopCenter, "Top center", 0.0, EDGE),
        (Anchor::TopRight, "Top right", -EDGE, EDGE),
        (Anchor::CenterLeft, "Center left", EDGE, 0.0),
        (Anchor::Center, "Center", 0.0, 0.0),
        (Anchor::CenterRight, "Center right", -EDGE, 0.0),
        (Anchor::BottomLeft, "Bottom left", EDGE, -EDGE),
        (Anchor::BottomCenter, "Bottom center", 0.0, -EDGE),
        (Anchor::BottomRight, "Bottom right", -EDGE, -EDGE),
    ];
    stack()
        .id("overlays")
        .tab_stop(false)
        .style(palette.panel_style())
        .padding(EdgeInsets::ZERO)
        .width(UiLength::Fill)
        .height(UiLength::Px(200.0))
        .children(anchors.map(|(anchor, label, x, y)| {
            chip(format!("overlay-{label}"), label, palette.amber)
                .anchor(anchor)
                .offset(UiPoint::new(x, y))
        }))
}

/// A fixed column, one that takes what is left and two that fit their numbers.
fn scoreboard() -> Element {
    let palette = Palette::default();
    let cell = |id: String, value: String| text(id, value, palette.body_text());
    let rows = PLAYERS.iter().enumerate();
    let cells = rows.flat_map(|(index, (name, kills, points))| {
        let id = format!("score-{index}");
        [
            cell(format!("{id}-place"), format!("{}", index + 1)),
            cell(format!("{id}-name"), name.to_string()),
            cell(format!("{id}-kills"), kills.to_string()).anchor(Anchor::TopRight),
            cell(format!("{id}-points"), points.to_string()).anchor(Anchor::TopRight),
        ]
    });
    let columns = [
        UiLength::Px(20.0),
        UiLength::Fill,
        UiLength::Auto,
        UiLength::Auto,
    ];
    let table = grid(columns)
        .width(UiLength::Fill)
        .gap(16.0)
        .line_gap(10.0)
        .children(cells);
    card("scoreboard", "Fixed, filling and fitting columns").child(table)
}

/// Slots of at least 56 points, as many to a row as the card has room for.
fn slots() -> Element {
    let palette = Palette::default();
    let slots = (0..12).map(|index| {
        let count = text(
            format!("slot-{index}-count"),
            format!("{}", index * 3 + 1),
            palette.small_text(),
        );
        stack()
            .id(format!("slot-{index}"))
            .width(UiLength::Fill)
            .height(UiLength::Px(48.0))
            .background(palette.empty_bar)
            .border(Border::solid(palette.line, 1.0))
            .radius(CornerRadius::all(5.0))
            .padding(EdgeInsets::all(5.0))
            .child(count.anchor(Anchor::BottomRight))
    });
    let table = auto_grid(56.0)
        .width(UiLength::Fill)
        .gap(8.0)
        .line_gap(8.0)
        .children(slots);
    card("slots", "As many columns as fit").child(table)
}

/// A panel as wide and as high as its cell in the grid.
fn card(id: &str, title: &str) -> Element {
    let palette = Palette::default();
    column()
        .id(id)
        .tab_stop(false)
        .style(palette.panel_style())
        .width(UiLength::Fill)
        .height(UiLength::Fill)
        .child(text(format!("{id}-title"), title, palette.label_text()))
}

/// A label in a rounded box.
fn chip(id: String, label: &str, accent: UiColor) -> Element {
    let palette = Palette::default();
    text(id, label, palette.body_text())
        .background(accent.with_alpha(0.2))
        .border(Border::solid(accent, 1.0))
        .radius(CornerRadius::all(5.0))
        .padding(EdgeInsets::symmetric(10.0, 6.0))
}
