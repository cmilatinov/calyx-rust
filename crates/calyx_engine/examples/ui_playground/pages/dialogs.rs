//! Dialogs that keep input to themselves, and tooltips that stay in the window.

use calyx_engine::ui::{
    button, column, icon_button, image, panel, row, stack, text, Anchor, Dialog, EdgeInsets,
    Element, JustifyContent, Slider, TextField, Theme, UiFrame, UiLength,
};

use super::{Page, PageView};

/// The dialogs, by the id of each and the label of the button that opens it.
const DIALOGS: [(&str, &str); 3] = [
    ("dialogs-delete", "Delete the save"),
    ("dialogs-settings", "Settings"),
    ("dialogs-wait", "Reconnect"),
];
const DELETE: &str = DIALOGS[0].0;
const SETTINGS: &str = DIALOGS[1].0;
const WAIT: &str = DIALOGS[2].0;
/// Opens from the settings, over them.
const RESET: &str = "dialogs-reset";

const EDGES: [(Anchor, &str); 8] = [
    (Anchor::TopLeft, "Top left"),
    (Anchor::TopCenter, "Top"),
    (Anchor::TopRight, "Top right"),
    (Anchor::CenterLeft, "Left"),
    (Anchor::CenterRight, "Right"),
    (Anchor::BottomLeft, "Bottom left"),
    (Anchor::BottomCenter, "Bottom"),
    (Anchor::BottomRight, "Bottom right"),
];

pub struct Dialogs {
    /// The open dialogs.
    open: Vec<&'static str>,
    name: String,
    volume: f32,
}

impl Default for Dialogs {
    fn default() -> Self {
        Self {
            open: Vec::new(),
            name: "Captain".to_owned(),
            volume: 0.6,
        }
    }
}

fn title(theme: &Theme, value: &str) -> Element {
    text(value).text_style(theme.text.title)
}

fn note(theme: &Theme, value: &str) -> Element {
    text(value).text_style(theme.text.caption)
}

fn wrapped(value: &str) -> Element {
    text(value).text_wrap(true).max_width(UiLength::Px(320.0))
}

fn open_id(dialog: &str) -> String {
    format!("{dialog}-open")
}

/// The buttons at the end of a dialog, at its right.
fn answers<const N: usize>(theme: &Theme, answers: [Element; N]) -> Element {
    row()
        .gap(theme.spacing.md)
        .width(UiLength::Fill)
        .justify_content(JustifyContent::End)
        .children(answers)
}

fn build_cost(theme: &Theme) -> Element {
    let icon = |name| {
        let side = UiLength::Px(18.0);
        image(name).width(side).height(side)
    };
    column().gap(theme.spacing.sm).children([
        text("Build a road").text_style(theme.text.label),
        row()
            .gap(theme.spacing.md)
            .children([icon("flag"), text("1 wood, 1 brick")]),
        note(theme, "12 left"),
    ])
}

impl Dialogs {
    fn dialog(&self, theme: &Theme, id: &'static str) -> Element {
        match id {
            DELETE => Dialog::new(id).build().children([
                title(theme, "Delete the save?"),
                wrapped("The save \"Harbour, turn 41\" cannot be brought back."),
                answers(
                    theme,
                    [
                        button("Keep it").id("dialogs-delete-no"),
                        button("Delete")
                            .id("dialogs-delete-yes")
                            .look(theme.buttons.destructive)
                            .tooltip(text("There is no undo")),
                    ],
                ),
            ]),
            SETTINGS => Dialog::new(id).build().children([
                title(theme, "Settings"),
                note(theme, "Player name"),
                TextField::new("dialogs-name", &self.name)
                    .max_chars(24)
                    .build()
                    .width(UiLength::Px(300.0)),
                note(theme, "Volume"),
                Slider::new("dialogs-volume", self.volume, 0.0..=1.0)
                    .step(0.05)
                    .build()
                    .width(UiLength::Px(300.0)),
                answers(
                    theme,
                    [
                        button("Reset...").id(open_id(RESET)),
                        button("Done")
                            .id("dialogs-settings-done")
                            .look(theme.buttons.primary),
                    ],
                ),
            ]),
            RESET => Dialog::new(id).build().children([
                title(theme, "Reset the settings?"),
                answers(
                    theme,
                    [
                        button("Cancel").id("dialogs-reset-no"),
                        button("Reset")
                            .id("dialogs-reset-yes")
                            .look(theme.buttons.primary),
                    ],
                ),
            ]),
            _ => Dialog::new(id).closable(false).build().children([
                title(theme, "Reconnecting"),
                wrapped("Escape, B and a click outside do not close this one."),
                button("Give up").id("dialogs-wait-stop"),
            ]),
        }
    }

    fn close(&mut self, id: &str) {
        self.open.retain(|open| *open != id);
    }
}

impl Page for Dialogs {
    fn title(&self) -> &'static str {
        "Dialogs and tooltips"
    }

    fn description(&self) -> &'static str {
        "Panels that keep input to themselves, and hints beside an element."
    }

    fn icon(&self) -> &'static str {
        "dialog"
    }

    fn build(&self, view: PageView) -> Element {
        let theme = &self.theme();
        let openers = DIALOGS.map(|(id, label)| button(label).id(open_id(id)));
        let hints = row().gap(theme.spacing.md).children([
            icon_button("play")
                .id("dialogs-road")
                .tooltip(build_cost(theme)),
            icon_button("refresh")
                .id("dialogs-trade")
                .disabled(true)
                .tooltip(text("Roll the dice before you trade")),
            button("Name").id("dialogs-long").tooltip(wrapped(
                "A longer text wraps at the width its element sets.",
            )),
        ]);
        let middle = panel().anchor(Anchor::Center).children([
            title(theme, "Dialogs"),
            row().gap(theme.spacing.md).children(openers),
            title(theme, "Tooltips"),
            note(
                theme,
                "Rest the pointer on a button, or reach it with Tab or a gamepad.",
            ),
            hints,
        ]);
        let edges = EDGES.map(|(anchor, name)| {
            button(name)
                .id(format!("dialogs-edge-{name}"))
                .anchor(anchor)
                .tooltip(text(format!("{name}: this stays in the window")))
        });
        stack()
            .width(UiLength::Px(view.size.width))
            .height(UiLength::Px(view.size.height))
            .padding(EdgeInsets::all(theme.spacing.md))
            .children(edges)
            .child(middle)
            .children(self.open.iter().map(|id| self.dialog(theme, id)))
    }

    fn update(&mut self, frame: &UiFrame) {
        if let Some(name) = frame.text("dialogs-name") {
            self.name = name.to_owned();
        }
        if let Some(volume) = frame.slider("dialogs-volume") {
            self.volume = volume;
        }
        if frame.clicked("dialogs-reset-yes") {
            let defaults = Self::default();
            (self.name, self.volume) = (defaults.name, defaults.volume);
        }
        for (dialog, answers) in [
            (
                DELETE,
                ["dialogs-delete-no", "dialogs-delete-yes"].as_slice(),
            ),
            (SETTINGS, &["dialogs-settings-done"]),
            (RESET, &["dialogs-reset-no", "dialogs-reset-yes"]),
            (WAIT, &["dialogs-wait-stop"]),
        ] {
            let answered = answers.iter().any(|answer| frame.clicked(*answer));
            if answered || frame.close_requested(dialog) {
                self.close(dialog);
            }
            if frame.clicked(open_id(dialog)) {
                self.open.push(dialog);
            }
        }
    }
}
