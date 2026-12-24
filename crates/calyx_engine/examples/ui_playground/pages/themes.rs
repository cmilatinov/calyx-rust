//! One screen in two design systems. Its buttons switch between them and
//! resize the window, and the screen scales with it.

use calyx_engine::ui::{
    button, column, grid, row, stack, text, AlignItems, Anchor, Border, ColorRole, ColorRoles,
    CornerRadius, EdgeInsets, Element, StateLook, TextField, TextStyle, Theme, UiColor, UiFont,
    UiFrame, UiLength, UiPoint, UiSize, WidgetLook,
};

use super::{Page, PageView};

/// The view both themes are designed for.
const REFERENCE: UiSize = UiSize::new(1920.0, 1080.0);
const VIEWS: [UiSize; 3] = [
    REFERENCE,
    UiSize::new(1280.0, 720.0),
    UiSize::new(1024.0, 576.0),
];

/// A role of this screen alone, beside those of the theme.
const TREASURE: ColorRole = ColorRole::new(
    UiColor::rgba(126, 74, 190, 255),
    UiColor::rgba(250, 244, 255, 255),
);

/// Sizes to read from further away, for a view as large as [`REFERENCE`].
fn with_large_sizes(mut theme: Theme) -> Theme {
    theme.text.display.size = 64.0;
    theme.text.title.size = 34.0;
    theme.text.body.size = 24.0;
    theme.text.label.size = 24.0;
    theme.text.caption.size = 20.0;
    theme.spacing.sm = 7.0;
    theme.spacing.md = 12.0;
    theme.spacing.lg = 22.0;
    theme.spacing.xl = 34.0;
    theme.scaled_to(REFERENCE, 0.5)
}

/// Dark blue and gold, with small corners.
fn night() -> Theme {
    let text = UiColor::rgba(234, 241, 250, 255);
    let mut theme = Theme::new(ColorRoles {
        surface: ColorRole::new(UiColor::rgba(16, 26, 42, 255), text),
        muted: ColorRole::new(
            UiColor::rgba(34, 57, 90, 255),
            UiColor::rgba(163, 180, 201, 255),
        ),
        field: ColorRole::new(UiColor::rgba(9, 15, 26, 255), text),
        primary: ColorRole::new(
            UiColor::rgba(240, 190, 72, 255),
            UiColor::rgba(24, 20, 8, 255),
        ),
        secondary: ColorRole::new(
            UiColor::rgba(30, 42, 62, 255),
            UiColor::rgba(200, 212, 228, 255),
        ),
        border: UiColor::rgba(74, 127, 184, 255),
        ring: UiColor::rgba(240, 190, 72, 255),
        ..Default::default()
    });
    // One look replaced: the main action gets a white edge under the pointer.
    theme.buttons.primary.hovered.border = UiColor::WHITE;
    with_large_sizes(theme)
}

/// Dark text on paper, with green actions and round corners.
fn paper() -> Theme {
    let ink = UiColor::rgba(52, 42, 34, 255);
    let mut theme = Theme::new(ColorRoles {
        surface: ColorRole::new(UiColor::rgba(250, 243, 228, 255), ink),
        muted: ColorRole::new(
            UiColor::rgba(233, 220, 194, 255),
            UiColor::rgba(118, 100, 82, 255),
        ),
        field: ColorRole::new(UiColor::rgba(255, 253, 247, 255), ink),
        primary: ColorRole::new(UiColor::rgba(38, 122, 92, 255), UiColor::WHITE),
        secondary: ColorRole::new(UiColor::rgba(240, 228, 204, 255), ink),
        destructive: ColorRole::new(UiColor::rgba(186, 58, 44, 255), UiColor::WHITE),
        border: UiColor::rgba(176, 152, 120, 255),
        ring: UiColor::rgba(214, 120, 30, 255),
    });
    theme.corners.sm = 14.0;
    theme.corners.md = 22.0;
    theme.borders.thin = 2.0;
    theme.borders.thick = 3.0;
    theme.text.display.font = UiFont::BoldItalic;
    theme.text.label.font = UiFont::Medium;
    with_large_sizes(theme)
}

#[derive(Default)]
pub struct Themes {
    paper: bool,
    name: String,
    window: Option<UiSize>,
}

