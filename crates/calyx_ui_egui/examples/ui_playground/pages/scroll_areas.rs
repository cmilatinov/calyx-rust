//! Lists higher than their space: scrolled with the wheel, the bar and focus,
//! one that stays at its end, and one inside the page, which scrolls itself.

use std::collections::VecDeque;

use calyx_ui::{
    column, row, text, AlignItems, CornerRadius, EdgeInsets, Element, List, ListRow, ScrollArea,
    ScrollRequest, TextField, Theme, UiFrame, UiLength,
};

use super::{Page, PageView};
use crate::design::{
    action, caption, check_box, icon, option_room, part, quiet, readable, row_look, strong, tile,
    CONTROL_HEIGHT,
};
use crate::fields::styled;

const MAPS: [&str; 8] = [
    "Harbour",
    "Old quarry",
    "Northern lights",
    "Salt flats",
    "Orchard",
    "Lighthouse",
    "Windmill",
    "Red canyon",
];
const ROWS: usize = 10_000;
const LIST: &str = "scroll-list";
const RENAME: &str = "scroll-rename";
const FIRST: &str = "scroll-first";
const MIDDLE: &str = "scroll-middle";
const LAST: &str = "scroll-last";
const SAY: &str = "scroll-say";
const PAUSE: &str = "scroll-pause";
const LINES: [&str; 6] = [
    "Ada joined the blue team",
    "Li destroyed a crate",
    "Grace captured the flag",
    "Maximiliane is out of shells",
    "Blaise repaired the bridge",
    "Emmy left the match",
];
const SECONDS_PER_LINE: f32 = 1.5;
/// How many lines the log keeps.
const LOG_LINES: usize = 100;
/// What a panel has beside its list, and the least height of the list.
const AROUND_LIST: f32 = 172.0;
const LEAST_HEIGHT: f32 = 220.0;
const GRAPHICS: [&str; 10] = [
    "Shadows",
    "Fog",
    "Bloom",
    "Grass",
    "Water",
    "Particles",
    "Track marks",
    "Outlines",
    "Vignette",
    "Film grain",
];

pub struct ScrollAreas {
    names: Vec<String>,
    selected: usize,
    /// The row whose name is a text field.
    renamed: Option<usize>,
    /// The last lines of the log, with the number of each.
    log: VecDeque<(usize, String)>,
    /// Seconds until the next line of the log.
    wait: f32,
    is_paused: bool,
    graphics: [bool; GRAPHICS.len()],
    focus: Option<String>,
    /// The row that comes into view next.
    scroll: Option<usize>,
}

impl Default for ScrollAreas {
    fn default() -> Self {
        let mut page = Self {
            names: MAPS
                .into_iter()
                .cycle()
                .take(ROWS)
                .map(str::to_owned)
                .collect(),
            selected: 2,
            renamed: None,
            log: VecDeque::new(),
            wait: SECONDS_PER_LINE,
            is_paused: false,
            graphics: [true; GRAPHICS.len()],
            focus: None,
            scroll: None,
        };
        (0..14).for_each(|_| page.say());
        page
    }
}

fn graphics_id(name: &str) -> String {
    format!("scroll-graphics:{name}")
}

fn row_id(index: usize) -> String {
    format!("scroll-row:{index}")
}

