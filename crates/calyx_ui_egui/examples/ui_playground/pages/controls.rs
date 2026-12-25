//! The uses of a combobox, every widget held in each of its states, and the same
//! widgets to try.

use calyx_ui::{
    auto_grid, button, column, container, grid, radio_button, row, sized_box, stack, text,
    AlignItems, Anchor, Border, CornerRadius, EdgeInsets, Element, ListOption, ListRow,
    PointerEvents, Slider, Theme, UiColor, UiContext, UiFrame, UiLength, WidgetLook,
};

use super::samples::{COMPONENTS, MATERIALS};
use super::{Page, PageView};
use crate::design::{
    self, action, caption, check_box, meter, option_room, part, property, quiet, quiet_look,
    readable_part, row_look, tool, CONTROL_HEIGHT,
};
use crate::fields::{self, Fields, Number};
use crate::pickers::{closed, Choice, Pickers};

const SAVE: &str = "controls-save";
const BACK: &str = "controls-back";
const DELETE: &str = "controls-delete";
const SYNC: &str = "controls-sync";
const VOLUME: &str = "controls-volume";
const MUTE: &str = "controls-mute";
const QUALITY: &str = "controls-quality";
const QUALITIES: [Choice; 3] = [
    Choice::new("Low"),
    Choice::new("Medium"),
    Choice::new("High"),
];
const SHADOWS: [(&str, &str); 2] = [("controls-soft", "Soft"), ("controls-hard", "Hard")];
const CAMERAS: [(&str, &str); 3] = [
    ("controls-chase", "Chase"),
    ("controls-cockpit", "Cockpit"),
    ("controls-free", "Free"),
];

const ASSET: &str = "controls-asset";
const TEXTURE: &str = "controls-texture";
/// How many textures there are.
const TEXTURES: usize = 5_000;
const POSITION: &str = "controls-position";
const ADD: &str = "controls-add";
const SHORT: &str = "controls-short";
const GROUPS: &str = "controls-groups";
const COLLISION_GROUPS: [Choice; 7] = [
    Choice::new("Ground"),
    Choice::new("Walls"),
    Choice::new("Tanks"),
    Choice::new("Shells"),
    Choice::new("Crates"),
    Choice::new("Water"),
    Choice::new("Triggers"),
];
const SIDES: &str = "controls-sides";
const SHOWN_SIDES: [Choice; 3] = [
    Choice::new("Front"),
    Choice::new("Back"),
    Choice::new("Edges"),
];
const BODIES: [Choice; 3] = [
    Choice::new("Dynamic"),
    Choice::new("Fixed"),
    Choice::new("Kinematic"),
];

/// The width under which the widgets to try lie under the table.
const SIDE_BY_SIDE: f32 = 1180.0;
const LIVE_WIDTH: f32 = 360.0;
/// How far the ring of focus is from its widget, as the engine draws it.
const RING_GAP: f32 = 2.0;

pub struct Controls {
    lists: Pickers,
    fields: Fields,
    /// What the player pressed last, and how many times in a row.
    pressed: Option<(&'static str, u32)>,
    volume: f32,
    muted: bool,
    quality: &'static str,
    shadows: &'static str,
    camera: &'static str,
    asset: &'static str,
    texture: String,
    added: Option<&'static str>,
    body: &'static str,
    groups: Vec<&'static str>,
    sides: Vec<&'static str>,
}

fn position() -> [Number; 3] {
    fields::vector(POSITION, ["0.0", "0.0", "4.5"], 0.05)
}

fn texture(index: usize) -> String {
    format!("texture_{index:04}")
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            lists: Pickers::default(),
            fields: Fields::default(),
            pressed: None,
            volume: 65.0,
            muted: false,
            quality: QUALITIES[1].name,
            shadows: SHADOWS[0].0,
            camera: CAMERAS[0].0,
            asset: "player_1",
            texture: texture(2_500),
            added: None,
            body: BODIES[0].name,
            groups: vec!["Ground", "Walls", "Tanks"],
            sides: vec!["Front"],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Resting,
    Hovered,
    Pressed,
    Focused,
    Selected,
    Disabled,
}

impl State {
    const ALL: [(Self, &'static str); 6] = [
        (Self::Resting, "Rest"),
        (Self::Hovered, "Hover"),
        (Self::Pressed, "Pressed"),
        (Self::Focused, "Focus"),
        (Self::Disabled, "Disabled"),
        (Self::Selected, "Selected"),
    ];

    /// `widget` as `look` has it in this state, whatever the player does.
    fn hold(self, view: PageView, look: WidgetLook, widget: Element) -> Element {
        let theme = view.theme;
        let resting = match self {
            Self::Hovered => look.hovered,
            Self::Pressed => look.pressed,
            _ => look.resting,
        };
        // The ring has whole pixels, as the one the engine draws.
        let (gap, width) = (
            view.whole_pixels(RING_GAP),
            view.whole_pixels(theme.borders.thick),
        );
        let ring = if self == Self::Focused {
            theme.colors.ring
        } else {
            UiColor::TRANSPARENT
        };
        let widget = widget
            .look(WidgetLook { resting, ..look })
            .selected(self == Self::Selected)
            .disabled(self == Self::Disabled)
            .tab_stop(false)
            .pointer_events(PointerEvents::None);
        container()
            .padding(EdgeInsets::all(gap + width))
            .border(Border::solid(ring, width))
            .radius(CornerRadius::all(theme.corners.sm + gap + width))
            .child(widget)
    }
}

impl Page for Controls {
    fn title(&self) -> &'static str {
        "Controls"
    }

