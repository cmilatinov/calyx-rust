//! The design system on one page, and the same page in two others. A theme needs
//! only its colors, and may change any size, font, corner or look.

use calyx_ui::{
    auto_grid, checkbox, column, container, labeled_icon_button, panel, progress_bar, row,
    sized_box, text, AlignItems, Anchor, ColorRole, ColorRoles, CornerRadius, Element, Slider,
    Theme, UiColor, UiFont, UiFrame, UiLength, UiSize,
};

use super::{Page, PageView};
use crate::design::{
    self, action, caption, choice, option_room, part, property, readable_part, title,
    CONTROL_HEIGHT,
};
use crate::fields::Fields;

const DESIGNS: [(&str, &str); 3] = [
    ("themes-own", "Playground"),
    ("themes-night", "Night"),
    ("themes-paper", "Paper"),
];
const NIGHT: &str = DESIGNS[1].0;
const PAPER: &str = DESIGNS[2].0;
const WINDOWS: [(&str, &str, UiSize); 3] = [
    ("themes-large", "1920 x 1080", UiSize::new(1920.0, 1080.0)),
    ("themes-medium", "1280 x 720", UiSize::new(1280.0, 720.0)),
    ("themes-small", "1024 x 576", UiSize::new(1024.0, 576.0)),
];
const MODES: [(&str, &str); 3] = [
    ("themes-teams", "Teams"),
    ("themes-alone", "Alone"),
    ("themes-flag", "Flag"),
];
const PLAYERS: &str = "themes-players";
const PRIVATE: &str = "themes-private";

/// A color role that only this page has, beside those of the theme.
const TREASURE: ColorRole = ColorRole::new(
    UiColor::rgba(126, 74, 190, 255),
    UiColor::rgba(250, 244, 255, 255),
);

/// Dark blue and gold.
fn night(view: UiSize) -> Theme {
    let text = UiColor::rgba(234, 241, 250, 255);
    let gold = UiColor::rgba(240, 190, 72, 255);
    let mut theme = design::recolored(
        view,
        ColorRoles {
            surface: ColorRole::new(UiColor::rgba(16, 26, 42, 255), text),
            muted: ColorRole::new(
                UiColor::rgba(28, 44, 68, 255),
                UiColor::rgba(163, 180, 201, 255),
            ),
            field: ColorRole::new(UiColor::rgba(9, 15, 26, 255), text),
            primary: ColorRole::new(gold, UiColor::rgba(24, 20, 8, 255)),
            secondary: ColorRole::new(UiColor::rgba(30, 48, 74, 255), text),
            border: UiColor::rgba(52, 78, 112, 255),
            ring: gold,
            ..Default::default()
        },
    );
    // One look replaced: the main action gets a white edge under the pointer.
    theme.buttons.primary.hovered.border = UiColor::WHITE;
    theme
}

/// Dark text on paper, with green actions, round corners and a slanted headline.
fn paper(view: UiSize) -> Theme {
    let ink = UiColor::rgba(52, 42, 34, 255);
    let mut theme = design::recolored(
        view,
        ColorRoles {
            surface: ColorRole::new(UiColor::rgba(250, 243, 228, 255), ink),
            muted: ColorRole::new(
                UiColor::rgba(238, 227, 204, 255),
                UiColor::rgba(118, 100, 82, 255),
            ),
            field: ColorRole::new(UiColor::rgba(255, 253, 247, 255), ink),
            primary: ColorRole::new(UiColor::rgba(38, 122, 92, 255), UiColor::WHITE),
            secondary: ColorRole::new(UiColor::rgba(240, 228, 204, 255), ink),
            destructive: ColorRole::new(UiColor::rgba(186, 58, 44, 255), UiColor::WHITE),
            border: UiColor::rgba(206, 188, 158, 255),
            ring: UiColor::rgba(214, 120, 30, 255),
        },
    );
    theme.corners.sm = 14.0;
    theme.corners.md = 18.0;
    theme.corners.lg = 22.0;
    theme.text.display.font = UiFont::BoldItalic;
    theme
}