impl Page for Themes {
    fn title(&self) -> &'static str {
        "Themes"
    }

    fn theme(&self) -> Theme {
        if self.paper {
            paper()
        } else {
            night()
        }
    }

    fn build(&self, view: PageView) -> Element {
        let theme = self.theme();
        let heading = |value: &str| text(value).text_style(theme.text.title);
        let controls = panel(&theme).width(UiLength::Px(740.0)).children([
            heading("Theme"),
            self.theme_choice(&theme),
            text("The window's size").text_style(theme.text.caption),
            window_sizes(&theme),
            text("The host's name").text_style(theme.text.caption),
            TextField::new("theme-name", &self.name)
                .placeholder("Type a name")
                .build()
                .width(UiLength::Fill),
            actions(&theme),
        ]);
        let states = panel(&theme).children([
            heading("Every look in every state"),
            state_sheet(&theme),
            text("The last row is a role of this screen's own.").text_style(theme.text.caption),
        ]);
        let panels = row()
            .gap(theme.spacing.xl)
            .align_items(AlignItems::Start)
            .children([controls, states]);
        let title = text("Settlers' landing").text_style(theme.text.display);
        stack()
            .width(UiLength::Px(view.size.width))
            .height(UiLength::Px(view.size.height))
            .background(theme.colors.muted.color)
            .children([
                column()
                    .gap(theme.spacing.xl)
                    .align_items(AlignItems::Center)
                    .anchor(Anchor::Center)
                    .children([title, panels]),
                score(&theme)
                    .anchor(Anchor::TopRight)
                    .offset(UiPoint::new(-24.0, 24.0)),
            ])
    }

    fn update(&mut self, frame: &UiFrame) {
        if frame.clicked("theme-night") {
            self.paper = false;
        }
        if frame.clicked("theme-paper") {
            self.paper = true;
        }
        if let Some(name) = frame.text("theme-name") {
            self.name = name.to_owned();
        }
        let clicked = |view: &UiSize| frame.clicked(view_id(*view));
        self.window = VIEWS.into_iter().find(clicked);
    }

    fn window_size(&self) -> Option<UiSize> {
        self.window
    }
}

impl Themes {
    fn theme_choice(&self, theme: &Theme) -> Element {
        let choice = |id: &str, label: &str, chosen| {
            button(label)
                .id(id)
                .look(theme.buttons.choice)
                .selected(chosen)
                .width(UiLength::Fill)
        };
        row().gap(theme.spacing.md).width(UiLength::Fill).children([
            choice("theme-night", "Night", !self.paper),
            choice("theme-paper", "Paper", self.paper),
        ])
    }
}

fn view_id(view: UiSize) -> String {
    format!("theme-view-{}", view.width)
}

fn window_sizes(theme: &Theme) -> Element {
    let sizes = VIEWS.map(|view| {
        button(format!("{} x {}", view.width, view.height))
            .id(view_id(view))
            .width(UiLength::Fill)
    });
    row()
        .gap(theme.spacing.md)
        .width(UiLength::Fill)
        .children(sizes)
}

fn actions(theme: &Theme) -> Element {
    let looks = &theme.buttons;
    row().gap(theme.spacing.md).children([
        button("Play").id("theme-play").look(looks.primary),
        button("Back").id("theme-back"),
        button("Delete").id("theme-delete").look(looks.destructive),
        button("Locked")
            .id("theme-locked")
            .look(looks.primary)
            .disabled(true),
        button("Treasure")
            .id("theme-treasure")
            .look(theme.colors.filled(TREASURE)),
    ])
}

/// A button for each role and state, painted as it looks in that state.
fn state_sheet(theme: &Theme) -> Element {
    let looks = &theme.buttons;
    let roles = [
        ("Primary", looks.primary),
        ("Secondary", looks.secondary),
        ("Destructive", looks.destructive),
        ("Choice", looks.choice),
        ("Text field", theme.text_field),
        ("Treasure", theme.colors.filled(TREASURE)),
    ];
    let quiet = |value: &str| text(value).text_style(theme.text.caption);
    let names = [
        "Resting", "Hovered", "Pressed", "Focused", "Selected", "Disabled",
    ];
    let header = [quiet("")].into_iter().chain(names.map(quiet));
    let rows = roles.into_iter().flat_map(|(name, look)| {
        let states = [
            look.resting,
            look.hovered,
            look.pressed,
            look.focused,
            look.selected,
            look.disabled,
        ];
        let title = text(name).text_style(theme.text.label);
        let cell = |state| button("Label").look(only(state));
        let cells = states.map(|state| cell(state).selected(state == look.selected));
        [title.anchor(Anchor::CenterLeft)].into_iter().chain(cells)
    });
    grid([UiLength::Auto; 7])
        .gap(theme.spacing.lg)
        .line_gap(theme.spacing.md)
        .children(header.chain(rows))
}

/// The look that is always `state`.
fn only(state: StateLook) -> WidgetLook {
    WidgetLook {
        resting: state,
        selected: state,
        ..Default::default()
    }
}

fn score(theme: &Theme) -> Element {
    // A text style of this screen alone.
    let points = TextStyle::new(UiFont::Bold, 60.0, theme.colors.primary.color);
    panel(theme).align_items(AlignItems::Center).children([
        text("7").text_style(points),
        text("points").text_style(theme.text.caption),
    ])
}

fn panel(theme: &Theme) -> Element {
    column()
        .gap(theme.spacing.lg)
        .padding(EdgeInsets::all(theme.spacing.xl))
        .background(theme.colors.surface.color)
        .border(Border::solid(theme.colors.border, theme.borders.thin))
        .radius(CornerRadius::all(theme.corners.md))
}