impl Page for ScrollAreas {
    fn title(&self) -> &'static str {
        "Scroll areas"
    }

    fn description(&self) -> &'static str {
        "Content higher than its space, with the wheel, a bar and focus."
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        let height = (view.size.height - AROUND_LIST).max(LEAST_HEIGHT);
        let first = vec![part(
            theme,
            "A long list",
            "Turn the wheel, drag the bar, or move focus past the last row in view. Click a \
             selected row to rename it. Only the rows in view are built.",
            self.list(view, height),
        )];
        let second = vec![part(
            theme,
            "A log",
            "It follows new lines until you scroll away from the end.",
            self.log(theme, height),
        )];
        let third = vec![
            part(
                theme,
                "Focus",
                "Press Tab or the D-pad: the area scrolls to what gets focus.",
                self.graphics(theme),
            ),
            part(
                theme,
                "Text",
                "The bar here is wider than the theme's. It is brighter under the pointer.",
                rules(theme),
            ),
            part(
                theme,
                "Inside another",
                "The wheel scrolls the page only outside of an area that scrolls.",
                nested(theme),
            ),
        ];
        view.columns(300.0, [first, second, third])
    }

    fn update(&mut self, frame: &UiFrame) {
        if let Some((name, renamed)) = frame.text(RENAME).zip(self.renamed) {
            name.clone_into(&mut self.names[renamed]);
            // It was submitted, or lost focus to a press or by scrolling away.
            if !frame.response(RENAME).focused {
                self.renamed = None;
            }
        }
        let mut clicked = frame.clicked_ids();
        let clicked = clicked.find_map(|id| id.as_str().strip_prefix("scroll-row:")?.parse().ok());
        if let Some(index) = clicked {
            if index == self.selected {
                self.renamed = Some(index);
                self.focus = Some(RENAME.to_owned());
            }
            self.selected = index;
        }
        for (id, index) in [(FIRST, 0), (MIDDLE, ROWS / 2), (LAST, ROWS - 1)] {
            if frame.clicked(id) {
                self.focus = Some(row_id(index));
                self.scroll = Some(index);
            }
        }
        for (name, is_on) in GRAPHICS.iter().zip(&mut self.graphics) {
            *is_on ^= frame.clicked(graphics_id(name));
        }
        if frame.clicked(SAY) {
            self.say();
        }
        self.is_paused ^= frame.clicked(PAUSE);
    }

    fn tick(&mut self, seconds: f32) {
        if self.is_paused {
            return;
        }
        self.wait -= seconds;
        if self.wait <= 0.0 {
            self.wait = SECONDS_PER_LINE;
            self.say();
        }
    }

    fn take_scroll(&mut self) -> Option<ScrollRequest> {
        let list = LIST.into();
        self.scroll.take().map(|row| ScrollRequest { list, row })
    }

    fn take_focus(&mut self) -> Option<String> {
        self.focus.take()
    }
}

/// `content` in an area with room for the bar at its right.
fn area(theme: &Theme, id: &str, height: f32, content: Element) -> Element {
    let beside = theme.scroll_bar.width + theme.spacing.xs;
    ScrollArea::new(id)
        .build()
        .width(UiLength::Fill)
        .height(UiLength::Px(height))
        .background(theme.colors.muted.color)
        .radius(CornerRadius::all(theme.corners.sm))
        .child(content.width(UiLength::Fill).padding(EdgeInsets {
            right: beside,
            ..EdgeInsets::all(theme.spacing.xs)
        }))
}

impl ScrollAreas {
    fn say(&mut self) {
        let number = self.log.back().map_or(0, |(last, _)| last + 1);
        let seconds = 9 * number;
        let line = LINES[number % LINES.len()];
        let line = format!("{:02}:{:02}  {line}", seconds / 60, seconds % 60);
        if self.log.len() == LOG_LINES {
            self.log.pop_front();
        }
        self.log.push_back((number, line));
    }

    fn list(&self, view: PageView, height: f32) -> Element {
        let theme = view.theme;
        let rows = List::new(LIST, CONTROL_HEIGHT, ROWS).gap(theme.borders.thin);
        let rows = rows.build(view.ui, |index| {
            let name = &self.names[index];
            if self.renamed == Some(index) {
                return styled(theme, TextField::new(RENAME, name).build());
            }
            let muted = theme.colors.muted.on;
            ListRow::new(text(name))
                .leading(icon("flag", 15.0, muted))
                .trailing(caption(theme, format!("{}", index + 1)))
                .build()
                .look(row_look(theme))
                .id(row_id(index))
                .selected(index == self.selected)
                .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
                .gap(theme.spacing.md)
                .align_items(AlignItems::Center)
        });
        let list = column()
            .width(UiLength::Fill)
            .height(UiLength::Px(height))
            .background(theme.colors.muted.color)
            .radius(CornerRadius::all(theme.corners.sm))
            .padding(EdgeInsets {
                right: 2.0,
                ..EdgeInsets::all(theme.spacing.xs)
            })
            .child(rows.width(UiLength::Fill).height(UiLength::Fill));
        let jumps = [(FIRST, "First"), (MIDDLE, "Middle"), (LAST, "Last")];
        let jumps = jumps.map(|(id, name)| action(theme, name).id(id));
        column()
            .width(UiLength::Fill)
            .gap(theme.spacing.lg)
            .children([
                list,
                row()
                    .gap(theme.spacing.sm)
                    .align_items(AlignItems::Center)
                    .child(quiet(theme, "Focus the row"))
                    .children(jumps),
            ])
    }