pub struct Themes {
    design: &'static str,
    mode: &'static str,
    fields: Fields,
    players: f32,
    is_private: bool,
    window: Option<UiSize>,
}

impl Default for Themes {
    fn default() -> Self {
        Self {
            design: DESIGNS[0].0,
            mode: MODES[0].0,
            fields: Fields::default(),
            players: 8.0,
            is_private: false,
            window: None,
        }
    }
}

impl Page for Themes {
    fn title(&self) -> &'static str {
        "Themes"
    }

    fn description(&self) -> &'static str {
        "One design system, and the same screen in two others."
    }

    fn theme(&self, view: UiSize) -> Theme {
        match self.design {
            NIGHT => night(view),
            PAPER => paper(view),
            _ => design::theme(view),
        }
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        let designs = DESIGNS.map(|(id, name)| choice(theme, id, name, self.design == id));
        let windows = WINDOWS.map(|(id, name, _)| action(theme, name).id(id));
        let row = || row().gap(theme.spacing.sm);
        let first = vec![
            part(
                theme,
                "Theme",
                "Every color, size and look on the screen comes from it.",
                row().children(designs),
            ),
            part(
                theme,
                "Window",
                "The theme scales up in a large view. In a small one it keeps its sizes.",
                row().children(windows),
            ),
            readable_part(
                theme,
                "Colors",
                "Each role has the color that goes on it.",
                colors(theme),
            ),
        ];
        let second = vec![
            readable_part(
                theme,
                "Text",
                "A style is a font, a size and a color.",
                text_styles(theme),
            ),
            readable_part(
                theme,
                "Spacing and corners",
                "Five distances and three corners.",
                sizes(theme),
            ),
        ];
        let third = vec![part(
            theme,
            "A screen",
            "The engine's widgets, in the looks of the theme.",
            self.screen(theme),
        )];
        view.body([view.columns(330.0, [first, second, third])])
    }

    fn update(&mut self, frame: &UiFrame) {
        self.fields.update(frame);
        for (id, _) in DESIGNS {
            if frame.clicked(id) {
                self.design = id;
            }
        }
        for (id, _) in MODES {
            if frame.clicked(id) {
                self.mode = id;
            }
        }
        self.players = frame.slider(PLAYERS).unwrap_or(self.players);
        self.is_private ^= frame.clicked(PRIVATE);
        let clicked = WINDOWS.into_iter().find(|(id, ..)| frame.clicked(*id));
        self.window = clicked.map(|(_, _, size)| size);
    }

    fn window_size(&self) -> Option<UiSize> {
        self.window
    }
}

fn colors(theme: &Theme) -> Element {
    let roles = theme.colors;
    let sample = |name: &str, role: ColorRole| {
        text(name)
            .text_color(role.on)
            .background(role.color)
            .border(design::floating_edge(theme))
            .radius(CornerRadius::all(theme.corners.sm))
            .width(UiLength::Fill)
            .height(UiLength::Px(40.0))
            .text_anchor(Anchor::Center)
    };
    auto_grid(96.0)
        .width(UiLength::Fill)
        .gap(theme.spacing.md)
        .line_gap(theme.spacing.md)
        .children([
            sample("Surface", roles.surface),
            sample("Muted", roles.muted),
            sample("Field", roles.field),
            sample("Primary", roles.primary),
            sample("Secondary", roles.secondary),
            sample("Destructive", roles.destructive),
        ])
}

fn text_styles(theme: &Theme) -> Element {
    let styles = theme.text;
    let lines = [
        ("Display", styles.display),
        ("Title", styles.title),
        ("Body", styles.body),
        ("Label", styles.label),
        ("Caption", styles.caption),
    ];
    column()
        .width(UiLength::Fill)
        .gap(theme.spacing.md)
        .children(lines.map(|(name, style)| {
            row()
                .width(UiLength::Fill)
                .align_items(AlignItems::Center)
                .children([
                    text(format!("{name} text"))
                        .text_style(style)
                        .width(UiLength::Fill),
                    caption(theme, format!("{:?}, {}", style.font, style.size)),
                ])
        }))
}

