//! List rows for what lists are used for: a tree, servers to sort and join,
//! rows with a control of their own, rows that are switched, a grid and tabs.

use calyx_ui::{
    column, fitted_text, icon_button, row, tab_content, tab_controls, text, AlignItems, Anchor,
    CornerRadius, Easing, EdgeInsets, Element, JustifyContent, List, ListRow, Motion,
    PointerEventKind, PointerEvents, ScrollRequest, Theme, Transition, UiCursor, UiFrame, UiLength,
    UiPoint,
};

use super::{Held, Page, PageView};
use crate::design::{
    action, caption, check_box, choice, fact, icon, look_while, part, property, quiet, quiet_look,
    row_look, swatch, CONTROL_HEIGHT,
};
use crate::hierarchy::Hierarchy;

struct Server {
    name: &'static str,
    map: &'static str,
    ping: u32,
    players: u32,
}

const fn server(name: &'static str, map: &'static str, ping: u32, players: u32) -> Server {
    Server {
        name,
        map,
        ping,
        players,
    }
}

const PLACES: u32 = 16;
const SERVERS: [Server; 6] = [
    server("Harbour", "Old quarry", 24, 12),
    server("Ada's evening round for everyone", "Orchard", 38, 7),
    server("Northern lights", "Salt flats", 51, 3),
    server("Full house", "Harbour", 12, PLACES),
    server("Lighthouse", "Windmill", 90, 9),
    server("Late shift", "Red canyon", 43, 1),
];
const ORDERS: [(&str, &str); 3] = [
    ("lists-by-name", "Name"),
    ("lists-by-ping", "Ping"),
    ("lists-by-players", "Players"),
];
const LOADOUT: [(&str, &str, &str, u32); 4] = [
    ("Armor-piercing shell", "Goes through a crate", "target", 5),
    ("Smoke", "Hides you for six seconds", "smoke", 3),
    ("Repair kit", "Gives back 40 health", "wrench", 2),
    ("Boost", "Drives three times as fast", "bolt", 3),
];
const RULES: [&str; 4] = ["Friendly fire", "Respawn", "Fog", "Show the names"];
const TABS: [(&str, &str); 3] = [
    ("lists-tab-video", "Video"),
    ("lists-tab-audio", "Audio"),
    ("lists-tab-controls", "Controls"),
];
const TREE_HEIGHT: f32 = 520.0;
/// How many tiles the grid has, how wide one is at least, how high it is, and how high
/// the grid is.
const TILES: usize = 1_000;
const TILE_WIDTH: f32 = 84.0;
const TILE_HEIGHT: f32 = 72.0;
const GRID_HEIGHT: f32 = 204.0;
const SHAPES: [&str; 4] = ["cube", "sun", "camera", "scene"];
/// How high a row of two lines is.
const TALL: f32 = 46.0;

const APPEAR: Motion = Motion::new(Transition::new(0.18, Easing::EaseOut))
    .opacity(0.0)
    .offset(UiPoint::new(0.0, 6.0));

pub struct Lists {
    hierarchy: Hierarchy,
    order: &'static str,
    selected: usize,
    tile: usize,
    joined: Option<usize>,
    counts: [u32; LOADOUT.len()],
    rules: [bool; RULES.len()],
    tab: &'static str,
}

impl Default for Lists {
    fn default() -> Self {
        Self {
            hierarchy: Hierarchy::default(),
            order: ORDERS[1].0,
            selected: 0,
            tile: 1,
            joined: None,
            counts: [3, 1, 2, 0],
            rules: [false, true, true, false],
            tab: TABS[0].0,
        }
    }
}

fn server_id(index: usize) -> String {
    format!("lists-server:{index}")
}

fn join_id(index: usize) -> String {
    format!("lists-join:{index}")
}

fn less_id(index: usize) -> String {
    format!("lists-less:{index}")
}

fn more_id(index: usize) -> String {
    format!("lists-more:{index}")
}

fn tile_id(index: usize) -> String {
    format!("lists-tile:{index}")
}

fn rule_id(index: usize) -> String {
    format!("lists-rule:{index}")
}

