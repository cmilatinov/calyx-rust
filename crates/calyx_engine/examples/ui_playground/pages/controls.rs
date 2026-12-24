//! Every widget held in each of its states, beside the same widgets to try.

use calyx_engine::ui::{
    button, checkbox, column, container, grid, icon_button, labeled_icon_button, radio_button, row,
    sized_box, stack, AlignItems, Anchor, Border, CornerRadius, EdgeInsets, Element, ListRow,
    PointerEvents, Slider, TextField, Theme, UiFrame, UiLength, WidgetLook,
};

use super::{Page, PageView};
use crate::app::PAGE_MARGIN;
use crate::design::{caption, label, meter, section, segments, setting, CONTROL_HEIGHT};

const SAVE: &str = "controls-save";
const SYNC: &str = "controls-sync";
const PLAY: &str = "controls-play";
const DELETE: &str = "controls-delete";
const VOLUME: &str = "controls-volume";
const MUTE: &str = "controls-mute";
const NAME: &str = "controls-name";
const QUALITIES: [(&str, &str); 3] = [
    ("controls-low", "Low"),
    ("controls-medium", "Medium"),
    ("controls-high", "High"),
];
const CAMERAS: [(&str, &str); 3] = [
    ("controls-chase", "Chase"),
    ("controls-cockpit", "Cockpit"),
    ("controls-free", "Free"),
];

/// The height of a page that has room to spread the table of states.
const TALL: f32 = 700.0;
/// How high a held widget is, and how far the rows are apart, in a lower page. The
/// whole table then shows at 1024 by 576.
const LOW_ROW: (f32, f32) = (36.0, 4.0);
const TALL_ROW: (f32, f32) = (CONTROL_HEIGHT, 12.0);
/// The width under which the two panels lie under each other.
const SIDE_BY_SIDE: f32 = 1140.0;
/// The space around a held widget, which its focus ring takes.
const RING_ROOM: f32 = 4.0;

pub struct Controls {
    /// What the player pressed last, and how many times in a row.
    pressed: Option<(&'static str, u32)>,
    volume: f32,
    muted: bool,
    quality: &'static str,
    camera: &'static str,
    name: String,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            pressed: None,
            volume: 65.0,
            muted: false,
            quality: QUALITIES[1].0,
            camera: CAMERAS[0].0,
            name: String::new(),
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
    fn hold(self, theme: &Theme, look: WidgetLook, widget: Element) -> Element {
        let resting = match self {
            Self::Hovered => look.hovered,
            Self::Pressed => look.pressed,
            Self::Focused => look.focused,
            _ => look.resting,
        };
        // A text field marks focus with its border alone.
        let has_ring = self == Self::Focused && look != theme.text_field;
        let ring = if has_ring {
            theme.colors.ring
        } else {
            theme.colors.ring.with_alpha(0.0)
        };
        let widget = widget
            .look(WidgetLook { resting, ..look })
            .selected(self == Self::Selected)
            .disabled(self == Self::Disabled)
            .pointer_events(PointerEvents::None);
        container()
            .padding(EdgeInsets::all(RING_ROOM))
            .border(Border::solid(ring, theme.borders.thick))
            .radius(CornerRadius::all(theme.corners.sm + RING_ROOM))
            .child(widget)
    }
}

impl Page for Controls {
    fn title(&self) -> &'static str {
        "Controls"
    }

    fn description(&self) -> &'static str {
        "Buttons, options, sliders, fields and rows, and how each one answers the player."
    }

    fn icon(&self) -> &'static str {
        "controls"
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        let states = states(theme, view.size.height >= TALL);
        if view.content_width() < SIDE_BY_SIDE {
            return view.body([states.width(UiLength::Fill), self.live(theme)]);
        }
        view.body([row()
            .width(UiLength::Fill)
            .gap(theme.spacing.lg)
            .align_items(AlignItems::Stretch)
            .children([
                states.width(UiLength::Fill),
                self.live(theme).width(UiLength::Px(380.0)).gap(PAGE_MARGIN),
            ])])
    }

    fn update(&mut self, frame: &UiFrame) {
        for (id, name) in [
            (SAVE, "Save"),
            (SYNC, "Sync"),
            (PLAY, "Play"),
            (DELETE, "Delete"),
        ] {
            if frame.clicked(id) {
                let before = self.pressed.filter(|(pressed, _)| *pressed == name);
                self.pressed = Some((name, before.map_or(1, |(_, times)| times + 1)));
            }
        }
        for (id, _) in QUALITIES {
            if frame.clicked(id) {
                self.quality = id;
            }
        }
        for (id, _) in CAMERAS {
            if frame.clicked(id) {
                self.camera = id;
            }
        }
        self.volume = frame.slider(VOLUME).unwrap_or(self.volume);
        self.muted ^= frame.clicked(MUTE);
        if let Some(name) = frame.text(NAME) {
            self.name = name.to_owned();
        }
    }
}