fn sizes(theme: &Theme) -> Element {
    let spacing = theme.spacing;
    let distances = [
        ("xs", spacing.xs),
        ("sm", spacing.sm),
        ("md", spacing.md),
        ("lg", spacing.lg),
        ("xl", spacing.xl),
    ];
    let distances = distances.map(|(name, distance)| {
        column()
            .gap(spacing.xs)
            .align_items(AlignItems::Center)
            .children([
                sized_box()
                    .width(UiLength::Px(distance))
                    .height(UiLength::Px(CONTROL_HEIGHT))
                    .background(theme.colors.primary.color),
                caption(theme, format!("{name} {distance}")),
            ])
    });
    let corners = [
        ("sm", theme.corners.sm),
        ("md", theme.corners.md),
        ("lg", theme.corners.lg),
    ];
    let corners = corners.map(|(name, corner)| {
        column()
            .gap(spacing.xs)
            .align_items(AlignItems::Center)
            .children([
                sized_box()
                    .width(UiLength::Px(56.0))
                    .height(UiLength::Px(40.0))
                    .background(theme.colors.muted.color)
                    .border(design::floating_edge(theme))
                    .radius(CornerRadius::all(corner)),
                caption(theme, format!("{name} {corner}")),
            ])
    });
    column().gap(spacing.xl).children([
        row().gap(spacing.xl).children(distances),
        row().gap(spacing.xl).children(corners),
    ])
}

impl Themes {
    /// A small screen of a game, for the themes to show on.
    fn screen(&self, theme: &Theme) -> Element {
        let spacing = theme.spacing;
        let line = |name: &str, control| property(theme, name, 72.0, control);
        let modes = MODES.map(|(id, name)| choice(theme, id, name, self.mode == id));
        let players = Slider::new(PLAYERS, self.players, 2.0..=16.0)
            .step(1.0)
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Px(CONTROL_HEIGHT));
        let players = row()
            .gap(spacing.md)
            .align_items(AlignItems::Center)
            .children([players, text(format!("{:.0}", self.players))]);
        let private = option_room(theme, checkbox("Friends only", self.is_private))
            .id(PRIVATE)
            .height(UiLength::Px(CONTROL_HEIGHT));
        let looks = theme.buttons;
        let answers = row().gap(spacing.sm).children([
            action(theme, "Open").id("themes-open").look(looks.primary),
            action(theme, "Back").id("themes-back"),
            action(theme, "Reset")
                .id("themes-reset")
                .look(looks.destructive),
            action(theme, "Invite")
                .id("themes-invite")
                .look(looks.primary)
                .disabled(true),
        ]);
        // A role of the page's own gets a look in every state too.
        let treasure = labeled_icon_button("flag", "Bring a treasure")
            .id("themes-treasure")
            .look(theme.colors.filled(TREASURE))
            .height(UiLength::Px(CONTROL_HEIGHT));
        let progress = progress_bar(self.players / 16.0, theme.colors.primary.color)
            .background(theme.colors.muted.color)
            .radius(CornerRadius::all(3.0))
            .width(UiLength::Fill)
            .height(UiLength::Px(6.0));
        panel()
            .width(UiLength::Fill)
            .gap(spacing.lg)
            .radius(CornerRadius::all(theme.corners.md))
            .children([
                column().gap(spacing.xs).children([
                    text("Host a match").text_style(theme.text.display),
                    caption(theme, "Friends find it under the name you give it."),
                ]),
                line(
                    "Name",
                    self.fields
                        .text(theme, "themes-name", "Settlers' landing", "Type a name"),
                ),
                line("Mode", row().gap(spacing.xs).children(modes)),
                line("Players", players),
                line("Access", container().child(private)),
                progress,
                answers,
                title(theme, "A role of this page alone"),
                treasure,
            ])
    }
}
