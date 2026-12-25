//! Fields to type into, with a selection, a limit, numbers and colors, and a chat
//! that sends what is typed.

use calyx_ui::{
    column, grid, row, text, AlignItems, Anchor, ColorField, ColorPicker, CornerRadius, EdgeInsets,
    Element, NumberField, ScrollArea, TextField, Theme, UiColor, UiFrame, UiLength,
};

use super::{Page, PageView};
use crate::design::{
    action, caption, icon, key_cap, look_while, part, property, quiet, readable, readable_part,
    strong, tool, POPUP_MOTION,
};
use crate::fields::{self, styled, Fields, Number};

const NAME: &str = "text-fields-name";
const CHAT: &str = "text-fields-chat";
const SEND: &str = "text-fields-send";
const SEARCH: &str = "text-fields-search";
const DELAY: &str = "text-fields-delay";
const SPAWN: &str = "text-fields-spawn";
const LONGEST_NAME: usize = 24;
/// The color fields: the id of each, its name, and whether it has an alpha.
const COLORS: [(&str, &str, bool); 2] = [
    ("text-fields-smoke", "Smoke", true),
    ("text-fields-paint", "Paint", false),
];

pub struct TextFields {
    fields: Fields,
    name: String,
    search: String,
    delay: f64,
    colors: [UiColor; COLORS.len()],
    /// The color field whose picker is open.
    picking: Option<usize>,
    draft: String,
    messages: Vec<(&'static str, String)>,
}

impl Default for TextFields {
    fn default() -> Self {
        let messages = [
            ("Ada", "Is anyone at the bridge?"),
            ("Li", "I am, but my tracks are gone."),
            ("Ada", "Hold on. I bring a repair kit."),
        ];
        Self {
            fields: Fields::default(),
            name: "Captain Grace".to_owned(),
            search: "tank".to_owned(),
            delay: 250.0,
            colors: [
                UiColor::rgba(217, 210, 188, 160),
                UiColor::rgba(91, 157, 214, 255),
            ],
            picking: None,
            draft: String::new(),
            messages: messages.map(|(who, line)| (who, line.to_owned())).into(),
        }
    }
}

impl Page for TextFields {
    fn title(&self) -> &'static str {
        "Text fields"
    }

    fn description(&self) -> &'static str {
        "Typing, selecting, copying and sending."
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        let first = vec![
            part(
                theme,
                "A profile",
                "The page stores each value while you type.",
                self.profile(theme),
            ),
            part(
                theme,
                "Numbers",
                "Drag one sideways, slower with Shift. A click lets you type.",
                self.numbers(theme),
            ),
            part(
                theme,
                "Colors",
                "A click opens an area and bars to drag, and a field for the hex value.",
                self.color_fields(view),
            ),
        ];
        let second = vec![
            part(
                theme,
                "A chat",
                "Enter sends the line, and the field keeps focus.",
                self.chat(theme),
            ),
            part(
                theme,
                "Parts in a field",
                "An icon, a label or a button. Press anywhere in a box to type.",
                self.with_parts(theme),
            ),
        ];
        let third = vec![readable_part(
            theme,
            "Keys",
            "What a field does with the keyboard and the pointer.",
            keys(theme),
        )];
        view.columns(320.0, [first, second, third])
    }

    fn update(&mut self, frame: &UiFrame) {
        self.fields.update(frame);
        for number in spawn().iter().chain([&port()]) {
            self.fields.update_number(frame, number);
        }
        self.delay = frame.number(DELAY).unwrap_or(self.delay);
        for (index, (id, ..)) in COLORS.into_iter().enumerate() {
            if frame.clicked(id) {
                self.picking = Some(index);
            }
            if frame.close_requested(picker_id(id)) {
                self.picking = None;
            }
            self.colors[index] = frame.color(picker_id(id)).unwrap_or(self.colors[index]);
        }
        if let Some(name) = frame.text(NAME) {
            self.name = name.to_owned();
        }
        if let Some(search) = frame.text(SEARCH) {
            search.clone_into(&mut self.search);
        }
        if frame.clicked(clear_id(SEARCH)) {
            self.search.clear();
        }
        if let Some(draft) = frame.text(CHAT) {
            self.draft = draft.to_owned();
        }
        let sends = frame.submitted(CHAT) || frame.clicked(SEND);
        if sends && !self.draft.trim().is_empty() {
            self.messages.push(("You", std::mem::take(&mut self.draft)));
        }
    }
}

fn port() -> Number {
    Number::new("text-fields-port", "7777", 1.0).at_least(0.0)
}

fn spawn() -> [Number; 3] {
    fields::vector(SPAWN, ["12.5", "0.0", "-4.0"], 0.05)
}

fn picker_id(field: &str) -> String {
    format!("{field}-picker")
}

fn clear_id(field: &str) -> String {
    format!("{field}-clear")
}

/// A search field, with a button that clears it while it holds text.
fn search_field(theme: &Theme, id: &str, value: &str, is_off: bool) -> Element {
    let color = if is_off {
        theme.text_field.disabled.text
    } else {
        theme.colors.muted.on
    };
    let mut field = TextField::new(id, value)
        .placeholder("Search")
        .leading(icon("search", 14.0, color));
    if !value.is_empty() {
        let side = UiLength::Px(20.0);
        let clear = tool(theme, "close")
            .id(clear_id(id))
            .width(side)
            .height(side)
            .padding(EdgeInsets::all(theme.spacing.xs))
            .radius(CornerRadius::all(theme.spacing.xs));
        field = field.trailing(clear);
    }
    styled(theme, field.build()).disabled(is_off)
}

