//! The first page: a match being set up and a squad getting ready, over one
//! small moving picture for each subject of the playground.

use calyx_engine::ui::{
    auto_grid, button, checkbox, column, container, custom_paint, labeled_icon_button, row, spacer,
    text, AlignItems, Anchor, Border, CornerRadius, Easing, EdgeInsets, Element, ListRow,
    PaintCommand, Slider, TextField, Theme, UiColor, UiFrame, UiLength, UiPoint, UiRect, UiSize,
};

use super::{Page, PageView};
use crate::app::link_id;
use crate::design::{
    caption, card_look, icon, label, meter, section, segments, setting, CONTROL_HEIGHT,
};

const MODES: [(&str, &str); 3] = [
    ("overview-mode-duel", "Duel"),
    ("overview-mode-capture", "Capture"),
    ("overview-mode-survival", "Survival"),
];
const NAME: &str = "overview-name";
const PLAYERS: &str = "overview-players";
const MINUTES: &str = "overview-minutes";
const FRIENDLY_FIRE: &str = "overview-friendly-fire";
const FOG: &str = "overview-fog";
const RESET: &str = "overview-reset";
const CREATE: &str = "overview-create";
const READY: &str = "overview-ready";

/// The rest of the squad: a name, a role, the ping and whether they are ready.
const SQUAD: [(&str, &str, u32, bool); 3] = [
    ("Ines", "Scout", 18, true),
    ("Marlow", "Engineer", 34, true),
    ("Teodor", "Medic", 41, false),
];

/// How high the page is without the pictures of the subjects.
const HEIGHT_WITHOUT_PICTURES: f32 = 510.0;

#[derive(Clone, PartialEq)]
struct Match {
    name: String,
    mode: &'static str,
    players: f32,
    minutes: f32,
    friendly_fire: bool,
    fog: bool,
}

impl Default for Match {
    fn default() -> Self {
        Self {
            name: "Friday night".to_owned(),
            mode: MODES[1].0,
            players: 8.0,
            minutes: 15.0,
            friendly_fire: false,
            fog: true,
        }
    }
}

#[derive(Default)]
pub struct Overview {
    settings: Match,
    /// The match as it was when the player last created it.
    created: Option<Match>,
    ready: bool,
}

impl Page for Overview {
    fn title(&self) -> &'static str {
        "Overview"
    }

    fn description(&self) -> &'static str {
        "Every part of the runtime UI in one design system. All of it is live, so try it."
    }

    fn icon(&self) -> &'static str {
        "overview"
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        let top = row()
            .width(UiLength::Fill)
            .gap(theme.spacing.lg)
            .align_items(AlignItems::Stretch)
            .children([self.match_panel(theme), self.squad_panel(theme)]);
        let height = (view.size.height - HEIGHT_WITHOUT_PICTURES).clamp(72.0, 176.0);
        let subjects = auto_grid(180.0)
            .width(UiLength::Fill)
            .gap(theme.spacing.lg)
            .line_gap(theme.spacing.lg)
            .children([
                subject(
                    theme,
                    height,
                    "Layouts",
                    "Space shared by rule",
                    layout_picture(theme, view.time),
                ),
                subject(
                    theme,
                    height,
                    "Text",
                    "Five styles, one family",
                    text_picture(theme, height),
                ),
                subject(
                    theme,
                    height,
                    "Focus",
                    "Keyboard and gamepad",
                    focus_picture(theme, view.time),
                ),
                subject(
                    theme,
                    height,
                    "Animation",
                    "Every change can ease",
                    motion_picture(theme, view.time),
                ),
            ]);
        view.body([top, subjects])
    }

    fn update(&mut self, frame: &UiFrame) {
        let settings = &mut self.settings;
        if let Some(name) = frame.text(NAME) {
            settings.name = name.to_owned();
        }
        for (id, _) in MODES {
            if frame.clicked(id) {
                settings.mode = id;
            }
        }
        settings.players = frame.slider(PLAYERS).unwrap_or(settings.players);
        settings.minutes = frame.slider(MINUTES).unwrap_or(settings.minutes);
        settings.friendly_fire ^= frame.clicked(FRIENDLY_FIRE);
        settings.fog ^= frame.clicked(FOG);
        if frame.clicked(CREATE) {
            self.created = Some(self.settings.clone());
        }
        if frame.clicked(RESET) {
            self.settings = Match::default();
        }
        self.ready ^= frame.clicked(READY);
    }
}

