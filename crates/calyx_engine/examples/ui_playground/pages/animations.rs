//! Elements that enter, leave and move: a card, a list that changes its order, a
//! dialog and a tooltip.

use calyx_engine::ui::{
    button, column, panel, row, text, AlignItems, Border, CornerRadius, Dialog, Easing, EdgeInsets,
    Element, ListRow, Motion, Theme, Transition, UiFrame, UiLength, UiPoint,
};

use super::{Page, PageView};

const CARD: &str = "animations-card";
const CARD_BUTTON: &str = "animations-card-button";
const SHUFFLE: &str = "animations-shuffle";
const ADD: &str = "animations-add";
const REMOVE: &str = "animations-remove";
const DIALOG: &str = "animations-dialog";
const OPEN: &str = "animations-open";
const CLOSE: &str = "animations-close";
const PLAYERS: [&str; 6] = ["Ada", "Blaise", "Carl", "Dorothy", "Emmy", "Fermat"];

const EASE: Transition = Transition::new(0.4, Easing::EaseOut);
/// From a little below, smaller and unseen.
const POP: Motion = Motion::new(EASE)
    .opacity(0.0)
    .scale(0.7)
    .offset(UiPoint::new(0.0, 40.0));
const FROM_THE_LEFT: Motion = Motion::new(EASE)
    .opacity(0.0)
    .offset(UiPoint::new(-60.0, 0.0));
const TO_THE_RIGHT: Motion = Motion::new(EASE)
    .opacity(0.0)
    .offset(UiPoint::new(60.0, 0.0));

pub struct Animations {
    card: bool,
    /// The indices in [`PLAYERS`] of those in the list, in its order.
    players: Vec<usize>,
    dialog: bool,
}

impl Default for Animations {
    fn default() -> Self {
        Self {
            card: true,
            players: (0..4).collect(),
            dialog: false,
        }
    }
}

fn title(theme: &Theme, value: &str) -> Element {
    text(value).text_style(theme.text.title)
}

impl Animations {
    fn card(&self, theme: &Theme) -> Element {
        let card = self.card.then(|| {
            column()
                .id(CARD)
                .enter(POP)
                .leave(POP)
                .width(UiLength::Px(260.0))
                .height(UiLength::Px(150.0))
                .padding(EdgeInsets::all(theme.spacing.xl))
                .gap(theme.spacing.md)
                .background(theme.colors.primary.color)
                .border(Border::solid(theme.colors.ring, 4.0))
                .radius(CornerRadius::all(30.0))
                .text_color(theme.colors.primary.on)
                .children([
                    text("A rounded card")
                        .text_style(theme.text.title.colored(theme.colors.primary.on)),
                    text("Its text and corners scale with it.")
                        .text_style(theme.text.body.colored(theme.colors.primary.on))
                        .width(UiLength::Fill)
                        .text_wrap(true),
                ])
        });
        let place = column()
            .width(UiLength::Px(300.0))
            .height(UiLength::Px(200.0))
            .align_items(AlignItems::Center)
            .children(card);
        let label = if self.card { "Hide" } else { "Show" };
        let tip = column()
            .id("animations-tip")
            .enter(POP)
            .leave(POP)
            .child(text("Tooltips enter and leave too"));
        panel().children([
            title(theme, "Enter and leave"),
            place,
            button(label).id(CARD_BUTTON).tooltip(tip),
        ])
    }

    fn list(&self, theme: &Theme) -> Element {
        let rows = self.players.iter().map(|&player| {
            ListRow::new(text(PLAYERS[player]))
                .trailing(text(format!("{}", player + 1)))
                .build()
                .id(format!("animations-player-{player}"))
                .enter(FROM_THE_LEFT)
                .leave(TO_THE_RIGHT)
                .movement(Transition::new(0.4, Easing::EaseInOut))
                .width(UiLength::Px(300.0))
                .background(theme.colors.muted.color)
        });
        let list = column()
            .height(UiLength::Px(300.0))
            .gap(theme.spacing.sm)
            .children(rows);
        let buttons = [("Reverse", SHUFFLE), ("Add", ADD), ("Remove", REMOVE)];
        panel().children([
            title(theme, "Movement"),
            list,
            row()
                .gap(theme.spacing.md)
                .children(buttons.map(|(label, id)| button(label).id(id))),
        ])
    }

    fn dialog(&self, theme: &Theme) -> Option<Element> {
        self.dialog.then(|| {
            Dialog::new(DIALOG).build().enter(POP).leave(POP).children([
                title(theme, "A dialog"),
                text("The dimmed view fades with it."),
                button("Close").id(CLOSE).look(theme.buttons.primary),
            ])
        })
    }
}

impl Page for Animations {
    fn title(&self) -> &'static str {
        "Animations"
    }

    fn description(&self) -> &'static str {
        "Elements that enter, leave and move."
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        column()
            .width(UiLength::Px(view.size.width))
            .height(UiLength::Px(view.size.height))
            .padding(EdgeInsets::all(theme.spacing.xl))
            .gap(theme.spacing.lg)
            .children([
                row()
                    .gap(theme.spacing.lg)
                    .children([self.card(theme), self.list(theme)]),
                button("Open a dialog").id(OPEN),
            ])
            .children(self.dialog(theme))
    }

    fn update(&mut self, frame: &UiFrame) {
        self.card ^= frame.clicked(CARD_BUTTON);
        if frame.clicked(SHUFFLE) {
            self.players.reverse();
        }
        if frame.clicked(ADD) {
            let missing = (0..PLAYERS.len()).find(|player| !self.players.contains(player));
            let middle = self.players.len() / 2;
            self.players.splice(middle..middle, missing);
        }
        if frame.clicked(REMOVE) && !self.players.is_empty() {
            self.players.remove(self.players.len() / 2);
        }
        self.dialog |= frame.clicked(OPEN);
        self.dialog &= !(frame.clicked(CLOSE) || frame.close_requested(DIALOG));
    }
}
