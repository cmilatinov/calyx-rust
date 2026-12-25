//! How elements get their place and size: anchors, rows that wrap, grids,
//! elements that fit, fill or stop at a limit, and one that paints itself. The
//! page never reads the size of the window.

use calyx_ui::{
    auto_grid, column, custom_paint, grid, row, sized_box, stack, text, wrapping_row, Anchor,
    CornerRadius, EdgeInsets, Element, JustifyContent, PaintCommand, ScrollArea, Theme, UiColor,
    UiFrame, UiLength, UiPoint, UiRect,
};

use super::{Page, PageView};
use crate::design::{action, caption, look_while, part, quiet, readable, readable_part, tile};

const ADD: &str = "layouts-add";
const REMOVE: &str = "layouts-remove";
const MOST_ITEMS: usize = 24;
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
/// The milliseconds of the last frames.
const FRAMES: [f32; 24] = [
    6.1, 6.3, 6.0, 6.8, 7.4, 6.6, 6.2, 6.1, 9.8, 7.1, 6.4, 6.2, 6.0, 6.5, 6.9, 12.4, 8.0, 6.7, 6.3,
    6.1, 6.2, 6.6, 6.4, 6.2,
];

pub struct Layouts {
    items: usize,
}

impl Default for Layouts {
    fn default() -> Self {
        Self { items: 7 }
    }
}

impl Page for Layouts {
    fn title(&self) -> &'static str {
        "Layouts"
    }

    fn description(&self) -> &'static str {
        "Elements that fit their content, fill the space or stop at a limit."
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        let secondary = theme.buttons.secondary;
        let buttons = row().gap(theme.spacing.sm).children([
            action(theme, "Add an item")
                .id(ADD)
                .look(look_while(secondary, self.items == MOST_ITEMS)),
            action(theme, "Remove one")
                .id(REMOVE)
                .look(look_while(secondary, self.items == 0)),
        ]);
        let first = vec![
            part(
                theme,
                "A row that wraps",
                "What finds no room goes to the next line.",
                column()
                    .width(UiLength::Fill)
                    .gap(theme.spacing.lg)
                    .children([buttons, self.wrapping(theme)]),
            ),
            part(
                theme,
                "Fits up to a limit",
                "The list grows with the same items to a height of 132. Then it scrolls.",
                self.limited(theme),
            ),
        ];
        let second = vec![
            readable_part(
                theme,
                "Anchors",
                "Children of a stack, each a little way in from its side.",
                anchors(theme),
            ),
            readable_part(
                theme,
                "Rows",
                "A row spreads its children, or they share its width.",
                rows(theme),
            ),
        ];
        let third = vec![
            readable_part(
                theme,
                "Columns",
                "The first is fixed, the second fills and the others fit.",
                scoreboard(theme),
            ),
            readable_part(
                theme,
                "As many as fit",
                "Slots at least 52 wide, which share what is left.",
                slots(theme),
            ),
            readable_part(
                theme,
                "Your own painting",
                "Drawn into the space the layout gives it.",
                chart(theme),
            ),
        ];
        view.body([view.columns(330.0, [first, second, third])])
    }

    fn update(&mut self, frame: &UiFrame) {
        if frame.clicked(ADD) {
            self.items = (self.items + 1).min(MOST_ITEMS);
        }
        if frame.clicked(REMOVE) {
            self.items = self.items.saturating_sub(1);
        }
    }
}

/// A label in a box that fits it.
fn chip(theme: &Theme, label: &str) -> Element {
    text(label)
        .background(theme.colors.muted.color)
        .radius(CornerRadius::all(theme.corners.sm))
        .padding(EdgeInsets::symmetric(10.0, theme.spacing.xs + 2.0))
}

impl Layouts {
    fn names(&self) -> impl Iterator<Item = &'static str> {
        ITEMS.into_iter().cycle().take(self.items)
    }

    fn wrapping(&self, theme: &Theme) -> Element {
        wrapping_row()
            .width(UiLength::Fill)
            .gap(theme.spacing.sm)
            .line_gap(theme.spacing.sm)
            .children(self.names().map(|name| chip(theme, name)))
    }

    fn limited(&self, theme: &Theme) -> Element {
        let lines = self.names().enumerate().map(|(index, name)| {
            let line = row()
                .width(UiLength::Fill)
                .justify_content(JustifyContent::SpaceBetween)
                .children([
                    text(name),
                    quiet(theme, format!("{} left", index * 7 % 5 + 1)),
                ]);
            readable(theme, format!("layouts-line:{index}"), line)
        });
        let list = ScrollArea::new("layouts-limited")
            .build()
            .width(UiLength::Fill)
            .max_height(UiLength::Px(132.0))
            .child(
                column()
                    .width(UiLength::Fill)
                    .gap(theme.spacing.sm)
                    .padding(EdgeInsets {
                        right: theme.spacing.lg,
                        ..EdgeInsets::ZERO
                    })
                    .children(lines),
            );
        tile(theme, list).width(UiLength::Fill)
    }
}