impl Page for Lists {
    fn title(&self) -> &'static str {
        "Lists and tabs"
    }

    fn description(&self) -> &'static str {
        "Rows with icons, states and controls of their own."
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        let tree = self
            .hierarchy
            .build(view.ui, theme, "")
            .height(UiLength::Px(TREE_HEIGHT));
        let first = vec![part(
            theme,
            "A tree",
            "Drag a row before, into or after another one. Ctrl and a click add a row, Shift \
             chooses a range. By keyboard, Space adds a row and Shift with an arrow goes on. The \
             triggers of a gamepad stand for both keys.",
            tree,
        )];
        let second = vec![
            part(
                theme,
                "Servers",
                "Rows slide to their new place. A full server takes no click.",
                self.servers(theme),
            ),
            part(
                theme,
                "A grid",
                "A thousand tiles in as many columns as fit. Only those in view are built.",
                self.grid(view),
            ),
        ];
        let third = vec![
            part(
                theme,
                "Rows with a control",
                "Buttons at the end of a row change its count.",
                self.loadout(theme),
            ),
            part(
                theme,
                "Rows that switch",
                "The whole row is the target.",
                self.rules(theme),
            ),
            part(
                theme,
                "Tabs",
                "The buttons and what they show are two elements.",
                self.tabs(theme),
            ),
        ];
        view.columns(320.0, [first, second, third])
    }

    fn hold(&mut self, held: Held) {
        self.hierarchy.hold(held);
    }

    fn update(&mut self, frame: &UiFrame) {
        self.hierarchy.update(frame, "");
        for (id, _) in ORDERS {
            if frame.clicked(id) {
                self.order = id;
            }
        }
        for (id, _) in TABS {
            if frame.clicked(id) {
                self.tab = id;
            }
        }
        for index in 0..SERVERS.len() {
            let joins = frame.clicked(join_id(index));
            if joins || frame.clicked(server_id(index)) {
                self.selected = index;
            }
            if joins {
                self.joined = (self.joined != Some(index)).then_some(index);
            }
        }
        let mut clicked = frame.clicked_ids();
        let tile = clicked.find_map(|id| id.as_str().strip_prefix("lists-tile:")?.parse().ok());
        self.tile = tile.unwrap_or(self.tile);
        for (index, (.., most)) in LOADOUT.iter().enumerate() {
            let count = &mut self.counts[index];
            if frame.clicked(less_id(index)) {
                *count = count.saturating_sub(1);
            }
            if frame.clicked(more_id(index)) {
                *count = (*count + 1).min(*most);
            }
        }
        for (index, is_on) in self.rules.iter_mut().enumerate() {
            *is_on ^= frame.clicked(rule_id(index));
        }
    }

    fn take_scroll(&mut self) -> Option<ScrollRequest> {
        self.hierarchy.take_scroll()
    }

    fn take_focus(&mut self) -> Option<String> {
        self.hierarchy.take_focus()
    }
}

/// A name over a line that says more.
fn two_lines(theme: &Theme, name: Element, note: Element) -> Element {
    column()
        .width(UiLength::Fill)
        .gap(theme.borders.thin)
        .children([name.width(UiLength::Fill), note])
}

impl Lists {
    fn servers(&self, theme: &Theme) -> Element {
        let mut order: Vec<_> = (0..SERVERS.len()).collect();
        order.sort_by_key(|&index| {
            let Server { ping, players, .. } = SERVERS[index];
            match self.order {
                "lists-by-ping" => ping,
                "lists-by-players" => PLACES - players,
                _ => 0,
            }
        });
        if self.order == ORDERS[0].0 {
            order.sort_by_key(|&index| SERVERS[index].name);
        }
        let orders = ORDERS.map(|(id, name)| choice(theme, id, name, self.order == id));
        let head = row()
            .gap(theme.spacing.xs)
            .align_items(AlignItems::Center)
            .child(quiet(theme, "Sort by").padding(EdgeInsets {
                right: theme.spacing.xs,
                ..EdgeInsets::ZERO
            }))
            .children(orders);
        let rows = order.into_iter().map(|index| self.server(theme, index));
        column()
            .width(UiLength::Fill)
            .gap(theme.spacing.lg)
            .children([
                head,
                column()
                    .width(UiLength::Fill)
                    .gap(theme.spacing.xs + 1.0)
                    .children(rows),
            ])
    }

    fn server(&self, theme: &Theme, index: usize) -> Element {
        let Server {
            name,
            map,
            ping,
            players,
        } = SERVERS[index];
        let is_full = players == PLACES;
        let is_joined = self.joined == Some(index);
        let off = theme.list_row.disabled.text;
        let shade = |color| if is_full { off } else { color };
        let muted = shade(theme.colors.muted.on);
        let label = if is_joined { "Leave" } else { "Join" };
        let end = row()
            .gap(theme.spacing.lg)
            .align_items(AlignItems::Center)
            .children([
                column().align_items(AlignItems::End).children([
                    text(format!("{players} / {PLACES}"))
                        .text_color(shade(theme.colors.surface.on)),
                    caption(theme, format!("{ping} ms")).text_color(muted),
                ]),
                action(theme, label)
                    .id(join_id(index))
                    .disabled(is_full)
                    .width(UiLength::Px(58.0))
                    .stop_going_up(PointerEventKind::Click),
            ]);
        let mark = if is_joined {
            theme.colors.primary.color
        } else {
            muted
        };
        let main = two_lines(
            theme,
            fitted_text(name, 11.0).text_color(shade(theme.colors.surface.on)),
            caption(theme, map).text_color(muted),
        );
        ListRow::new(main)
            .leading(icon("flag", 18.0, mark).flex_shrink(0.0))
            .trailing(end)
            .build()
            .look(row_look(theme))
            .id(server_id(index))
            .movement(Transition::new(0.3, Easing::EaseInOut))
            .selected(index == self.selected)
            .disabled(is_full)
            .width(UiLength::Fill)
            .height(UiLength::Px(TALL))
            .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
            .gap(theme.spacing.lg)
            .align_items(AlignItems::Center)
    }

