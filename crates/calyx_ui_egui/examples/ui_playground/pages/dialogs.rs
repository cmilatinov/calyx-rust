//! Dialogs that keep input to themselves, and tooltips that stay in the window.

use calyx_ui::{
    column, row, stack, text, Anchor, Dialog, EdgeInsets, Element, JustifyContent, Slider, Theme,
    UiFrame, UiLength,
};

use super::{Page, PageView};
use crate::design::{
    action, caption, hairline, icon, part, property, quiet, strong, title, tool, CONTROL_HEIGHT,
    DIALOG_MOTION, POPUP_MOTION,
};
use crate::fields::Fields;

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
const NAME: &str = "dialogs-name";
const VOLUME: &str = "dialogs-volume";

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

const DIALOG_WIDTH: f32 = 340.0;
/// How wide the panels at the left are.
const SIDE_WIDTH: f32 = 400.0;
/// What the panel at the right has above and below its buttons.
const EDGES_HEAD: f32 = 92.0;

pub struct Dialogs {
    /// The open dialogs.
    open: Vec<&'static str>,
    fields: Fields,
    volume: f32,
    answer: Option<&'static str>,
}

impl Default for Dialogs {
    fn default() -> Self {
        Self {
            open: Vec::new(),
            fields: Fields::default(),
            volume: 0.6,
            answer: None,
        }
    }
}

fn open_id(dialog: &str) -> String {
    format!("{dialog}-open")
}

/// The buttons that end a dialog, with what each one does.
const ANSWERS: [(&str, &str, &str); 6] = [
    (DELETE, "dialogs-delete-no", "You kept the save."),
    (DELETE, "dialogs-delete-yes", "The save is gone."),
    (SETTINGS, "dialogs-settings-done", "The settings are saved."),
    (RESET, "dialogs-reset-no", "The settings stay."),
    (RESET, "dialogs-reset-yes", "The settings are reset."),
    (WAIT, "dialogs-wait-stop", "You left the match."),
];

/// The content of a tooltip, which moves in with it.
fn hint(id: &str, content: Element) -> Element {
    column()
        .id(format!("{id}-hint"))
        .enter(POPUP_MOTION)
        .leave(POPUP_MOTION)
        .child(content)
}

fn dialog(theme: &Theme, dialog: Dialog, id: &str, content: Vec<Element>) -> Element {
    dialog
        .build()
        .id(id)
        .enter(DIALOG_MOTION)
        .leave(DIALOG_MOTION)
        .width(UiLength::Px(DIALOG_WIDTH))
        .padding(EdgeInsets::all(20.0))
        .gap(theme.spacing.lg)
        .children(content)
}

/// The buttons at the end of a dialog, at its right.
fn answers<const N: usize>(theme: &Theme, answers: [Element; N]) -> Element {
    row()
        .gap(theme.spacing.md)
        .width(UiLength::Fill)
        .padding(EdgeInsets {
            top: theme.spacing.sm,
            ..EdgeInsets::ZERO
        })
        .justify_content(JustifyContent::End)
        .children(answers)
}

fn build_cost(theme: &Theme) -> Element {
    column().gap(theme.spacing.sm).children([
        strong(theme, "Build a road"),
        row().gap(theme.spacing.md).children([
            icon("cube", 15.0, theme.colors.primary.color),
            text("1 wood, 1 brick"),
        ]),
        caption(theme, "12 left"),
    ])
}

