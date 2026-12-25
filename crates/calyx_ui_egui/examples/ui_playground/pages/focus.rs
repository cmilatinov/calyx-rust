//! Moving around without a pointer: the order of Tab, the nearest element for a
//! gamepad, what is skipped, and focus that the page moves itself.

use calyx_ui::{
    button, column, grid, row, text, Anchor, CornerRadius, EdgeInsets, Element, StylePatch, Theme,
    UiCursor, UiFrame, UiKeyboardEvent, UiLength,
};

use super::{Page, PageView};
use crate::design::{action, caption, choice, fact, key_cap, part, quiet, readable_part, tile};
use crate::fields::Fields;

/// A map of buttons: its columns, each with the buttons under each other and
/// the height of each.
const MAP: [&[(&str, f32)]; 4] = [
    &[("Harbour", 60.0), ("Quarry", 60.0), ("Orchard", 60.0)],
    &[("Northern lights", 126.0), ("Salt flats", 60.0)],
    &[("Lighthouse", 60.0), (CLOSED, 60.0), ("Windmill", 60.0)],
    &[("Red canyon", 192.0)],
];
/// The map nobody can choose, which focus skips.
const CLOSED: &str = "Closed";
const START: &str = "Northern lights";

const TO_MAP: &str = "focus-to-map";
const TO_FIELD: &str = "focus-to-field";
const FIELD: &str = "focus-field";
const SKIPPED: &str = "focus-order:3";
const MOST_KEYS: usize = 6;

pub struct Focus {
    map: &'static str,
    fields: Fields,
    /// The element with focus, and whether it shows.
    focused: Option<(String, bool)>,
    /// The latest keys it got.
    keys: Vec<String>,
    focus: Option<String>,
}

impl Default for Focus {
    fn default() -> Self {
        Self {
            map: START,
            fields: Fields::default(),
            focused: None,
            keys: Vec::new(),
            focus: None,
        }
    }
}

fn map_id(name: &str) -> String {
    format!("focus-map:{name}")
}

impl Page for Focus {
    fn title(&self) -> &'static str {
        "Focus"
    }

    fn description(&self) -> &'static str {
        "Everything here works without a pointer."
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        let first = vec![
            part(
                theme,
                "A map of buttons",
                "The D-pad goes to the nearest one that way. Focus skips what is disabled.",
                self.map(theme),
            ),
            readable_part(
                theme,
                "What has focus",
                "A click gives focus too, but it does not show.",
                self.readout(theme),
            ),
        ];
        let second = vec![
            part(
                theme,
                "Order of Tab",
                "It follows the order of the elements. The third is no stop.",
                order(theme),
            ),
            part(
                theme,
                "Moved by the page",
                "A game puts focus where the player goes on.",
                self.moved(theme),
            ),
            part(
                theme,
                "A mark of its own",
                "The first has the theme's ring. The others change their style instead.",
                marks(theme),
            ),
        ];
        let third = vec![readable_part(
            theme,
            "Keys and buttons",
            "On the keyboard and on a gamepad.",
            keys(theme),
        )];
        view.columns(330.0, [first, second, third])
    }

    fn update(&mut self, frame: &UiFrame) {
        self.fields.update(frame);
        for (name, _) in MAP.into_iter().flatten() {
            if frame.clicked(map_id(name)) {
                self.map = name;
            }
        }
        if frame.clicked(TO_MAP) {
            self.focus = Some(map_id(self.map));
        }
        if frame.clicked(TO_FIELD) {
            self.focus = Some(FIELD.to_owned());
        }
        self.focused = frame.focused().map(|id| {
            let response = frame.response(id.as_str());
            for event in response.keyboard {
                self.keys.push(match event {
                    UiKeyboardEvent::Key(key) => format!("{key:?}"),
                    UiKeyboardEvent::Text(text) => format!("\"{text}\""),
                    event => format!("{event:?}"),
                });
            }
            (id.as_str().to_owned(), response.focus_visible)
        });
        let extra = self.keys.len().saturating_sub(MOST_KEYS);
        self.keys.drain(..extra);
    }

    fn take_focus(&mut self) -> Option<String> {
        self.focus.take()
    }
}

