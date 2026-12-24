//! Panels, buttons, list rows, fitted text and tabs in the theme's own looks.

use calyx_engine::ui::{
    button, column, fitted_text, grid, icon_button, image, labeled_icon_button, panel, row,
    tab_content, tab_controls, text, AlignItems, Anchor, EdgeInsets, Element, ListRow,
    PointerEventKind, ScrollArea, Theme, UiFrame, UiLength,
};

use super::{Page, PageView};

const TABS: [(&str, &str); 3] = [
    ("widgets-tab-video", "Video"),
    ("widgets-tab-audio", "Audio"),
    ("widgets-tab-controls", "Controls"),
];
const SERVERS: [(&str, u32); 8] = [
    ("Harbour", 24),
    ("Old quarry, now with a much longer name than fits", 38),
    ("Northern lights", 51),
    ("Full house", 12),
    ("Salt flats", 77),
    ("Orchard", 43),
    ("Lighthouse", 90),
    ("Windmill", 65),
];
/// The server nobody can join, whose row is disabled.
const FULL: usize = 3;
const LONG_NAME: &str = "Bartholomew the Magnificent";

pub struct Widgets {
    tab: &'static str,
    server: usize,
    /// What the player clicked last.
    clicked: String,
}

impl Default for Widgets {
    fn default() -> Self {
        Self {
            tab: TABS[0].0,
            server: 0,
            clicked: "nothing yet".to_owned(),
        }
    }
}

fn server_id(index: usize) -> String {
    format!("widgets-server-{index}")
}

fn join_id(index: usize) -> String {
    format!("widgets-join-{index}")
}

fn title(theme: &Theme, value: &str) -> Element {
    text(value).text_style(theme.text.title)
}

fn note(theme: &Theme, value: impl Into<String>) -> Element {
    text(value).text_style(theme.text.caption)
}

fn icon(name: &str) -> Element {
    let side = UiLength::Px(20.0);
    image(name).width(side).height(side)
}

/// Every role with a label, an icon and both, and in its fixed states.
fn buttons(theme: &Theme) -> Element {
    let looks = theme.buttons;
    let roles = [
        ("Primary", "play", looks.primary),
        ("Secondary", "refresh", looks.secondary),
        ("Destructive", "close", looks.destructive),
        ("Choice", "check", looks.choice),
    ];
    let cells = roles.into_iter().flat_map(|(name, icon, look)| {
        let id = |kind: &str| format!("widgets-{name}-{kind}");
        [
            button(name).id(id("label")).look(look),
            labeled_icon_button(icon, name).id(id("both")).look(look),
            icon_button(icon).id(id("icon")).look(look),
            labeled_icon_button(icon, "Selected")
                .id(id("selected"))
                .look(look)
                .selected(true),
            labeled_icon_button(icon, "Disabled")
                .id(id("disabled"))
                .look(look)
                .disabled(true),
        ]
    });
    panel().children([
        title(theme, "Buttons"),
        grid([UiLength::Auto; 5])
            .gap(theme.spacing.md)
            .line_gap(theme.spacing.md)
            .children(cells),
    ])
}

/// One name in less and less space.
fn names(theme: &Theme) -> Element {
    let lines = [240.0, 180.0, 130.0, 80.0].into_iter().flat_map(|width| {
        let name = fitted_text(LONG_NAME, 11.0)
            .text_style(theme.text.label)
            .font_size(18.0)
            .width(UiLength::Px(width))
            .background(theme.colors.muted.color);
        [
            note(theme, format!("{width} wide")).anchor(Anchor::CenterLeft),
            name,
        ]
    });
    panel().children([
        title(theme, "Fitted text"),
        grid([UiLength::Auto; 2])
            .gap(theme.spacing.lg)
            .line_gap(theme.spacing.md)
            .children(lines),
    ])
}

fn tab_page(theme: &Theme, lines: [&str; 3]) -> Element {
    column()
        .gap(theme.spacing.md)
        .children(lines.map(|line| note(theme, line)))
}

