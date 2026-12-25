//! Styles that ease into each other, and elements that come in, go out and move
//! to a new place.

use calyx_ui::{
    column, container, grid, row, sized_box, stack, text, AlignItems, Anchor, CornerRadius, Easing,
    EdgeInsets, Element, ListRow, Motion, PointerEvents, StylePatch, Theme, Transition, UiFrame,
    UiLength, UiPoint,
};

use super::{Page, PageView};
use crate::design::{
    action, caption, choice, floating, icon, look_while, part, quiet, row_look, strong,
    CONTROL_HEIGHT,
};

const EASINGS: [(&str, Easing); 4] = [
    ("Linear", Easing::Linear),
    ("Ease in", Easing::EaseIn),
    ("Ease out", Easing::EaseOut),
    ("Both", Easing::EaseInOut),
];
const RUN: &str = "animation-run";
const OPEN: &str = "animation-open";
const NOTIFY: &str = "animation-notify";
const REVERSE: &str = "animation-reverse";
const ADD: &str = "animation-add";
const REMOVE: &str = "animation-remove";
const LEVELS: [(&str, &str); 3] = [
    ("animation-easy", "Easy"),
    ("animation-normal", "Normal"),
    ("animation-hard", "Hard"),
];
const PLAYERS: [&str; 6] = ["Ada", "Blaise", "Carl", "Dorothy", "Emmy", "Fermat"];
const NEWS: [(&str, &str, &str); 3] = [
    ("check", "Saved", "The match is safe on this computer."),
    ("flag", "Flag captured", "Two more and your team wins."),
    ("refresh", "Reconnected", "You are back in the match."),
];
/// How long a notice stays.
const NOTICE_SECONDS: f32 = 3.0;
const MOST_NOTICES: usize = 3;
const NOTICE_HEIGHT: f32 = 54.0;

const EASE: Transition = Transition::new(0.35, Easing::EaseOut);
const POP: Motion = Motion::new(EASE)
    .opacity(0.0)
    .scale(0.85)
    .offset(UiPoint::new(0.0, 20.0));
const FROM_THE_LEFT: Motion = Motion::new(EASE)
    .opacity(0.0)
    .offset(UiPoint::new(-48.0, 0.0));
const TO_THE_RIGHT: Motion = Motion::new(EASE)
    .opacity(0.0)
    .offset(UiPoint::new(48.0, 0.0));

pub struct Animation {
    /// Whether the dots are at their far end.
    is_far: bool,
    is_open: bool,
    level: &'static str,
    /// The notices on screen: a number for each and the seconds it has left.
    notices: Vec<(usize, f32)>,
    notified: usize,
    /// The indices in [`PLAYERS`] of those in the list, in its order.
    players: Vec<usize>,
}

impl Default for Animation {
    fn default() -> Self {
        Self {
            is_far: false,
            is_open: false,
            level: LEVELS[1].0,
            notices: Vec::new(),
            notified: 0,
            players: (0..4).collect(),
        }
    }
}

impl Page for Animation {
    fn title(&self) -> &'static str {
        "Animation"
    }

    fn description(&self) -> &'static str {
        "Styles that ease, and elements that enter, leave and move."
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        let first = vec![
            part(
                theme,
                "Easing",
                "The same distance in one second.",
                self.easings(theme),
            ),
            part(
                theme,
                "Widgets",
                "The theme eases every widget from state to state.",
                self.widgets(theme),
            ),
        ];
        let second = vec![part(
            theme,
            "A change of style",
            "The page gives the card another size and color. What follows makes room.",
            self.card(theme),
        )];
        let third = vec![
            part(
                theme,
                "Enter and leave",
                "A notice pops in, and leaves after three seconds.",
                self.notices(theme),
            ),
            part(
                theme,
                "Movement",
                "Rows come from the left, go to the right and slide to a new place.",
                self.list(theme),
            ),
        ];
        view.columns(320.0, [first, second, third])
    }

    fn update(&mut self, frame: &UiFrame) {
        self.is_far ^= frame.clicked(RUN);
        self.is_open ^= frame.clicked(OPEN);
        for (id, _) in LEVELS {
            if frame.clicked(id) {
                self.level = id;
            }
        }
        if frame.clicked(NOTIFY) {
            if self.notices.len() == MOST_NOTICES {
                self.notices.remove(0);
            }
            self.notices.push((self.notified, NOTICE_SECONDS));
            self.notified += 1;
        }
        if frame.clicked(REVERSE) {
            self.players.reverse();
        }
        let middle = self.players.len() / 2;
        if frame.clicked(ADD) {
            let missing = (0..PLAYERS.len()).find(|player| !self.players.contains(player));
            self.players.splice(middle..middle, missing);
        }
        if frame.clicked(REMOVE) && !self.players.is_empty() {
            self.players.remove(middle);
        }
    }

    fn tick(&mut self, seconds: f32) {
        self.notices.retain_mut(|(_, left)| {
            *left -= seconds;
            *left > 0.0
        });
    }
}

