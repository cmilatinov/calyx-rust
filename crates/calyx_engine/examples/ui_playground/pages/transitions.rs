//! Styles that ease into each other: the four easings side by side, widgets
//! whose theme eases them, and a card the page gives another style.

use calyx_engine::ui::{
    button, checkbox, column, grid, panel, row, sized_box, text, AlignItems, Anchor, Border,
    CornerRadius, Easing, EdgeInsets, Element, StylePatch, Theme, Transition, UiFrame, UiLength,
};

use super::{Page, PageView};

const EASINGS: [(&str, Easing); 4] = [
    ("Linear", Easing::Linear),
    ("EaseIn", Easing::EaseIn),
    ("EaseOut", Easing::EaseOut),
    ("EaseInOut", Easing::EaseInOut),
];
const RUN: &str = "transitions-run";
const OPEN: &str = "transitions-open";
const CARD: &str = "transitions-card";
const CHOICES: [&str; 3] = ["Easy", "Normal", "Hard"];

#[derive(Default)]
pub struct Transitions {
    /// Whether the bars are at their far end.
    far: bool,
    /// Whether the card is open.
    open: bool,
    choice: usize,
    checked: bool,
}

fn title(theme: &Theme, value: &str) -> Element {
    text(value).text_style(theme.text.title)
}

fn note(theme: &Theme, value: &str) -> Element {
    text(value).text_style(theme.text.caption)
}

fn choice_id(index: usize) -> String {
    format!("transitions-choice-{index}")
}

impl Transitions {
    fn easings(&self, theme: &Theme) -> Element {
        let width = if self.far { 320.0 } else { 24.0 };
        let bars = EASINGS.into_iter().flat_map(|(name, easing)| {
            let bar = sized_box()
                .id(format!("transitions-{name}"))
                .transition(Transition::new(1.0, easing))
                .width(UiLength::Px(width))
                .height(UiLength::Px(20.0))
                .radius(CornerRadius::all(theme.corners.sm))
                .background(theme.colors.primary.color);
            [note(theme, name).anchor(Anchor::CenterLeft), bar]
        });
        panel().children([
            title(theme, "Easings, over one second"),
            grid([UiLength::Auto, UiLength::Px(320.0)])
                .gap(theme.spacing.lg)
                .line_gap(theme.spacing.md)
                .children(bars),
            button("Run").id(RUN).look(theme.buttons.primary),
        ])
    }

    fn widgets(&self, theme: &Theme) -> Element {
        let wide = StylePatch::default().padding(EdgeInsets::symmetric(32.0, theme.spacing.md));
        let choices = CHOICES.iter().enumerate().map(|(index, name)| {
            button(*name)
                .id(choice_id(index))
                .look(theme.buttons.choice)
                .selected(index == self.choice)
        });
        panel().children([
            title(theme, "Widgets, from the theme"),
            row().gap(theme.spacing.md).children([
                button("Primary")
                    .id("transitions-primary")
                    .look(theme.buttons.primary),
                button("Destructive")
                    .id("transitions-destructive")
                    .look(theme.buttons.destructive),
                button("Widens").id("transitions-widens").hover_style(wide),
            ]),
            row().gap(theme.spacing.md).children(choices),
            checkbox("A checkbox", self.checked).id("transitions-checkbox"),
        ])
    }

    fn card(&self, theme: &Theme) -> Element {
        let roles = theme.colors;
        let eased = Transition::new(0.6, Easing::EaseInOut);
        let label_color = if self.open {
            roles.primary.on
        } else {
            roles.surface.on
        };
        let label = text("A card")
            .id("transitions-card-label")
            .transition(eased)
            .text_style(theme.text.label.colored(label_color));
        let card = column()
            .id(CARD)
            .transition(eased)
            .align_items(AlignItems::Start)
            .child(label);
        let card = if self.open {
            card.width(UiLength::Px(340.0))
                .height(UiLength::Px(130.0))
                .padding(EdgeInsets::all(theme.spacing.xl))
                .background(roles.primary.color)
                .border(Border::solid(roles.ring, 4.0))
                .radius(CornerRadius::all(30.0))
        } else {
            card.width(UiLength::Px(140.0))
                .height(UiLength::Px(60.0))
                .padding(EdgeInsets::all(theme.spacing.md))
                .background(roles.muted.color)
                .border(Border::solid(roles.border, 1.0))
                .radius(CornerRadius::all(theme.corners.sm))
                .opacity(0.6)
        };
        let label = if self.open { "Close" } else { "Open" };
        panel().children([
            title(theme, "Another style from the game"),
            row()
                .gap(theme.spacing.lg)
                .height(UiLength::Px(130.0))
                .children([card, note(theme, "What follows makes room")]),
            button(label).id(OPEN),
        ])
    }
}

impl Page for Transitions {
    fn title(&self) -> &'static str {
        "Animation"
    }

    fn description(&self) -> &'static str {
        "How styles change over time, and with which easing."
    }

    fn icon(&self) -> &'static str {
        "motion"
    }

    fn theme(&self) -> Theme {
        Theme::default().eased(Transition::new(0.25, Easing::EaseOut))
    }

    fn build(&self, view: PageView) -> Element {
        let theme = &self.theme();
        column()
            .width(UiLength::Px(view.size.width))
            .height(UiLength::Px(view.size.height))
            .padding(EdgeInsets::all(theme.spacing.xl))
            .gap(theme.spacing.lg)
            .children([
                row()
                    .gap(theme.spacing.lg)
                    .children([self.easings(theme), self.widgets(theme)]),
                self.card(theme),
            ])
    }

    fn update(&mut self, frame: &UiFrame) {
        self.far ^= frame.clicked(RUN);
        self.open ^= frame.clicked(OPEN);
        self.checked ^= frame.clicked("transitions-checkbox");
        if let Some(choice) = (0..CHOICES.len()).find(|&index| frame.clicked(choice_id(index))) {
            self.choice = choice;
        }
    }
}