impl Widgets {
    fn servers(&self, theme: &Theme) -> Element {
        let rows = SERVERS.iter().enumerate().map(|(index, (name, ping))| {
            let full = index == FULL;
            let disabled = theme.list_row.disabled.text;
            let ping_color = if full {
                disabled
            } else {
                theme.text.caption.color
            };
            let end = row()
                .gap(theme.spacing.md)
                .align_items(AlignItems::Center)
                .children([
                    note(theme, format!("{ping} ms")).text_color(ping_color),
                    button("Join")
                        .id(join_id(index))
                        .disabled(full)
                        .stop_going_up(PointerEventKind::Click),
                ]);
            let color = if full {
                disabled
            } else {
                theme.colors.surface.on
            };
            ListRow::new(fitted_text(*name, 12.0).text_color(color))
                .leading(icon("flag").text_color(color))
                .trailing(end)
                .build()
                .id(server_id(index))
                .width(UiLength::Fill)
                .selected(index == self.server)
                .disabled(full)
        });
        // The bar lies over the right edge, so the rows leave it room.
        let list = ScrollArea::new("widgets-servers")
            .build()
            .height(UiLength::Fill)
            .width(UiLength::Fill)
            .gap(theme.spacing.xs)
            .padding(EdgeInsets::all(theme.spacing.xs))
            .children(rows.map(|row| {
                column()
                    .width(UiLength::Fill)
                    .padding(EdgeInsets {
                        right: theme.scroll_bar.width + theme.spacing.sm,
                        ..EdgeInsets::ZERO
                    })
                    .child(row)
            }));
        panel()
            .width(UiLength::Px(440.0))
            .height(UiLength::Fill)
            .children([
                title(theme, "List rows in a scroll area"),
                list,
                note(theme, "The row under Northern lights is disabled."),
            ])
    }

    fn settings(&self, theme: &Theme) -> Element {
        let content = tab_content(
            self.tab,
            [
                (
                    TABS[0].0,
                    tab_page(theme, ["Resolution", "Shadows", "Field of view"]),
                ),
                (
                    TABS[1].0,
                    tab_page(theme, ["Music", "Effects", "Voice chat"]),
                ),
                (
                    TABS[2].0,
                    tab_page(theme, ["Mouse speed", "Invert the camera", "Key bindings"]),
                ),
            ],
        );
        panel().children([
            title(theme, "Selected tab"),
            content.width(UiLength::Px(240.0)),
        ])
    }
}

impl Page for Widgets {
    fn title(&self) -> &'static str {
        "Lists and tabs"
    }

    fn description(&self) -> &'static str {
        "List rows, tabs and text that shrinks to fit."
    }

    fn icon(&self) -> &'static str {
        "list"
    }

    fn build(&self, view: PageView) -> Element {
        let theme = &self.theme();
        let top = row()
            .gap(theme.spacing.lg)
            .align_items(AlignItems::Center)
            .children([
                tab_controls(theme, self.tab, TABS),
                note(theme, format!("Clicked last: {}", self.clicked)),
            ]);
        let left = column().gap(theme.spacing.lg).children([
            buttons(theme),
            row()
                .gap(theme.spacing.lg)
                .children([names(theme), self.settings(theme)]),
        ]);
        column()
            .width(UiLength::Px(view.size.width))
            .height(UiLength::Px(view.size.height))
            .padding(EdgeInsets::all(theme.spacing.xl))
            .gap(theme.spacing.lg)
            .children([
                top,
                row()
                    .gap(theme.spacing.lg)
                    .height(UiLength::Fill)
                    .children([left, self.servers(theme)]),
            ])
    }

    fn update(&mut self, frame: &UiFrame) {
        for (id, _) in TABS {
            if frame.clicked(id) {
                self.tab = id;
            }
        }
        if let Some(server) = (0..SERVERS.len()).find(|&index| frame.clicked(server_id(index))) {
            self.server = server;
        }
        if let Some(id) = frame.clicked_ids().next() {
            if let Some(name) = id.as_str().strip_prefix("widgets-") {
                self.clicked = name.to_owned();
            }
        }
    }
}