impl Animation {
    fn easings(&self, theme: &Theme) -> Element {
        let side = 16.0;
        let lines = EASINGS.into_iter().flat_map(|(name, easing)| {
            // The box in front of the dot grows, and pushes it along.
            let along = sized_box()
                .id(format!("animation-{name}"))
                .pointer_events(PointerEvents::None)
                .transition(Transition::new(1.0, easing))
                .width(UiLength::Percent(if self.is_far { 1.0 } else { 0.0 }));
            let dot = sized_box()
                .width(UiLength::Px(side))
                .height(UiLength::Px(side))
                .flex_shrink(0.0)
                .radius(CornerRadius::all(0.5 * side))
                .background(theme.colors.primary.color);
            let track = row()
                .width(UiLength::Fill)
                .background(theme.colors.muted.color)
                .radius(CornerRadius::all(0.5 * side))
                .children([along, dot]);
            [caption(theme, name).anchor(Anchor::CenterLeft), track]
        });
        let label = if self.is_far { "Back" } else { "Run" };
        column()
            .width(UiLength::Fill)
            .gap(theme.spacing.lg)
            .children([
                grid([UiLength::Px(64.0), UiLength::Fill])
                    .width(UiLength::Fill)
                    .gap(theme.spacing.md)
                    .line_gap(theme.spacing.md)
                    .children(lines),
                action(theme, label).id(RUN).look(theme.buttons.primary),
            ])
    }

    fn widgets(&self, theme: &Theme) -> Element {
        let wide = StylePatch::default().padding(EdgeInsets::symmetric(32.0, 0.0));
        let levels = LEVELS.map(|(id, name)| choice(theme, id, name, self.level == id));
        column().gap(theme.spacing.lg).children([
            row().gap(theme.spacing.sm).children([
                action(theme, "Delete")
                    .id("animation-delete")
                    .look(theme.buttons.destructive),
                action(theme, "Widens under the pointer")
                    .id("animation-widens")
                    .hover_style(wide),
            ]),
            row().gap(theme.spacing.xs).children(levels),
        ])
    }

    fn card(&self, theme: &Theme) -> Element {
        let roles = theme.colors;
        let eased = Transition::new(0.5, Easing::EaseInOut);
        let role = if self.is_open {
            roles.primary
        } else {
            roles.muted
        };
        let name = strong(theme, "Repair kit")
            .id("animation-card-name")
            .pointer_events(PointerEvents::None)
            .transition(eased)
            .text_color(role.on);
        let note = text("Gives back 40 health to the tank that picks it up.")
            .id("animation-card-note")
            .pointer_events(PointerEvents::None)
            .transition(eased)
            .text_color(role.on)
            .opacity(if self.is_open { 1.0 } else { 0.0 })
            .width(UiLength::Fill)
            .text_wrap(true);
        let card = column()
            .id("animation-card")
            .pointer_events(PointerEvents::None)
            .transition(eased)
            .clip(true)
            .gap(theme.spacing.md)
            .background(role.color)
            .children([name, note]);
        let card = if self.is_open {
            card.width(UiLength::Px(280.0))
                .height(UiLength::Px(128.0))
                .padding(EdgeInsets::all(24.0))
                .radius(CornerRadius::all(28.0))
        } else {
            card.width(UiLength::Px(140.0))
                .height(UiLength::Px(44.0))
                .padding(EdgeInsets::all(13.0))
                .radius(CornerRadius::all(theme.corners.sm))
        };
        let label = if self.is_open { "Close" } else { "Open" };
        // As high as the open card, so that only this part moves.
        let place = column()
            .width(UiLength::Fill)
            .height(UiLength::Px(180.0))
            .gap(theme.spacing.lg)
            .children([card, quiet(theme, "What follows the card")]);
        column()
            .width(UiLength::Fill)
            .gap(theme.spacing.lg)
            .children([action(theme, label).id(OPEN), place])
    }