/// A widget of the table of states: its name, the theme's look for it, whether
/// it can be selected, and what makes one.
type Held = (&'static str, WidgetLook, bool, fn(&Theme, State) -> Element);

fn states(theme: &Theme, is_tall: bool) -> Element {
    let (height, line_gap) = if is_tall { TALL_ROW } else { LOW_ROW };
    let widgets: [Held; 9] = [
        ("Primary", theme.buttons.primary, false, |_, _| {
            button("Play")
        }),
        ("Secondary", theme.buttons.secondary, false, |_, _| {
            button("Back")
        }),
        ("Destructive", theme.buttons.destructive, false, |_, _| {
            button("Delete")
        }),
        ("Text field", theme.text_field, false, |_, state| {
            TextField::new(format!("held-field-{state:?}"), "Ada").build()
        }),
        ("Slider", theme.slider, false, |_, state| {
            Slider::new(format!("held-slider-{state:?}"), 0.6, 0.0..=1.0).build()
        }),
        ("Choice", theme.buttons.choice, true, |_, _| button("Video")),
        ("List row", theme.list_row, true, |theme, state| {
            let color = if state == State::Disabled {
                theme.list_row.disabled.text
            } else {
                theme.colors.surface.on
            };
            ListRow::new(label(theme, "Harbor").text_color(color))
                .build()
                .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
        }),
        ("Checkbox", theme.toggle, true, |_, state| {
            checkbox("Fog", state == State::Selected)
        }),
        ("Radio button", theme.toggle, true, |_, state| {
            radio_button("High", state == State::Selected)
        }),
    ];
    let heads = State::ALL.map(|(_, name)| {
        caption(theme, name).margin(EdgeInsets {
            left: RING_ROOM,
            ..EdgeInsets::ZERO
        })
    });
    let rows = widgets.iter().flat_map(|(name, look, selectable, make)| {
        let name = label(theme, *name).anchor(Anchor::CenterLeft);
        let cells = State::ALL.map(|(state, _)| {
            if state == State::Selected && !selectable {
                return sized_box();
            }
            let widget = make(theme, state);
            // The ring of an option lies close around its box and its label.
            if *look == theme.toggle {
                let held = state.hold(theme, *look, widget);
                return stack()
                    .height(UiLength::Px(height + 2.0 * RING_ROOM))
                    .child(held.anchor(Anchor::CenterLeft));
            }
            let widget = widget.width(UiLength::Fill).height(UiLength::Px(height));
            state.hold(theme, *look, widget).width(UiLength::Fill)
        });
        [name].into_iter().chain(cells)
    });
    let mut columns = vec![UiLength::Px(112.0)];
    columns.extend([UiLength::Fill; 6]);
    section(
        theme,
        "Every state",
        "Held still to compare. Only options and rows can be selected.",
    )
    .child(
        grid(columns)
            .width(UiLength::Fill)
            .gap(theme.spacing.sm)
            .line_gap(line_gap)
            .child(sized_box())
            .children(heads)
            .children(rows),
    )
}

impl Controls {
    /// The same widgets for the player to use.
    fn live(&self, theme: &Theme) -> Element {
        let spacing = theme.spacing;
        let high = UiLength::Px(CONTROL_HEIGHT);
        let pressed = match self.pressed {
            Some((name, 1)) => format!("{name} pressed"),
            Some((name, times)) => format!("{name} pressed {times} times"),
            None => "Press one".to_owned(),
        };
        let hint = |value| caption(theme, value).text_color(theme.colors.surface.on);
        let buttons = row().gap(spacing.sm).children([
            button("Save")
                .id(SAVE)
                .look(theme.buttons.primary)
                .height(high),
            labeled_icon_button("play", "Play")
                .id(PLAY)
                .gap(spacing.sm)
                .height(high),
            icon_button("refresh")
                .id(SYNC)
                .width(high)
                .height(high)
                .tooltip(hint("Sync the save file")),
            icon_button("close")
                .id(DELETE)
                .look(theme.buttons.destructive)
                .width(high)
                .height(high)
                .tooltip(hint("Delete the save file")),
        ]);
        let camera = segments(theme, self.camera, &CAMERAS);
        let quality = row()
            .gap(spacing.xl)
            .children(QUALITIES.map(|(id, name)| radio_button(name, self.quality == id).id(id)));
        let volume = Slider::new(VOLUME, self.volume, 0.0..=100.0)
            .step(5.0)
            .build()
            .disabled(self.muted)
            .width(UiLength::Fill);
        let level = if self.muted { 0.0 } else { self.volume };
        let name = TextField::new(NAME, &self.name)
            .placeholder("Type a name")
            .max_chars(20)
            .build()
            .width(UiLength::Fill)
            .height(high);
        section(
            theme,
            "Try them",
            "With the mouse, the keyboard or a gamepad.",
        )
        .width(UiLength::Fill)
        .gap(spacing.xl)
        .children([
            setting(theme, "Buttons", Some(pressed), buttons),
            setting(theme, "Camera", None, camera),
            setting(theme, "Shadows", None, quality),
            setting(theme, "Player name", None, name),
            setting(
                theme,
                "Volume",
                Some(format!("{level:.0}")),
                column()
                    .width(UiLength::Fill)
                    .gap(spacing.md)
                    .children([volume, checkbox("Mute", self.muted).id(MUTE)]),
            ),
            setting(theme, "Output level", None, meter(theme, level / 100.0)),
        ])
    }
}