impl Focus {
    fn map(&self, theme: &Theme) -> Element {
        let gap = theme.spacing.sm;
        let columns = MAP.map(|places| {
            let places = places.iter().map(|&(name, height)| {
                // A button cuts its label, so the text is an element of its own.
                let label = text(name)
                    .width(UiLength::Fill)
                    .height(UiLength::Fill)
                    .padding(EdgeInsets::symmetric(theme.spacing.xs, 0.0))
                    .text_wrap(true)
                    .text_anchor(Anchor::Center);
                let label = if name == CLOSED {
                    label.text_color(theme.buttons.secondary.disabled.text)
                } else {
                    label
                };
                row()
                    .id(map_id(name))
                    .look(calyx_ui::WidgetLook {
                        selected: theme.list_row.selected,
                        ..theme.buttons.secondary
                    })
                    .radius(CornerRadius::all(theme.corners.sm))
                    .selected(name == self.map)
                    .disabled(name == CLOSED)
                    .cursor(if name == CLOSED {
                        UiCursor::NotAllowed
                    } else {
                        UiCursor::Hand
                    })
                    .width(UiLength::Fill)
                    .height(UiLength::Px(height))
                    .child(label)
            });
            column()
                .width(UiLength::Fill)
                .flex_basis(UiLength::Px(0.0))
                .gap(gap)
                .children(places)
        });
        row().width(UiLength::Fill).gap(gap).children(columns)
    }

    fn readout(&self, theme: &Theme) -> Element {
        let (id, shows) = match &self.focused {
            Some((id, shows)) => (id.as_str(), if *shows { "Yes" } else { "No" }),
            None => ("Nothing", "No"),
        };
        let keys = if self.keys.is_empty() {
            "None yet".to_owned()
        } else {
            self.keys.join("  ")
        };
        let line = |name: &str, value: &str| fact(theme, name, 64.0, value);
        let lines = column().width(UiLength::Fill).children([
            line("Element", id),
            line("Shows", shows),
            line("Keys", &keys),
        ]);
        tile(theme, lines).width(UiLength::Fill)
    }

    fn moved(&self, theme: &Theme) -> Element {
        column()
            .width(UiLength::Fill)
            .gap(theme.spacing.md)
            .children([
                row().gap(theme.spacing.sm).children([
                    action(theme, "To the chosen map").id(TO_MAP),
                    action(theme, "To the field").id(TO_FIELD),
                ]),
                self.fields.text(theme, FIELD, "", "Type here"),
            ])
    }
}

fn order(theme: &Theme) -> Element {
    let stops = (1..=5).map(|place| {
        let id = format!("focus-order:{place}");
        let stop = action(theme, &place.to_string()).width(UiLength::Fill);
        if id == SKIPPED {
            stop.text_color(theme.colors.muted.on)
                .tab_stop(false)
                .id(id)
        } else {
            stop.id(id)
        }
    });
    row()
        .width(UiLength::Fill)
        .gap(theme.spacing.md)
        .children(stops)
}

fn marks(theme: &Theme) -> Element {
    let primary = theme.colors.primary;
    let filled = StylePatch::default()
        .background(primary.color)
        .text_color(primary.on);
    let underlined = StylePatch::default().text_color(primary.color);
    row().gap(theme.spacing.lg).children([
        button("Ring")
            .id("focus-ring")
            .height(UiLength::Px(crate::design::CONTROL_HEIGHT)),
        action(theme, "Filled")
            .id("focus-filled")
            .focus_style(filled),
        choice(theme, "focus-colored", "Colored", false).focus_style(underlined),
    ])
}

fn keys(theme: &Theme) -> Element {
    let uses: [(&str, &[&str], &[&str]); 6] = [
        ("Move", &["Tab"], &["D-pad", "Stick"]),
        ("Back", &["Shift", "Tab"], &[]),
        ("Press", &["Enter", "Space"], &["A"]),
        ("Slider", &["Left", "Right"], &["Left", "Right"]),
        ("Close", &["Esc"], &["B"]),
        ("Let go", &["Esc"], &["B"]),
    ];
    let caps = |keys: &[&str]| {
        row()
            .gap(theme.spacing.xs)
            .children(keys.iter().map(|key| key_cap(theme, key)))
    };
    let heads = ["", "Keyboard", "Gamepad"].map(|name| caption(theme, name));
    let lines = uses
        .into_iter()
        .flat_map(|(name, keyboard, gamepad)| [quiet(theme, name), caps(keyboard), caps(gamepad)]);
    column()
        .width(UiLength::Fill)
        .gap(theme.spacing.lg)
        .children([
            grid([UiLength::Px(56.0), UiLength::Fill, UiLength::Fill])
                .width(UiLength::Fill)
                .gap(theme.spacing.md)
                .line_gap(theme.spacing.md)
                .children(heads)
                .children(lines),
            quiet(
                theme,
                "A list scrolls to the row that gets focus. Focus stays inside an open dialog.",
            )
            .width(UiLength::Fill)
            .text_wrap(true),
        ])
}