impl TextFields {
    fn profile(&self, theme: &Theme) -> Element {
        let line = |name: &str, control| property(theme, name, 88.0, control);
        let name = TextField::new(NAME, &self.name)
            .placeholder("Type a name")
            .max_chars(LONGEST_NAME)
            .build();
        let count = format!("{} of {LONGEST_NAME}", self.name.chars().count());
        let greeting = if self.name.trim().is_empty() {
            "Others see you as a guest.".to_owned()
        } else {
            format!("Others see you as {}.", self.name.trim())
        };
        let locked = TextField::new("text-fields-locked", "GRACE-4417").build();
        column()
            .width(UiLength::Fill)
            .gap(theme.spacing.md)
            .children([
                line("Name", styled(theme, name)),
                line(
                    "",
                    row().width(UiLength::Fill).gap(theme.spacing.md).children([
                        caption(theme, greeting).width(UiLength::Fill),
                        caption(theme, count),
                    ]),
                ),
                line(
                    "Motto",
                    self.fields
                        .text(theme, "text-fields-motto", "", "Nothing yet"),
                ),
                line("Friend code", styled(theme, locked).disabled(true)),
            ])
    }

    fn numbers(&self, theme: &Theme) -> Element {
        let line = |name: &str, control| property(theme, name, 88.0, control);
        let fields = &self.fields;
        column()
            .width(UiLength::Fill)
            .gap(theme.spacing.md)
            .children([
                line("Port", fields.number(theme, &port())),
                line("Spawn at", fields.vector(theme, SPAWN, &spawn())),
            ])
    }

    fn color_fields(&self, view: PageView) -> Element {
        let theme = view.theme;
        let fields = COLORS.into_iter().enumerate();
        let fields = fields.map(|(index, (id, name, has_alpha))| {
            let color = self.colors[index];
            let picker = (self.picking == Some(index)).then(|| {
                let picker = ColorPicker::new(picker_id(id), color).alpha(has_alpha);
                picker
                    .build(view.ui)
                    .enter(POPUP_MOTION)
                    .leave(POPUP_MOTION)
            });
            let field = styled(theme, ColorField::new(id, color).build());
            property(theme, name, 88.0, field.children(picker))
        });
        column()
            .width(UiLength::Fill)
            .gap(theme.spacing.md)
            .children(fields)
    }

    fn with_parts(&self, theme: &Theme) -> Element {
        let line = |name: &str, control| property(theme, name, 88.0, control);
        let delay = NumberField::new(DELAY, self.delay)
            .range(0.0..=5_000.0)
            .decimals(0)
            .trailing(caption(theme, "ms"));
        let square = search_field(theme, "text-fields-square", "", false);
        column()
            .width(UiLength::Fill)
            .gap(theme.spacing.md)
            .children([
                line("Search", search_field(theme, SEARCH, &self.search, false)),
                line("Delay", styled(theme, delay.build())),
                line("Square", square.radius(CornerRadius::none())),
                line("Disabled", search_field(theme, "text-fields-off", "", true)),
            ])
    }

    fn chat(&self, theme: &Theme) -> Element {
        let lines = self
            .messages
            .iter()
            .enumerate()
            .map(|(index, (who, line))| {
                let mine = *who == "You";
                let name = strong(theme, *who).text_color(if mine {
                    theme.colors.primary.color
                } else {
                    theme.colors.surface.on
                });
                let message = column()
                    .width(UiLength::Fill)
                    .children([name, text(line).width(UiLength::Fill).text_wrap(true)]);
                readable(theme, format!("text-fields-message:{index}"), message)
            });
        let log = ScrollArea::new("text-fields-log")
            .stick_to_end()
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Px(220.0))
            .background(theme.colors.muted.color)
            .radius(CornerRadius::all(theme.corners.sm))
            .child(
                column()
                    .width(UiLength::Fill)
                    .padding(EdgeInsets::all(theme.spacing.lg))
                    .gap(theme.spacing.md)
                    .children(lines),
            );
        let draft = TextField::new(CHAT, &self.draft)
            .placeholder("Say something")
            .keep_focus_on_submit()
            .build();
        let send = action(theme, "Send").id(SEND).look(look_while(
            theme.buttons.primary,
            self.draft.trim().is_empty(),
        ));
        column()
            .width(UiLength::Fill)
            .gap(theme.spacing.md)
            .children([
                log,
                row()
                    .width(UiLength::Fill)
                    .gap(theme.spacing.md)
                    .children([styled(theme, draft), send]),
            ])
    }
}

fn keys(theme: &Theme) -> Element {
    let uses: [(&[&str], &str); 11] = [
        (&["Drag"], "Selects up to the pointer"),
        (&["Double-click"], "Selects a word"),
        (&["Shift", "Arrows"], "Selects a character more or less"),
        (&["Shift", "Home"], "Selects back to the start"),
        (&["Ctrl", "Arrows"], "Goes to the next word"),
        (&["Ctrl", "Backspace"], "Deletes the word before"),
        (&["Ctrl", "A"], "Selects everything"),
        (&["Ctrl", "C / X / V"], "Copies, cuts and pastes"),
        (&["Ctrl", "Z"], "Undoes an edit"),
        (&["Ctrl", "Y"], "Redoes it"),
        (&["Enter"], "Submits, and Escape leaves the field"),
    ];
    let lines = uses.into_iter().flat_map(|(keys, effect)| {
        let keys = keys.iter().map(|key| key_cap(theme, key));
        [
            row()
                .gap(theme.spacing.xs)
                .align_items(AlignItems::Center)
                .children(keys)
                .anchor(Anchor::CenterLeft),
            quiet(theme, effect).width(UiLength::Fill).text_wrap(true),
        ]
    });
    grid([UiLength::Auto, UiLength::Fill])
        .width(UiLength::Fill)
        .gap(theme.spacing.xl)
        .line_gap(theme.spacing.md)
        .children(lines)
}