    fn grid(&self, view: PageView) -> Element {
        let theme = view.theme;
        List::grid("lists-grid", TILE_WIDTH, TILE_HEIGHT, TILES)
            .gap(theme.spacing.xs)
            .build(view.ui, |index| {
                let color = theme.colors.muted.on;
                column()
                    .id(tile_id(index))
                    .cursor(UiCursor::Hand)
                    .look(row_look(theme))
                    .selected(index == self.tile)
                    .radius(CornerRadius::all(theme.corners.sm))
                    .align_items(AlignItems::Center)
                    .justify_content(JustifyContent::Center)
                    .gap(theme.spacing.sm)
                    .children([
                        icon(SHAPES[index % SHAPES.len()], 24.0, color),
                        caption(theme, format!("Asset {}", index + 1)),
                    ])
            })
            .width(UiLength::Fill)
            .height(UiLength::Px(GRID_HEIGHT))
    }

    fn loadout(&self, theme: &Theme) -> Element {
        let rows = LOADOUT
            .iter()
            .enumerate()
            .map(|(index, (name, note, mark, most))| {
                let count = self.counts[index];
                let step = |id: String, name: &str, is_end: bool| {
                    icon_button(name)
                        .id(id)
                        .look(look_while(quiet_look(theme), is_end))
                        .width(UiLength::Px(24.0))
                        .height(UiLength::Px(24.0))
                        .padding(EdgeInsets::all(5.0))
                };
                let stepper = row().align_items(AlignItems::Center).children([
                    step(less_id(index), "minus", count == 0),
                    text(count.to_string())
                        .width(UiLength::Px(20.0))
                        .text_anchor(Anchor::Center),
                    step(more_id(index), "plus", count == *most),
                ]);
                let color = if count > 0 {
                    theme.colors.primary.color
                } else {
                    theme.colors.muted.on
                };
                ListRow::new(two_lines(theme, text(*name), caption(theme, *note)))
                    .leading(icon(mark, 18.0, color).flex_shrink(0.0))
                    .trailing(stepper)
                    .build()
                    .look(row_look(theme))
                    .width(UiLength::Fill)
                    .height(UiLength::Px(TALL))
                    .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
                    .gap(theme.spacing.lg)
                    .align_items(AlignItems::Center)
            });
        column()
            .width(UiLength::Fill)
            .gap(theme.borders.thin)
            .children(rows)
    }

    fn rules(&self, theme: &Theme) -> Element {
        let rows = RULES.iter().enumerate().map(|(index, name)| {
            // The row takes the click, and the box only shows the state.
            let state = check_box("", self.rules[index])
                .tab_stop(false)
                .pointer_events(PointerEvents::None);
            ListRow::new(text(*name))
                .trailing(state)
                .build()
                .look(row_look(theme))
                .id(rule_id(index))
                .width(UiLength::Fill)
                .height(UiLength::Px(CONTROL_HEIGHT))
                .padding(EdgeInsets {
                    left: theme.spacing.md,
                    ..EdgeInsets::ZERO
                })
                .align_items(AlignItems::Center)
        });
        column()
            .width(UiLength::Fill)
            .gap(theme.borders.thin)
            .children(rows)
    }

    fn tabs(&self, theme: &Theme) -> Element {
        let line = |name: &str, value: &str| fact(theme, name, 110.0, value);
        let accent = theme.colors.primary.color;
        let team = row()
            .gap(theme.spacing.md)
            .height(UiLength::Px(CONTROL_HEIGHT))
            .align_items(AlignItems::Center)
            .children([swatch(accent), text("Your team")]);
        let content = |lines: Vec<Element>| {
            column()
                .id(format!("lists-content:{}", self.tab))
                .pointer_events(PointerEvents::None)
                .enter(APPEAR)
                .width(UiLength::Fill)
                .children(lines)
        };
        let content = tab_content(
            self.tab,
            [
                (
                    TABS[0].0,
                    content(vec![
                        line("Resolution", "2560 x 1440"),
                        line("Shadows", "Soft"),
                    ]),
                ),
                (
                    TABS[1].0,
                    content(vec![
                        line("Music", "40 percent"),
                        line("Effects", "80 percent"),
                    ]),
                ),
                (
                    TABS[2].0,
                    content(vec![
                        line("Mouse speed", "1.4"),
                        property(theme, "Marker color", 110.0, team),
                    ]),
                ),
            ],
        );
        column()
            .width(UiLength::Fill)
            .gap(theme.spacing.md)
            .children([
                tab_controls(theme, self.tab, TABS),
                content.width(UiLength::Fill),
            ])
    }
}
