//! Checkboxes, radio buttons and sliders: a settings panel that changes the
//! page's values, and every control in its fixed states.

use calyx_engine::ui::{
    checkbox, column, grid, radio_button, row, text, AlignItems, Anchor, Border, CornerRadius,
    EdgeInsets, Element, Slider, Theme, UiFrame, UiLength,
};

use super::{Page, PageView};

const QUALITIES: [(&str, &str); 3] = [
    ("controls-low", "Low"),
    ("controls-medium", "Medium"),
    ("controls-high", "High"),
];
const VSYNC: &str = "controls-vsync";
const SUBTITLES: &str = "controls-subtitles";
const VOLUME: &str = "controls-volume";
const FIELD_OF_VIEW: &str = "controls-field-of-view";
const DISABLED: &str = "controls-disabled";

pub struct Controls {
    quality: &'static str,
    vsync: bool,
    subtitles: bool,
    volume: f32,
    field_of_view: f32,
    /// Whether the settings are disabled.
    disabled: bool,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            quality: QUALITIES[1].0,
            vsync: true,
            subtitles: false,
            volume: 0.6,
            field_of_view: 90.0,
            disabled: false,
        }
    }
}

fn panel(theme: &Theme, title: &str) -> Element {
    column()
        .padding(EdgeInsets::all(theme.spacing.xl))
        .gap(theme.spacing.lg)
        .background(theme.colors.surface.color)
        .border(Border::solid(theme.colors.border, theme.borders.thin))
        .radius(CornerRadius::all(theme.corners.md))
        .child(text(title).text_style(theme.text.title))
}

fn note(theme: &Theme, value: impl Into<String>) -> Element {
    text(value)
        .text_style(theme.text.caption)
        .anchor(Anchor::CenterLeft)
}

impl Controls {
    fn settings(&self, theme: &Theme) -> Element {
        let qualities = QUALITIES.map(|(id, label)| {
            radio_button(label, self.quality == id)
                .id(id)
                .disabled(self.disabled)
        });
        let slider = |slider: Slider| slider.build().disabled(self.disabled);
        let sliders = [
            note(theme, "Volume"),
            slider(Slider::new(VOLUME, self.volume, 0.0..=1.0)),
            note(theme, format!("{:.0}%", self.volume * 100.0)),
            note(theme, "Field of view, in steps of 5"),
            slider(Slider::new(FIELD_OF_VIEW, self.field_of_view, 60.0..=120.0).step(5.0)),
            note(theme, format!("{:.0}", self.field_of_view)),
        ];
        panel(theme, "Settings").children([
            checkbox("V-sync", self.vsync)
                .id(VSYNC)
                .disabled(self.disabled),
            checkbox("Subtitles", self.subtitles)
                .id(SUBTITLES)
                .disabled(self.disabled),
            row().gap(theme.spacing.xl).children(qualities),
            grid([UiLength::Auto, UiLength::Auto, UiLength::Px(40.0)])
                .gap(theme.spacing.lg)
                .line_gap(theme.spacing.md)
                .children(sliders),
            checkbox("Disable these settings", self.disabled).id(DISABLED),
        ])
    }
}

/// Every control off, on and disabled. Their ids let them show the pointer and
/// keyboard focus, and nothing changes them.
fn states(theme: &Theme) -> Element {
    let lines = [
        ("Off", 0.0, false, false),
        ("On", 0.5, true, false),
        ("Off, disabled", 0.0, false, true),
        ("On, disabled", 0.5, true, true),
    ];
    let cells = lines.into_iter().flat_map(|(name, value, on, disabled)| {
        let id = |control: &str| format!("controls-{control}-{name}");
        [
            note(theme, name),
            checkbox("Checkbox", on)
                .id(id("checkbox"))
                .disabled(disabled),
            radio_button("Radio button", on)
                .id(id("radio"))
                .disabled(disabled),
            Slider::new(id("slider"), value, 0.0..=1.0)
                .build()
                .width(UiLength::Px(160.0))
                .disabled(disabled),
        ]
    });
    panel(theme, "States").child(
        grid([UiLength::Auto; 4])
            .gap(theme.spacing.xl)
            .line_gap(theme.spacing.lg)
            .children(cells),
    )
}

impl Page for Controls {
    fn title(&self) -> &'static str {
        "Controls"
    }

    fn build(&self, view: PageView) -> Element {
        let theme = &self.theme();
        column()
            .width(UiLength::Px(view.size.width))
            .height(UiLength::Px(view.size.height))
            .padding(EdgeInsets::all(theme.spacing.xl))
            .gap(theme.spacing.lg)
            .align_items(AlignItems::Start)
            .children([
                self.settings(theme),
                states(theme),
                note(
                    theme,
                    "Tab moves focus, Space clicks, and Left and Right move a slider.",
                ),
            ])
    }

    fn update(&mut self, frame: &UiFrame) {
        for (id, _) in QUALITIES {
            if frame.clicked(id) {
                self.quality = id;
            }
        }
        self.vsync ^= frame.clicked(VSYNC);
        self.subtitles ^= frame.clicked(SUBTITLES);
        self.disabled ^= frame.clicked(DISABLED);
        if let Some(volume) = frame.slider(VOLUME) {
            self.volume = volume;
        }
        if let Some(field_of_view) = frame.slider(FIELD_OF_VIEW) {
            self.field_of_view = field_of_view;
        }
    }
}