    fn description(&self) -> &'static str {
        "Every widget, and how each one answers the player."
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        let states = readable_part(
            theme,
            "States",
            "Held still to compare. Only options, tabs and rows can be selected.",
            states(view),
        );
        let live = part(
            theme,
            "Try them",
            "With the mouse, the keyboard or a gamepad.",
            self.live(view.ui, theme),
        );
        let comboboxes = part(
            theme,
            "Combobox",
            "A list opens at the field. What is chosen has a green fill.",
            self.comboboxes(view.ui, theme),
        );
        view.beside(
            vec![comboboxes, states],
            vec![live],
            LIVE_WIDTH,
            SIDE_BY_SIDE,
        )
    }

    fn update(&mut self, frame: &UiFrame) {
        self.fields.update(frame);
        for number in &position() {
            self.fields.update_number(frame, number);
        }
        for (id, name) in [
            (SAVE, "Save"),
            (BACK, "Back"),
            (DELETE, "Delete"),
            (SYNC, "Sync"),
        ] {
            if frame.clicked(id) {
                let before = self.pressed.filter(|(pressed, _)| *pressed == name);
                self.pressed = Some((name, before.map_or(1, |(_, times)| times + 1)));
            }
        }
        for (id, _) in SHADOWS {
            if frame.clicked(id) {
                self.shadows = id;
            }
        }
        for (id, _) in CAMERAS {
            if frame.clicked(id) {
                self.camera = id;
            }
        }
        self.volume = frame.slider(VOLUME).unwrap_or(self.volume);
        self.muted ^= frame.clicked(MUTE);

        let lists = &mut self.lists;
        for (id, choices, chosen) in [
            (QUALITY, &QUALITIES[..], &mut self.quality),
            (ASSET, &MATERIALS[..], &mut self.asset),
            (SHORT, &BODIES[..], &mut self.body),
        ] {
            *chosen = lists.update(frame, id, choices).unwrap_or(chosen);
        }
        if let Some(texture) = lists.picked(frame, TEXTURE) {
            self.texture = texture.to_owned();
        }
        lists.update_many(frame, GROUPS, &COLLISION_GROUPS, &mut self.groups);
        lists.update_many(frame, SIDES, &SHOWN_SIDES, &mut self.sides);
        self.added = lists.update(frame, ADD, &COMPONENTS).or(self.added);
    }
}

