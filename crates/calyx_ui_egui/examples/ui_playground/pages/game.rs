//! A match in progress: a HUD over a picture of an arena, with teams, a clock, a
//! map, news, abilities that recharge, a scoreboard and a pause menu.

use calyx_ui::{
    column, container, grid, icon_button, row, sized_box, stack, text, AlignItems, Anchor,
    CornerRadius, Dialog, Easing, EdgeInsets, Element, Motion, PointerEvents, TextOutline, Theme,
    Transition, UiColor, UiFrame, UiLength, UiPoint,
};

use super::{Page, PageView};
use crate::arena::{self, Shown};
use crate::design::{
    action, caption, floating, hairline, icon, look_while, meter, quiet, strong, swatch, title,
    BLUE_TEAM, DIALOG_MOTION, POPUP_MOTION, RED_TEAM,
};

const MATCH_SECONDS: f32 = 7.0 * 60.0 + 42.0;
const FULL_HEALTH: f32 = 100.0;
/// How long a line of news and a number over the arena stay.
const NEWS_SECONDS: f32 = 6.0;
const HIT_SECONDS: f32 = 0.9;
const MOST_NEWS: usize = 4;
/// How long the tank takes to drive down the road and back, and with a boost.
const DRIVE_SECONDS: f32 = 26.0;
const BOOSTED_SECONDS: f32 = 9.0;
const BOOST: f32 = 4.0;

const SCORES: &str = "game-scores";
const SCOREBOARD: &str = "game-scoreboard";
const CLOSE: &str = "game-close-scores";
const PAUSE: &str = "game-pause";
const MENU: &str = "game-menu";
const RESUME: &str = "game-resume";
const RESTART: &str = "game-restart";

struct Ability {
    id: &'static str,
    name: &'static str,
    note: &'static str,
    icon: &'static str,
    /// Seconds until it can be used again.
    recharge: f32,
    uses: u32,
}

const ABILITIES: [Ability; 4] = [
    Ability {
        id: "game-fire",
        name: "Fire",
        note: "Hits the crates beside the road",
        icon: "target",
        recharge: 1.5,
        uses: 12,
    },
    Ability {
        id: "game-smoke",
        name: "Smoke",
        note: "Hides you for six seconds",
        icon: "smoke",
        recharge: 8.0,
        uses: 2,
    },
    Ability {
        id: "game-repair",
        name: "Repair",
        note: "Gives back 40 health",
        icon: "wrench",
        recharge: 12.0,
        uses: 3,
    },
    Ability {
        id: "game-boost",
        name: "Boost",
        note: "Drives three times as fast",
        icon: "bolt",
        recharge: 10.0,
        uses: 3,
    },
];
const FIRE: usize = 0;
const SMOKE: usize = 1;
const REPAIR: usize = 2;
const SPEED: usize = 3;

struct Player {
    name: &'static str,
    is_blue: bool,
    hits: u32,
    points: u32,
    /// Where the player is on the map.
    at: (f32, f32),
}

const fn player(
    name: &'static str,
    is_blue: bool,
    hits: u32,
    points: u32,
    at: (f32, f32),
) -> Player {
    Player {
        name,
        is_blue,
        hits,
        points,
        at,
    }
}

/// The first is the one who plays.
const PLAYERS: [Player; 6] = [
    player("Grace", true, 12, 1450, (0.0, 0.0)),
    player("Ada", true, 9, 980, (0.2, 0.62)),
    player("Li", true, 4, 610, (0.34, 0.8)),
    player("Blaise", false, 11, 1320, (0.86, 0.3)),
    player("Emmy", false, 7, 865, (0.7, 0.24)),
    player("Maximiliane", false, 2, 240, (0.9, 0.56)),
];
const TEAM_HEALTH: [f32; 2] = [0.82, 0.35];

/// What happens in the match, one after the other, and the damage it does.
const NEWS: [(&str, u32); 6] = [
    ("Blaise hit you", 18),
    ("Li repaired the bridge", 0),
    ("Emmy hit you", 12),
    ("Ada destroyed Maximiliane", 0),
    ("Blaise hit you", 22),
    ("Emmy picked up the blue flag", 0),
];
const NEWS_EVERY: f32 = 3.4;