    fn notices(&self, theme: &Theme) -> Element {
        let notices = self.notices.iter().map(|&(number, _)| {
            let (mark, name, note) = NEWS[number % NEWS.len()];
            let lines = column()
                .width(UiLength::Fill)
                .children([strong(theme, name), caption(theme, note)]);
            floating(theme)
                .id(format!("animation-notice:{number}"))
                .pointer_events(PointerEvents::None)
                .enter(POP)
                .leave(TO_THE_RIGHT)
                .movement(EASE)
                .width(UiLength::Fill)
                .height(UiLength::Px(NOTICE_HEIGHT))
                .padding(EdgeInsets::symmetric(theme.spacing.lg, 9.0))
                .child(
                    row()
                        .width(UiLength::Fill)
                        .gap(theme.spacing.lg)
                        .align_items(AlignItems::Center)
                        .children([icon(mark, 18.0, theme.colors.primary.color), lines]),
                )
        });
        let gap = theme.spacing.sm;
        let height = MOST_NOTICES as f32 * (NOTICE_HEIGHT + gap) - gap;
        let empty = self
            .notices
            .is_empty()
            .then(|| quiet(theme, "No notices").anchor(Anchor::Center));
        let place = stack()
            .width(UiLength::Fill)
            .height(UiLength::Px(height))
            .children(empty)
            .child(column().width(UiLength::Fill).gap(gap).children(notices));
        column()
            .width(UiLength::Fill)
            .gap(theme.spacing.lg)
            .children([action(theme, "Notify me").id(NOTIFY), place])
    }

    fn list(&self, theme: &Theme) -> Element {
        let rows = self.players.iter().map(|&player| {
            ListRow::new(text(PLAYERS[player]))
                .trailing(caption(theme, format!("{}", player + 1)))
                .build()
                .look(row_look(theme))
                .id(format!("animation-player:{player}"))
                .pointer_events(PointerEvents::None)
                .enter(FROM_THE_LEFT)
                .leave(TO_THE_RIGHT)
                .movement(EASE)
                .width(UiLength::Fill)
                .height(UiLength::Px(CONTROL_HEIGHT))
                .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
                .align_items(AlignItems::Center)
                .background(theme.colors.muted.color)
        });
        let gap = theme.spacing.xs + 1.0;
        let height = PLAYERS.len() as f32 * (CONTROL_HEIGHT + gap) - gap;
        let list = column().width(UiLength::Fill).gap(gap).children(rows);
        let buttons = [
            (REVERSE, "Reverse", self.players.len() < 2),
            (ADD, "Add", self.players.len() == PLAYERS.len()),
            (REMOVE, "Remove", self.players.is_empty()),
        ];
        let buttons = buttons.map(|(id, name, is_off)| {
            let look = look_while(theme.buttons.secondary, is_off);
            action(theme, name).id(id).look(look)
        });
        column()
            .width(UiLength::Fill)
            .gap(theme.spacing.lg)
            .children([
                row().gap(theme.spacing.sm).children(buttons),
                container()
                    .width(UiLength::Fill)
                    .height(UiLength::Px(height))
                    .child(list),
            ])
    }
}