impl Overview {
    fn match_panel(&self, theme: &Theme) -> Element {
        let spacing = theme.spacing;
        let settings = &self.settings;
        let name = TextField::new(NAME, &settings.name)
            .placeholder("Name the match")
            .max_chars(24)
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Px(CONTROL_HEIGHT));
        let mode = segments(theme, settings.mode, &MODES);
        let players = Slider::new(PLAYERS, settings.players, 2.0..=16.0)
            .step(2.0)
            .build()
            .width(UiLength::Fill);
        let minutes = Slider::new(MINUTES, settings.minutes, 5.0..=30.0)
            .step(5.0)
            .build()
            .width(UiLength::Fill);
        let half = || {
            column()
                .width(UiLength::Fill)
                .flex_basis(UiLength::Px(0.0))
                .gap(spacing.xl)
        };
        let fields = row().width(UiLength::Fill).gap(spacing.xl).children([
            half().children([
                setting(theme, "Name", None, name),
                setting(theme, "Mode", None, mode),
            ]),
            half().children([
                setting(
                    theme,
                    "Players",
                    Some(format!("{:.0}", settings.players)),
                    players,
                ),
                setting(
                    theme,
                    "Time limit",
                    Some(format!("{:.0} min", settings.minutes)),
                    minutes,
                ),
                row().gap(spacing.xl).children([
                    checkbox("Friendly fire", settings.friendly_fire).id(FRIENDLY_FIRE),
                    checkbox("Fog of war", settings.fog).id(FOG),
                ]),
            ]),
        ]);
        let is_created = self.created.as_ref() == Some(settings);
        let status = if is_created {
            "Waiting for players"
        } else if self.created.is_some() {
            "Changed since it was created"
        } else {
            "Only your squad can see it"
        };
        let create = if is_created {
            labeled_icon_button("check", "Created").gap(spacing.sm)
        } else {
            button("Create match")
        };
        let footer = row()
            .width(UiLength::Fill)
            .gap(spacing.md)
            .align_items(AlignItems::Center)
            .children([
                caption(theme, status),
                spacer(),
                button("Reset")
                    .id(RESET)
                    .height(UiLength::Px(CONTROL_HEIGHT)),
                create
                    .id(CREATE)
                    .look(theme.buttons.primary)
                    .height(UiLength::Px(CONTROL_HEIGHT)),
            ]);
        section(theme, "Match setup", "What the host picks before a match.")
            .width(UiLength::Fill)
            .flex_grow(1.7)
            .flex_basis(UiLength::Px(0.0))
            .gap(spacing.xl)
            .children([fields, spacer(), footer])
    }

    fn squad_panel(&self, theme: &Theme) -> Element {
        let you = ("You", "Captain", 12, self.ready);
        let players: Vec<_> = [you].into_iter().chain(SQUAD).collect();
        let ready = players.iter().filter(|(.., ready)| *ready).count();
        let rows = players.iter().map(|&(name, role, ping, ready)| {
            let (mark, state) = if ready {
                (theme.colors.primary.color, "Ready")
            } else {
                (theme.colors.muted.on, "Waiting")
            };
            let person = column().children([
                label(theme, name),
                caption(theme, format!("{role}, {ping} ms")),
            ]);
            ListRow::new(person)
                .leading(avatar(theme, name))
                .trailing(caption(theme, state).text_color(mark))
                .build()
                .width(UiLength::Fill)
                .padding(EdgeInsets::ZERO)
                .gap(theme.spacing.md)
        });
        let bar = meter(theme, ready as f32 / players.len() as f32);
        let button = if self.ready {
            button("Not ready")
        } else {
            button("Ready up")
        };
        section(
            theme,
            "Squad",
            &format!("{ready} of {} are ready.", players.len()),
        )
        .width(UiLength::Fill)
        .flex_basis(UiLength::Px(0.0))
        .children([
            bar,
            column()
                .width(UiLength::Fill)
                .gap(theme.spacing.md)
                .children(rows),
            spacer(),
            button
                .id(READY)
                .width(UiLength::Fill)
                .height(UiLength::Px(CONTROL_HEIGHT)),
        ])
    }
}

/// The first letter of a name in a circle.
fn avatar(theme: &Theme, name: &str) -> Element {
    let side = 36.0;
    container()
        .width(UiLength::Px(side))
        .height(UiLength::Px(side))
        .background(theme.colors.muted.color)
        .radius(CornerRadius::all(side * 0.5))
        .child(
            label(theme, &name[..1])
                .width(UiLength::Fill)
                .height(UiLength::Fill)
                .text_anchor(Anchor::Center),
        )
}

/// A card that opens the page `title`, under a picture `height` high.
fn subject(theme: &Theme, height: f32, title: &str, note: &str, picture: Element) -> Element {
    let words = column()
        .width(UiLength::Fill)
        .gap(theme.spacing.xs)
        .children([label(theme, title), caption(theme, note)]);
    let foot = row()
        .width(UiLength::Fill)
        .align_items(AlignItems::Center)
        .children([words, icon("arrow", theme.colors.muted.on)]);
    column()
        .id(link_id(title))
        .look(card_look(theme))
        .radius(CornerRadius::all(theme.corners.md))
        .width(UiLength::Fill)
        .padding(EdgeInsets::all(theme.spacing.lg))
        .gap(theme.spacing.lg)
        .children([
            picture.width(UiLength::Fill).height(UiLength::Px(height)),
            foot,
        ])
}

/// How far a loop of `period` seconds is on its way there and back, from 0 to 1.
/// It rests at both ends.
fn there_and_back(time: f32, period: f32) -> f32 {
    let turn = (time / period).fract() * 2.0;
    let way = if turn < 1.0 { turn } else { 2.0 - turn };
    Easing::EaseInOut.apply((way * 1.8 - 0.4).clamp(0.0, 1.0))
}