    fn graphics(&self, theme: &Theme) -> Element {
        let lines = GRAPHICS.iter().zip(self.graphics).map(|(name, is_on)| {
            option_room(theme, check_box(name, is_on))
                .id(graphics_id(name))
                .height(UiLength::Px(CONTROL_HEIGHT))
        });
        let lines = column()
            .gap(theme.borders.thin)
            .children(lines)
            .padding(EdgeInsets {
                left: theme.spacing.md,
                ..EdgeInsets::ZERO
            });
        let content = column().width(UiLength::Fill).child(lines);
        area(theme, "scroll-graphics", 132.0, content)
    }

    fn log(&self, theme: &Theme, height: f32) -> Element {
        let lines = self.log.iter().map(|(number, line)| {
            readable(theme, format!("scroll-line:{number}"), text(line)).width(UiLength::Fill)
        });
        let lines = column().gap(theme.spacing.xs).children(lines);
        let beside = theme.scroll_bar.width + theme.spacing.xs;
        let log = ScrollArea::new("scroll-log")
            .stick_to_end()
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Px(height))
            .background(theme.colors.muted.color)
            .radius(CornerRadius::all(theme.corners.sm))
            .child(lines.width(UiLength::Fill).padding(EdgeInsets {
                right: beside,
                ..EdgeInsets::all(theme.spacing.md)
            }));
        let pause = if self.is_paused { "Go on" } else { "Pause" };
        column()
            .width(UiLength::Fill)
            .gap(theme.spacing.lg)
            .children([
                log,
                row().gap(theme.spacing.sm).children([
                    action(theme, "Add a line").id(SAY),
                    action(theme, pause).id(PAUSE),
                ]),
            ])
    }
}

fn rules(theme: &Theme) -> Element {
    let rules = [
        (
            "Goal",
            "The first team with three flags wins. After ten minutes the team with more flags does.",
        ),
        (
            "Flags",
            "Drive over the flag of the other team to pick it up, and bring it to your own base. \
             A tank that carries one is slower and shows on every map.",
        ),
        (
            "Repairs",
            "Stand still beside the bridge for three seconds. A hit stops the repair.",
        ),
        (
            "Leaving",
            "A player who leaves can come back within a minute. Then someone else takes the place.",
        ),
    ];
    let rules = rules.map(|(name, rule)| {
        let rule = column()
            .width(UiLength::Fill)
            .gap(theme.spacing.xs)
            .children([
                strong(theme, name),
                quiet(theme, rule).width(UiLength::Fill).text_wrap(true),
            ]);
        readable(theme, format!("scroll-rule:{name}"), rule)
    });
    let content = column()
        .width(UiLength::Fill)
        .gap(theme.spacing.lg)
        .padding(EdgeInsets {
            right: 20.0,
            ..EdgeInsets::ZERO
        })
        .children(rules);
    let area = ScrollArea::new("scroll-rules")
        .bar_width(10.0)
        .bar_color(theme.colors.primary.color.with_alpha(0.5))
        .build()
        .width(UiLength::Fill)
        .height(UiLength::Px(150.0))
        .child(content);
    tile(theme, area).width(UiLength::Fill)
}

fn nested(theme: &Theme) -> Element {
    let line = |area: &str, name: &str| {
        readable(theme, format!("scroll-{area}:{name}"), quiet(theme, name)).width(UiLength::Fill)
    };
    let inner = MAPS.map(|name| line("inner", name));
    let inner = column().gap(theme.spacing.xs).children(inner);
    let inner = area(theme, "scroll-inner", 84.0, inner).background(theme.colors.surface.color);
    let content = column()
        .gap(theme.spacing.md)
        .child(text("Maps of this week"))
        .child(inner)
        .child(text("Maps of last week"))
        .children(MAPS.map(|name| line("outer", name)));
    area(theme, "scroll-outer", 150.0, content)
}