fn anchors(theme: &Theme) -> Element {
    let edge = theme.spacing.md;
    let places = [
        (Anchor::TopLeft, "Top left", edge, edge),
        (Anchor::TopCenter, "Top", 0.0, edge),
        (Anchor::TopRight, "Top right", -edge, edge),
        (Anchor::CenterLeft, "Left", edge, 0.0),
        (Anchor::Center, "Center", 0.0, 0.0),
        (Anchor::CenterRight, "Right", -edge, 0.0),
        (Anchor::BottomLeft, "Bottom left", edge, -edge),
        (Anchor::BottomCenter, "Bottom", 0.0, -edge),
        (Anchor::BottomRight, "Bottom right", -edge, -edge),
    ];
    stack()
        .width(UiLength::Fill)
        .height(UiLength::Px(168.0))
        .border(crate::design::floating_edge(theme))
        .radius(CornerRadius::all(theme.corners.md))
        .children(places.map(|(anchor, name, x, y)| {
            chip(theme, name).anchor(anchor).offset(UiPoint::new(x, y))
        }))
}

fn rows(theme: &Theme) -> Element {
    let block = || {
        sized_box()
            .width(UiLength::Px(40.0))
            .height(UiLength::Px(14.0))
            .radius(CornerRadius::all(3.0))
            .background(theme.colors.primary.color)
    };
    let spread = [
        ("Start", JustifyContent::Start),
        ("Center", JustifyContent::Center),
        ("End", JustifyContent::End),
        ("Between", JustifyContent::SpaceBetween),
    ];
    let spread = spread.map(|(name, place)| {
        let blocks = row()
            .width(UiLength::Fill)
            .gap(theme.spacing.sm)
            .justify_content(place)
            .children([block(), block(), block()]);
        (name, blocks)
    });
    let shares = row()
        .width(UiLength::Fill)
        .gap(theme.spacing.sm)
        .children([1.0, 2.0, 3.0].map(|share| {
            block()
                .width(UiLength::Auto)
                .flex_basis(UiLength::Px(0.0))
                .flex_grow(share)
        }));
    let percent = row()
        .width(UiLength::Fill)
        .child(block().width(UiLength::Percent(0.4)));
    let lines = spread
        .into_iter()
        .chain([("1 : 2 : 3", shares), ("40 percent", percent)]);
    let cells = lines.flat_map(|(name, content)| {
        [
            caption(theme, name).anchor(Anchor::CenterLeft),
            content.anchor(Anchor::CenterLeft),
        ]
    });
    grid([UiLength::Px(72.0), UiLength::Fill])
        .width(UiLength::Fill)
        .gap(theme.spacing.md)
        .line_gap(theme.spacing.md)
        .children(cells)
}

fn scoreboard(theme: &Theme) -> Element {
    let heads = ["", "Player", "Hits", "Points"].map(|name| caption(theme, name));
    let right = |cell: Element| cell.anchor(Anchor::TopRight);
    let [place, player, hits, points] = heads;
    let heads = [place, player, right(hits), right(points)];
    let cells = PLAYERS
        .iter()
        .enumerate()
        .flat_map(|(index, (name, hits, points))| {
            [
                quiet(theme, format!("{}", index + 1)),
                text(*name),
                right(text(hits.to_string())),
                right(text(points.to_string())),
            ]
        });
    let columns = [
        UiLength::Px(16.0),
        UiLength::Fill,
        UiLength::Auto,
        UiLength::Auto,
    ];
    grid(columns)
        .width(UiLength::Fill)
        .gap(theme.spacing.xl)
        .line_gap(theme.spacing.md)
        .children(heads)
        .children(cells)
}

fn slots(theme: &Theme) -> Element {
    let slots = (0..12).map(|index| {
        let count = caption(theme, format!("{}", index * 3 + 1));
        stack()
            .width(UiLength::Fill)
            .height(UiLength::Px(44.0))
            .background(theme.colors.muted.color)
            .radius(CornerRadius::all(theme.corners.sm))
            .padding(EdgeInsets::all(5.0))
            .child(count.anchor(Anchor::BottomRight))
    });
    auto_grid(52.0)
        .width(UiLength::Fill)
        .gap(theme.spacing.sm)
        .line_gap(theme.spacing.sm)
        .children(slots)
}

/// How long frames took, as a line over its area.
fn chart(theme: &Theme) -> Element {
    let color = theme.colors.primary.color;
    let grid = theme.colors.border;
    custom_paint(move |rect| paint_chart(rect, color, grid))
        .width(UiLength::Fill)
        .height(UiLength::Px(96.0))
}

fn paint_chart(rect: UiRect, color: UiColor, grid: UiColor) -> Vec<PaintCommand> {
    let most = 14.0;
    let point = |index: usize| {
        let along = index as f32 / (FRAMES.len() - 1) as f32;
        UiPoint::new(
            rect.min.x + along * rect.width(),
            rect.max.y - FRAMES[index] / most * rect.height(),
        )
    };
    let line = |start, end, color, width| PaintCommand::Line {
        start,
        end,
        color,
        width,
    };
    let mut commands: Vec<_> = (0..=3)
        .map(|part| {
            let y = rect.min.y + rect.height() * part as f32 / 3.0;
            let (start, end) = (UiPoint::new(rect.min.x, y), UiPoint::new(rect.max.x, y));
            line(start, end, grid, 1.0)
        })
        .collect();
    let points = (0..FRAMES.len()).flat_map(|index| {
        let top = point(index);
        [top, UiPoint::new(top.x, rect.max.y)]
    });
    let indices = (0..2 * FRAMES.len() as u32 - 2).flat_map(|first| [first, first + 1, first + 2]);
    commands.push(PaintCommand::ColorMesh {
        points: points.collect(),
        colors: vec![color.with_alpha(0.2); 2 * FRAMES.len()],
        indices: indices.collect(),
    });
    let lines = (1..FRAMES.len()).map(|index| line(point(index - 1), point(index), color, 1.5));
    commands.extend(lines);
    commands
}