impl Dialogs {
    fn dialog(&self, theme: &Theme, id: &'static str) -> Element {
        let looks = theme.buttons;
        let wrapped = |value: &str| quiet(theme, value).width(UiLength::Fill).text_wrap(true);
        let line = |name: &str, control| property(theme, name, 88.0, control);
        let content = match id {
            DELETE => vec![
                title(theme, "Delete the save?"),
                wrapped("The save \"Harbour, turn 41\" cannot be brought back."),
                answers(
                    theme,
                    [
                        action(theme, "Keep it").id("dialogs-delete-no"),
                        action(theme, "Delete")
                            .id("dialogs-delete-yes")
                            .look(looks.destructive)
                            .tooltip(hint(id, text("There is no undo"))),
                    ],
                ),
            ],
            SETTINGS => vec![
                title(theme, "Settings"),
                line(
                    "Name",
                    self.fields.text(theme, NAME, "Captain", "Type a name"),
                ),
                line(
                    "Volume",
                    Slider::new(VOLUME, self.volume, 0.0..=1.0)
                        .step(0.05)
                        .build()
                        .height(UiLength::Px(CONTROL_HEIGHT)),
                ),
                hairline(theme),
                answers(
                    theme,
                    [
                        action(theme, "Reset...").id(open_id(RESET)),
                        action(theme, "Done")
                            .id("dialogs-settings-done")
                            .look(looks.primary),
                    ],
                ),
            ],
            RESET => vec![
                title(theme, "Reset the settings?"),
                wrapped("This dialog lies over the other one and alone takes input."),
                answers(
                    theme,
                    [
                        action(theme, "Cancel").id("dialogs-reset-no"),
                        action(theme, "Reset")
                            .id("dialogs-reset-yes")
                            .look(looks.primary),
                    ],
                ),
            ],
            _ => vec![
                title(theme, "Reconnecting"),
                wrapped("Escape, B and a click outside do not close this one."),
                answers(theme, [action(theme, "Give up").id("dialogs-wait-stop")]),
            ],
        };
        let kind = Dialog::new(id).closable(id != WAIT);
        dialog(theme, kind, id, content)
    }
}

impl Page for Dialogs {
    fn title(&self) -> &'static str {
        "Dialogs and tooltips"
    }

    fn description(&self) -> &'static str {
        "Panels that keep input to themselves, and hints beside an element."
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        let openers = DIALOGS.map(|(id, label)| action(theme, label).id(open_id(id)));
        let answer = self.answer.unwrap_or("Nothing answered yet.");
        let dialogs = column().gap(theme.spacing.md).children([
            row().gap(theme.spacing.md).children(openers),
            quiet(theme, answer),
        ]);
        let long = text("A longer text wraps at the width its element sets.")
            .text_wrap(true)
            .max_width(UiLength::Px(200.0));
        let hints = row().gap(theme.spacing.md).children([
            action(theme, "Build a road")
                .id("dialogs-road")
                .tooltip(hint("dialogs-road", build_cost(theme))),
            action(theme, "Trade")
                .id("dialogs-trade")
                .disabled(true)
                .tooltip(hint(
                    "dialogs-trade",
                    text("Roll the dice before you trade"),
                )),
            tool(theme, "refresh")
                .id("dialogs-sync")
                .tooltip(hint("dialogs-sync", long)),
        ]);
        let edges = EDGES.map(|(anchor, name)| {
            let id = format!("dialogs-edge-{name}");
            let content = text(format!("{name}: this stays in the window"));
            action(theme, name)
                .id(&*id)
                .anchor(anchor)
                .tooltip(hint(&id, content))
        });
        let height = (view.size.height - EDGES_HEAD).max(200.0);
        let main = vec![part(
            theme,
            "At the edges",
            "A hint moves to stay inside the window.",
            stack()
                .width(UiLength::Fill)
                .height(UiLength::Px(height))
                .children(edges),
        )];
        let side = vec![
            part(
                theme,
                "Dialogs",
                "The view behind one is dimmed. Escape, B or a click outside closes it.",
                dialogs,
            ),
            part(
                theme,
                "Tooltips",
                "Rest the pointer on a button, or reach it with Tab or a gamepad.",
                hints,
            ),
        ];
        stack()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .child(view.beside(side, main, view.size.width - SIDE_WIDTH, 0.0))
            .children(self.open.iter().map(|id| self.dialog(theme, id)))
    }

    fn update(&mut self, frame: &UiFrame) {
        self.fields.update(frame);
        self.volume = frame.slider(VOLUME).unwrap_or(self.volume);
        if frame.clicked("dialogs-reset-yes") {
            let defaults = Self::default();
            (self.fields, self.volume) = (defaults.fields, defaults.volume);
        }
        for (dialog, button, effect) in ANSWERS {
            if frame.clicked(button) {
                self.answer = Some(effect);
                self.open.retain(|open| *open != dialog);
            }
        }
        self.open.retain(|open| !frame.close_requested(*open));
        for dialog in [DELETE, SETTINGS, RESET, WAIT] {
            if frame.clicked(open_id(dialog)) {
                self.open.push(dialog);
            }
        }
    }
}