/// A widget of the table of states: its name, the theme's look for it, whether
/// it can be selected, and what makes one.
type Sample = (&'static str, WidgetLook, bool, fn(&Theme, State) -> Element);

fn states(view: PageView) -> Element {
    let theme = view.theme;
    let widgets: [Sample; 12] = [
        ("Main button", theme.buttons.primary, false, |theme, _| {
            action(theme, "Save").font(theme.text.title.font)
        }),
        ("Button", theme.buttons.secondary, false, |theme, _| {
            action(theme, "Back")
        }),
        (
            "Dangerous button",
            theme.buttons.destructive,
            false,
            |theme, _| action(theme, "Delete"),
        ),
        ("Icon button", quiet_look(theme), false, |theme, _| {
            tool(theme, "search")
        }),
        ("Text field", theme.text_field, false, |theme, state| {
            Fields::default().text(theme, &format!("held-text:{state:?}"), "arena", "")
        }),
        ("Number field", theme.text_field, false, |theme, state| {
            let number = Number::new(format!("held:{state:?}"), "4.5", 0.05);
            Fields::default().number(theme, &number)
        }),
        ("Combobox", theme.text_field, false, |theme, state| {
            closed(theme, &format!("held-combobox:{state:?}"), "Dynamic")
        }),
        ("Slider", theme.slider, false, |_, state| {
            Slider::new(format!("held-slider:{state:?}"), 0.6, 0.0..=1.0).build()
        }),
        ("Tab", theme.buttons.choice, true, |theme, _| {
            action(theme, "Scene")
        }),
        ("List row", row_look(theme), true, |theme, state| {
            let color = if state == State::Disabled {
                theme.list_row.disabled.text
            } else {
                theme.colors.surface.on
            };
            ListRow::new(text("Tank").text_color(color))
                .build()
                .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
        }),
        ("Checkbox", theme.toggle, true, |theme, state| {
            option_room(theme, check_box("Fog", state == State::Selected))
        }),
        ("Radio button", theme.toggle, true, |theme, state| {
            option_room(theme, radio_button("Soft", state == State::Selected))
        }),
    ];
    let around = view.whole_pixels(RING_GAP) + view.whole_pixels(theme.borders.thick);
    let heads = State::ALL.map(|(_, name)| {
        caption(theme, name).margin(EdgeInsets {
            left: around,
            ..EdgeInsets::ZERO
        })
    });
    let rows = widgets.iter().flat_map(|(name, look, selectable, make)| {
        let cells = State::ALL.map(|(state, _)| {
            if state == State::Selected && !selectable {
                return sized_box();
            }
            let widget = make(theme, state);
            // These are as wide as their content, and so is the ring.
            let fits = *look == theme.toggle || *name == "Icon button";
            if fits {
                // The room of an option takes no space in a page, but does here.
                let widget = widget.margin(EdgeInsets::ZERO);
                return stack()
                    .height(UiLength::Px(CONTROL_HEIGHT + 2.0 * around))
                    .child(state.hold(view, *look, widget).anchor(Anchor::CenterLeft));
            }
            let widget = widget
                .width(UiLength::Fill)
                .height(UiLength::Px(CONTROL_HEIGHT));
            state.hold(view, *look, widget).width(UiLength::Fill)
        });
        let name = quiet(theme, *name).anchor(Anchor::CenterLeft);
        [name].into_iter().chain(cells)
    });
    let mut columns = vec![UiLength::Px(108.0)];
    columns.extend([UiLength::Fill; 6]);
    grid(columns)
        .width(UiLength::Fill)
        .gap(theme.spacing.md)
        .line_gap(2.0)
        .child(sized_box())
        .children(heads)
        .children(rows)
}

impl Controls {
    /// The same widgets for the player to use.
    fn live(&self, ui: &UiContext, theme: &Theme) -> Element {
        let spacing = theme.spacing;
        let line = |name: &str, control| property(theme, name, 96.0, control);
        let hint = |value| caption(theme, value).text_color(theme.colors.surface.on);
        let buttons = row().gap(spacing.sm).children([
            action(theme, "Save")
                .id(SAVE)
                .look(theme.buttons.primary)
                .font(theme.text.title.font),
            action(theme, "Back").id(BACK),
            action(theme, "Delete")
                .id(DELETE)
                .look(theme.buttons.destructive),
            tool(theme, "refresh")
                .id(SYNC)
                .tooltip(hint("Sync the save file")),
        ]);
        let pressed = match self.pressed {
            Some((name, 1)) => format!("{name} pressed"),
            Some((name, times)) => format!("{name} pressed {times} times"),
            None => "Press one".to_owned(),
        };
        let cameras = row().gap(spacing.xs).children(CAMERAS.map(|(id, name)| {
            button(name)
                .id(id)
                .look(theme.buttons.choice)
                .selected(self.camera == id)
                .height(UiLength::Px(CONTROL_HEIGHT))
                .padding(EdgeInsets::symmetric(10.0, 0.0))
        }));
        let option = |id: &str, option| {
            option_room(theme, option)
                .id(id)
                .height(UiLength::Px(CONTROL_HEIGHT))
        };
        let shadows = row()
            .gap(spacing.xl)
            .children(SHADOWS.map(|(id, name)| option(id, radio_button(name, self.shadows == id))));
        let volume = Slider::new(VOLUME, self.volume, 0.0..=100.0)
            .step(5.0)
            .build()
            .disabled(self.muted)
            .width(UiLength::Fill)
            .height(UiLength::Px(CONTROL_HEIGHT));
        let level = if self.muted { 0.0 } else { self.volume };
        let volume = row()
            .gap(spacing.md)
            .align_items(AlignItems::Center)
            .children([
                volume,
                text(format!("{level:.0}"))
                    .width(UiLength::Px(24.0))
                    .text_anchor(Anchor::CenterRight),
            ]);
        let output = stack()
            .height(UiLength::Px(CONTROL_HEIGHT))
            .child(meter(theme, level / 100.0).anchor(Anchor::CenterLeft));
        column().width(UiLength::Fill).gap(spacing.md).children([
            line("Buttons", buttons),
            line(
                "",
                quiet(theme, pressed).margin(EdgeInsets {
                    top: -spacing.xs,
                    ..EdgeInsets::ZERO
                }),
            ),
            line("Camera", cameras),
            line("Shadows", shadows),
            line(
                "Quality",
                self.lists.field(ui, QUALITY, &QUALITIES, self.quality),
            ),
            line(
                "Player name",
                self.fields.text(theme, "controls-name", "", "Type a name"),
            ),
            line("Position", self.fields.vector(theme, POSITION, &position())),
            line(
                "",
                caption(
                    theme,
                    "Drag a number, slower with Shift, or click it to type.",
                )
                .width(UiLength::Fill)
                .text_wrap(true),
            ),
            line("Volume", volume),
            line("Sound", option(MUTE, check_box("Mute", self.muted))),
            line("Output level", output),
        ])
    }

    /// A list of thousands of options, of which only those in view are built.
    fn textures(&self, ui: &UiContext, theme: &Theme) -> Element {
        let options = (0..TEXTURES).map(|index| {
            let name = texture(index);
            ListOption::new(name.as_str(), name.as_str()).hint("textures")
        });
        let chosen = |list: calyx_ui::OptionList| list.chosen([&self.texture]);
        let list = self.lists.list(ui, TEXTURE, options, chosen);
        closed(theme, TEXTURE, &self.texture).children(list)
    }

    fn comboboxes(&self, ui: &UiContext, theme: &Theme) -> Element {
        let lists = &self.lists;
        let added = self.added.map(|name| {
            quiet(theme, format!("Added {name}")).margin(EdgeInsets {
                left: theme.spacing.md,
                ..EdgeInsets::ZERO
            })
        });
        let add = column()
            .width(UiLength::Fill)
            .gap(theme.spacing.sm)
            .child(lists.add(ui, ADD, &COMPONENTS, "Add component"))
            .children(added);
        let uses = [
            (
                "Asset",
                "Groups, a preview and the folder of each asset.",
                lists.field(ui, ASSET, &MATERIALS, self.asset),
            ),
            (
                "Search in 5,000 textures",
                "Matches are marked. Arrows move, Enter picks, Escape closes.",
                self.textures(ui, theme),
            ),
            ("Add component", "The same list, opened from a button.", add),
            (
                "Short list",
                "Five choices or fewer show no search field.",
                lists.field(ui, SHORT, &BODIES, self.body),
            ),
            (
                "Several choices",
                "The list stays open while you add and remove some.",
                lists.field_of_many(ui, GROUPS, &COLLISION_GROUPS, &self.groups),
            ),
            (
                "Several from a short list",
                "Up to two choices show by name.",
                lists.field_of_many(ui, SIDES, &SHOWN_SIDES, &self.sides),
            ),
        ];
        auto_grid(220.0)
            .width(UiLength::Fill)
            .gap(theme.spacing.xl)
            .line_gap(theme.spacing.xl)
            .children(uses.map(|(name, note, field)| {
                // Two lines, so that the fields are next to each other.
                let note = caption(theme, note)
                    .width(UiLength::Fill)
                    .height(UiLength::Px(36.0))
                    .text_wrap(true)
                    .text_anchor(Anchor::TopLeft);
                column()
                    .width(UiLength::Fill)
                    .gap(theme.spacing.xs)
                    .children([design::strong(theme, name), note, field])
            }))
    }
}