/// A number over the arena.
struct Hit {
    number: usize,
    label: String,
    color: UiColor,
    /// Where it is, in shares of the view.
    at: (f32, f32),
    left: f32,
}

#[derive(Default)]
pub struct Game {
    time: f32,
    /// How far along its way the tank is, from 0 to 1.
    along: f32,
    boost: f32,
    damage: f32,
    recharges: [f32; ABILITIES.len()],
    used: [u32; ABILITIES.len()],
    /// The news on screen: a number, the line and the seconds it has left.
    news: Vec<(usize, String, f32)>,
    told: usize,
    happened: usize,
    hits: Vec<Hit>,
    shows_scores: bool,
    is_paused: bool,
    focus: Option<String>,
}

const NUMBER_MOTION: Motion = Motion::new(Transition::new(0.3, Easing::EaseOut))
    .opacity(0.0)
    .offset(UiPoint::new(0.0, 24.0));
const NUMBER_LEAVES: Motion = Motion::new(Transition::new(0.4, Easing::EaseIn))
    .opacity(0.0)
    .offset(UiPoint::new(0.0, -24.0));
const NEWS_MOTION: Motion = Motion::new(Transition::new(0.25, Easing::EaseOut))
    .opacity(0.0)
    .offset(UiPoint::new(32.0, 0.0));

impl Page for Game {
    fn title(&self) -> &'static str {
        "Game screen"
    }

    fn description(&self) -> &'static str {
        "A match in progress. The buttons use the tank's abilities."
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        let edge = theme.spacing.xl;
        let at = |element: Element, anchor: Anchor| {
            let (x, y) = anchor.fraction();
            let inward = |share: f32| edge * (1.0 - 2.0 * share);
            element
                .anchor(anchor)
                .offset(UiPoint::new(inward(x), inward(y)))
        };
        let picture = arena::arena(Shown {
            driven: self.driven(),
            ..Shown::default()
        });
        let hits = self.hits.iter().map(|hit| {
            text(&hit.label)
                .id(format!("game-hit:{}", hit.number))
                .pointer_events(PointerEvents::None)
                .enter(NUMBER_MOTION)
                .leave(NUMBER_LEAVES)
                .text_style(theme.text.display.colored(hit.color))
                .text_outline(TextOutline::solid(theme.colors.surface.color, 2.0))
                .offset(UiPoint::new(
                    hit.at.0 * view.size.width,
                    hit.at.1 * view.size.height,
                ))
        });
        let right = column()
            .gap(theme.spacing.md)
            .align_items(AlignItems::End)
            .pointer_events(PointerEvents::None)
            .children([self.map(theme), self.news(theme)]);
        stack()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .clip(true)
            .child(picture.width(UiLength::Fill).height(UiLength::Fill))
            .children(hits)
            .children([
                at(team(theme), Anchor::TopLeft),
                at(self.score(theme), Anchor::TopCenter),
                at(right, Anchor::TopRight),
                at(self.tank(theme), Anchor::BottomLeft),
                at(self.abilities(theme), Anchor::BottomCenter),
                at(menu_buttons(theme), Anchor::BottomRight),
            ])
            .children(self.shows_scores.then(|| scoreboard(theme)))
            .children(self.is_paused.then(|| pause_menu(theme)))
    }

    fn update(&mut self, frame: &UiFrame) {
        for (index, ability) in ABILITIES.iter().enumerate() {
            if frame.clicked(ability.id) {
                self.use_ability(index);
            }
        }
        if frame.clicked(SCORES) {
            self.shows_scores = true;
            self.focus = Some(CLOSE.to_owned());
        }
        if frame.clicked(CLOSE) || frame.close_requested(SCOREBOARD) {
            self.shows_scores = false;
        }
        if frame.clicked(PAUSE) {
            self.is_paused = true;
            self.focus = Some(RESUME.to_owned());
        }
        if frame.clicked(RESUME) || frame.close_requested(MENU) {
            self.is_paused = false;
        }
        if frame.clicked(RESTART) {
            *self = Self::default();
        }
    }

    fn tick(&mut self, seconds: f32) {
        if self.is_paused {
            return;
        }
        self.time += seconds;
        let lap = if self.boost > 0.0 {
            BOOSTED_SECONDS
        } else {
            DRIVE_SECONDS
        };
        self.along = (self.along + seconds / lap).fract();
        self.boost = (self.boost - seconds).max(0.0);
        for left in &mut self.recharges {
            *left = (*left - seconds).max(0.0);
        }
        self.news.retain_mut(|(_, _, left)| {
            *left -= seconds;
            *left > 0.0
        });
        self.hits.retain_mut(|hit| {
            hit.left -= seconds;
            hit.left > 0.0
        });
        if self.time > (self.happened + 1) as f32 * NEWS_EVERY {
            let (line, damage) = NEWS[self.happened % NEWS.len()];
            self.happened += 1;
            self.tell(line);
            if damage > 0 {
                self.take_damage(damage);
            }
        }
    }

    fn take_focus(&mut self) -> Option<String> {
        self.focus.take()
    }
}