fn block(rect: UiRect, color: UiColor, radius: f32) -> PaintCommand {
    PaintCommand::FillRect {
        rect,
        color,
        radius: CornerRadius::all(radius),
    }
}

/// Boxes that share the space around one that grows and shrinks.
fn layout_picture(theme: &Theme, time: f32) -> Element {
    let quiet = theme.slider.resting.background;
    let marked = quiet.lerp(theme.colors.primary.color, 0.3);
    let (gap, radius) = (theme.spacing.sm, theme.corners.sm);
    let share = 0.3 + 0.25 * there_and_back(time, 7.0);
    custom_paint(move |rect| {
        let side = (rect.width() - gap) * share;
        let half = (rect.height() - gap) * 0.5;
        let place = |x: f32, y: f32, width: f32, height: f32| {
            let min = UiPoint::new(rect.min.x + x, rect.min.y + y);
            UiRect::from_min_size(min, UiSize::new(width, height))
        };
        let (left, rest) = (side + gap, rect.width() - side - gap);
        let third = (rest - gap) * (1.0 - share);
        vec![
            block(place(0.0, 0.0, side, rect.height()), marked, radius),
            block(place(left, 0.0, rest, half), quiet, radius),
            block(place(left, half + gap, third, half), quiet, radius),
            block(
                place(left + third + gap, half + gap, rest - third - gap, half),
                quiet,
                radius,
            ),
        ]
    })
}

fn text_picture(theme: &Theme, height: f32) -> Element {
    let styles = theme.text;
    let quiet = theme.colors.muted.on;
    row()
        .gap(theme.spacing.lg)
        .align_items(AlignItems::Center)
        .children([
            text("Aa")
                .text_style(styles.display)
                .font_size(height.min(110.0) * 0.8),
            column().gap(theme.spacing.xs).children([
                text("Title").text_style(styles.title),
                text("Label").text_style(styles.label),
                text("Body").text_style(styles.body).text_color(quiet),
                text("Caption").text_style(styles.caption),
            ]),
        ])
}

/// Two rows of boxes, and the ring of focus going around them.
fn focus_picture(theme: &Theme, time: f32) -> Element {
    /// The boxes in the order focus visits them, by column and row.
    const STOPS: [(f32, f32); 6] = [
        (0.0, 0.0),
        (1.0, 0.0),
        (2.0, 0.0),
        (2.0, 1.0),
        (1.0, 1.0),
        (0.0, 1.0),
    ];
    let (quiet, accent) = (theme.slider.resting.background, theme.colors.primary.color);
    let (gap, radius, width) = (theme.spacing.md, theme.corners.sm, theme.borders.thick);
    let step = time / 1.1;
    let from = STOPS[step as usize % STOPS.len()];
    let to = STOPS[(step as usize + 1) % STOPS.len()];
    let moved = Easing::EaseInOut.apply((step.fract() * 4.0 - 3.0).clamp(0.0, 1.0));
    custom_paint(move |rect| {
        let size = UiSize::new(
            (rect.width() - 2.0 * gap) / 3.0,
            (rect.height() - gap) * 0.5,
        );
        let place = |(x, y): (f32, f32)| {
            let min = UiPoint::new(
                rect.min.x + x * (size.width + gap),
                rect.min.y + y * (size.height + gap),
            );
            UiRect::from_min_size(min, size)
        };
        let at = (
            from.0 + (to.0 - from.0) * moved,
            from.1 + (to.1 - from.1) * moved,
        );
        let mut commands = STOPS.map(|stop| block(place(stop), quiet, radius)).to_vec();
        commands.push(PaintCommand::StrokeRect {
            rect: place(at).inset(EdgeInsets::all(-4.0)),
            border: Border::solid(accent, width),
            radius: CornerRadius::all(radius + 4.0),
        });
        commands
    })
}

/// An easing curve, and a dot that follows it.
fn motion_picture(theme: &Theme, time: f32) -> Element {
    /// The straight lines that make up the curve.
    const LINES: usize = 40;
    let (curve, accent) = (theme.text_field.resting.border, theme.colors.primary.color);
    let line = theme.borders.thick;
    let at = (time / 3.0).fract() * 1.4 - 0.2;
    custom_paint(move |rect| {
        let point = |x: f32| {
            UiPoint::new(
                rect.min.x + x * rect.width(),
                rect.max.y - Easing::EaseInOut.apply(x) * rect.height(),
            )
        };
        let part = |index: usize| index as f32 / LINES as f32;
        let mut commands: Vec<_> = (0..LINES)
            .map(|index| PaintCommand::Line {
                start: point(part(index)),
                end: point(part(index + 1)),
                color: curve,
                width: line,
            })
            .collect();
        let dot = point(at.clamp(0.0, 1.0));
        let around = UiRect { min: dot, max: dot };
        commands.push(block(around.inset(EdgeInsets::all(-7.0)), accent, 7.0));
        commands
    })
}