fn clock(seconds: f32) -> String {
    let seconds = seconds.max(0.0) as u32;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

impl Game {
    fn driven(&self) -> f32 {
        0.5 - 0.5 * (self.along * std::f32::consts::TAU).cos()
    }

    fn tell(&mut self, line: &str) {
        if self.news.len() == MOST_NEWS {
            self.news.remove(0);
        }
        self.news.push((self.told, line.to_owned(), NEWS_SECONDS));
        self.told += 1;
    }

    /// Shows `label` over the arena at a place in shares of the view.
    fn show(&mut self, label: String, color: UiColor, at: (f32, f32)) {
        let number = self.hits.last().map_or(0, |hit| hit.number + 1);
        self.hits.push(Hit {
            number,
            label,
            color,
            at,
            left: HIT_SECONDS,
        });
    }

    fn tank_place(&self) -> (f32, f32) {
        let driven = self.driven();
        (0.49 + 0.2 * driven, 0.26 + 0.2 * driven)
    }

    fn take_damage(&mut self, damage: u32) {
        let place = self.tank_place();
        self.show(format!("-{damage}"), RED_TEAM, place);
        self.damage += damage as f32;
        if self.damage >= FULL_HEALTH {
            self.damage = 0.0;
            self.tell("You are back with a new tank");
        }
    }

    fn use_ability(&mut self, index: usize) {
        let ability = &ABILITIES[index];
        if self.recharges[index] > 0.0 || self.used[index] == ability.uses {
            return;
        }
        self.recharges[index] = ability.recharge;
        self.used[index] += 1;
        match index {
            FIRE => {
                self.show("-142".to_owned(), BLUE_TEAM, (0.69, 0.42));
                self.tell("You hit a crate");
            }
            SMOKE => self.tell("You hide in smoke"),
            REPAIR => {
                self.damage = (self.damage - 40.0).max(0.0);
                let place = self.tank_place();
                self.show("+40".to_owned(), BLUE_TEAM, place);
            }
            SPEED => self.boost = BOOST,
            _ => {}
        }
    }

    fn score(&self, theme: &Theme) -> Element {
        let side = |color, flags: &str| {
            row()
                .gap(theme.spacing.md)
                .align_items(AlignItems::Center)
                .children([swatch(color), title(theme, flags)])
        };
        let left = clock(MATCH_SECONDS - self.time);
        // As wide as any time, so that the panel does not change with it.
        let time = text(left)
            .text_style(theme.text.display)
            .width(UiLength::Px(56.0))
            .text_anchor(Anchor::Center);
        floating(theme)
            .padding(EdgeInsets::symmetric(theme.spacing.xl, theme.spacing.md))
            .align_items(AlignItems::Center)
            .children([
                row()
                    .gap(theme.spacing.xl)
                    .align_items(AlignItems::Center)
                    .children([side(BLUE_TEAM, "2"), time, side(RED_TEAM, "1")]),
                caption(theme, "First to three flags"),
            ])
    }

    fn map(&self, theme: &Theme) -> Element {
        let driven = self.driven();
        let own = (0.36 + 0.3 * driven, 0.42 + 0.18 * driven);
        let places = PLAYERS.iter().enumerate().map(|(index, player)| {
            let (x, y) = if index == 0 { own } else { player.at };
            let color = match (index, player.is_blue) {
                (0, _) => theme.colors.surface.on,
                (_, true) => BLUE_TEAM,
                (_, false) => RED_TEAM,
            };
            (UiPoint::new(x, y), color)
        });
        let map = arena::map(places.collect())
            .width(UiLength::Px(168.0))
            .height(UiLength::Px(104.0))
            .radius(CornerRadius::all(theme.corners.sm));
        floating(theme)
            .padding(EdgeInsets::all(theme.spacing.xs))
            .child(map)
    }

    fn news(&self, theme: &Theme) -> Element {
        let lines = self.news.iter().map(|(number, line, _)| {
            floating(theme)
                .id(format!("game-news:{number}"))
                .pointer_events(PointerEvents::None)
                .enter(NEWS_MOTION)
                .leave(NEWS_MOTION)
                .movement(Transition::new(0.25, Easing::EaseOut))
                .padding(EdgeInsets::symmetric(theme.spacing.lg, theme.spacing.xs))
                .radius(CornerRadius::all(theme.corners.sm))
                .child(text(line))
        });
        column()
            .gap(theme.spacing.xs)
            .align_items(AlignItems::End)
            .children(lines)
    }

    fn tank(&self, theme: &Theme) -> Element {
        let health = FULL_HEALTH - self.damage;
        let shells = ABILITIES[FIRE].uses - self.used[FIRE];
        let speed = if self.boost > 0.0 { 64 } else { 22 };
        let fact = |name: &str, value: String| {
            row()
                .gap(theme.spacing.sm)
                .children([quiet(theme, name), text(value)])
        };
        let picture = arena::tank()
            .width(UiLength::Px(72.0))
            .height(UiLength::Px(52.0))
            .flex_shrink(0.0);
        let bars = column()
            .width(UiLength::Fill)
            .gap(theme.spacing.sm)
            .children([
                row().width(UiLength::Fill).children([
                    strong(theme, "Grace").width(UiLength::Fill),
                    text(format!("{health:.0}")),
                ]),
                meter(theme, health / FULL_HEALTH),
                row().gap(theme.spacing.lg).children([
                    fact("Shells", shells.to_string()),
                    fact("Speed", format!("{speed} km/h")),
                ]),
            ]);
        floating(theme).width(UiLength::Px(286.0)).child(
            row()
                .width(UiLength::Fill)
                .gap(theme.spacing.lg)
                .align_items(AlignItems::Center)
                .children([picture, bars]),
        )
    }

    fn abilities(&self, theme: &Theme) -> Element {
        let slots = (0..ABILITIES.len()).map(|index| self.slot(theme, index));
        floating(theme)
            .padding(EdgeInsets::all(theme.spacing.md))
            .child(row().gap(theme.spacing.md).children(slots))
    }

    fn slot(&self, theme: &Theme, index: usize) -> Element {
        const SIDE: f32 = 52.0;
        let ability = &ABILITIES[index];
        let left = self.recharges[index];
        let uses = ability.uses - self.used[index];
        let is_off = left > 0.0 || uses == 0;
        let button = icon_button(ability.icon)
            .id(ability.id)
            .look(look_while(theme.buttons.secondary, is_off))
            .width(UiLength::Px(SIDE))
            .height(UiLength::Px(SIDE))
            .padding(EdgeInsets::all(14.0))
            .tooltip(
                column()
                    .id(format!("{}-hint", ability.id))
                    .enter(POPUP_MOTION)
                    .leave(POPUP_MOTION)
                    .children([strong(theme, ability.name), caption(theme, ability.note)]),
            );
        // It covers less and less while the ability recharges.
        let shade = sized_box()
            .width(UiLength::Px(SIDE))
            .height(UiLength::Px(SIDE * left / ability.recharge))
            .anchor(Anchor::BottomLeft)
            .radius(CornerRadius::all(theme.corners.sm))
            .background(theme.colors.primary.color.with_alpha(0.25));
        let label = if left > 0.0 {
            strong(theme, format!("{:.0}", left.ceil()))
                .anchor(Anchor::BottomRight)
                .offset(UiPoint::new(-5.0, -3.0))
        } else {
            caption(theme, uses.to_string())
                .anchor(Anchor::BottomRight)
                .offset(UiPoint::new(-5.0, -3.0))
        };
        let ignored = |element: Element| element.pointer_events(PointerEvents::None);
        stack().children([button, ignored(shade), ignored(label)])
    }
}

fn team(theme: &Theme) -> Element {
    let mates = PLAYERS.iter().skip(1).zip(TEAM_HEALTH);
    let lines = mates.map(|(player, health)| {
        row()
            .width(UiLength::Fill)
            .gap(theme.spacing.md)
            .align_items(AlignItems::Center)
            .children([
                text(player.name).width(UiLength::Px(40.0)),
                container()
                    .width(UiLength::Fill)
                    .child(meter(theme, health)),
            ])
    });
    let head = row()
        .gap(theme.spacing.md)
        .align_items(AlignItems::Center)
        .children([swatch(BLUE_TEAM), strong(theme, "Blue team")]);
    floating(theme)
        .width(UiLength::Px(196.0))
        .gap(theme.spacing.md)
        .child(head)
        .children(lines)
}

fn menu_buttons(theme: &Theme) -> Element {
    floating(theme)
        .padding(EdgeInsets::all(theme.spacing.md))
        .child(row().gap(theme.spacing.sm).children([
            action(theme, "Scores").id(SCORES),
            action(theme, "Pause").id(PAUSE),
        ]))
}

/// A dialog of the match, as wide as `width`.
fn dialog(theme: &Theme, id: &str, width: f32) -> Element {
    Dialog::new(id)
        .build()
        .enter(DIALOG_MOTION)
        .leave(DIALOG_MOTION)
        .width(UiLength::Px(width))
        .padding(EdgeInsets::all(20.0))
        .gap(theme.spacing.lg)
}

fn scoreboard(theme: &Theme) -> Element {
    let right = |cell: Element| cell.anchor(Anchor::TopRight);
    let table = |is_blue: bool| {
        let (color, name) = if is_blue {
            (BLUE_TEAM, "Blue team")
        } else {
            (RED_TEAM, "Red team")
        };
        let players = PLAYERS.iter().filter(|player| player.is_blue == is_blue);
        let cells = players.flat_map(|player| {
            let is_own = player.name == PLAYERS[0].name;
            let name = if is_own {
                strong(theme, player.name)
            } else {
                text(player.name)
            };
            [
                sized_box(),
                name,
                right(text(player.hits.to_string())),
                right(text(player.points.to_string())),
            ]
        });
        grid([
            UiLength::Px(16.0),
            UiLength::Fill,
            UiLength::Px(48.0),
            UiLength::Px(56.0),
        ])
        .width(UiLength::Fill)
        .gap(theme.spacing.md)
        .line_gap(theme.spacing.md)
        .children([
            swatch(color),
            strong(theme, name),
            right(caption(theme, "Hits")),
            right(caption(theme, "Points")),
        ])
        .children(cells)
    };
    let close = action(theme, "Close").id(CLOSE);
    dialog(theme, SCOREBOARD, 420.0).children([
        title(theme, "Scores"),
        table(true),
        hairline(theme),
        table(false),
        row()
            .width(UiLength::Fill)
            .justify_content(calyx_ui::JustifyContent::End)
            .child(close),
    ])
}

fn pause_menu(theme: &Theme) -> Element {
    let wide = |button: Element| button.width(UiLength::Fill);
    dialog(theme, MENU, 260.0).children([
        row()
            .gap(theme.spacing.md)
            .align_items(AlignItems::Center)
            .children([
                icon("pause", 16.0, theme.colors.primary.color),
                title(theme, "Paused"),
            ]),
        wide(
            action(theme, "Resume")
                .id(RESUME)
                .look(theme.buttons.primary),
        ),
        wide(action(theme, "Start again").id(RESTART)),
    ])
}
