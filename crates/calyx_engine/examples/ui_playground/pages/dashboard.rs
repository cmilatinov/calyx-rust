//! The original page: a dashboard of buttons, progress bars and swatches placed by hand.

use calyx_engine::ui::{
    Border, CornerRadius, EdgeInsets, JustifyContent, PointerEvents, StylePatch, UiArena, UiColor,
    UiFrame, UiLength, UiNodeHandle, UiSize, Widget,
};

use super::{Page, PageView};
use crate::look::{button, text, Palette};

#[derive(Default)]
pub struct Dashboard {
    click_count: u32,
    armed: bool,
}

impl Page for Dashboard {
    fn title(&self) -> &'static str {
        "Dashboard"
    }

    fn build(&self, ui: &mut UiArena, view: PageView) -> UiNodeHandle {
        let palette = Palette::default();
        let margin = 28.0;
        let gap = 20.0;
        let content_width = (view.size.width - margin * 2.0).max(0.0);
        let left_width = 330.0;
        let right_width = (content_width - left_width - gap).max(420.0);
        let bottom_left_width = 520.0_f32.min(content_width * 0.52);
        let bottom_right_width = (content_width - bottom_left_width - gap).max(300.0);
        let middle_top = 182.0;
        let bottom_top = (view.size.height - 198.0 - margin).max(462.0);

        let title = TitlePanel {
            palette,
            size: UiSize::new(content_width, 132.0),
            margin: EdgeInsets {
                top: margin,
                right: 0.0,
                bottom: 0.0,
                left: margin,
            },
        }
        .build(ui);
        let controls = ControlsPanel {
            palette,
            click_count: self.click_count,
            armed: self.armed,
            size: UiSize::new(left_width, 250.0),
            margin: EdgeInsets {
                top: middle_top,
                right: 0.0,
                bottom: 0.0,
                left: margin,
            },
        }
        .build(ui);
        let meters = MeterPanel {
            palette,
            pulse: view.time.sin() * 0.5 + 0.5,
            size: UiSize::new(right_width, 250.0),
            margin: EdgeInsets {
                top: middle_top,
                right: 0.0,
                bottom: 0.0,
                left: margin + left_width + gap,
            },
        }
        .build(ui);
        let composition = CompositionPanel {
            palette,
            size: UiSize::new(bottom_left_width, 170.0),
            margin: EdgeInsets {
                top: bottom_top,
                right: 0.0,
                bottom: 0.0,
                left: margin,
            },
        }
        .build(ui);
        let tokens = TokensPanel {
            palette,
            size: UiSize::new(bottom_right_width, 170.0),
            margin: EdgeInsets {
                top: bottom_top,
                right: 0.0,
                bottom: 0.0,
                left: margin + bottom_left_width + gap,
            },
        }
        .build(ui);

        ui.stack()
            .id(ui, "dashboard")
            .width(ui, UiLength::Px(view.size.width))
            .height(ui, UiLength::Px(view.size.height))
            .pointer_events(ui, PointerEvents::None)
            .children(ui, [title, controls, meters, composition, tokens])
    }

    fn update(&mut self, frame: &UiFrame) {
        if frame.clicked("primary-button") {
            self.click_count = self.click_count.saturating_add(1);
        }
        if frame.clicked("toggle-button") {
            self.armed = !self.armed;
        }
    }
}

struct TitlePanel {
    palette: Palette,
    size: UiSize,
    margin: EdgeInsets,
}

impl Widget for TitlePanel {
    fn build(&self, ui: &mut UiArena) -> UiNodeHandle {
        let title = text(
            ui,
            "title",
            "Engine UI Playground",
            self.palette.title_text(),
        )
        .height(ui, UiLength::Px(36.0));
        let subtitle = text(
            ui,
            "subtitle",
            "A live dashboard built from text, containers, rows, columns, buttons, progress bars, custom paint, and style patches.",
            self.palette.label_text(),
        )
        .height(ui, UiLength::Px(20.0));
        let badge = pill(
            ui,
            "backend-pill",
            "egui backend",
            self.palette,
            self.palette.blue,
        );
        let status = pill(
            ui,
            "composition-pill",
            "Widget trait",
            self.palette,
            self.palette.green,
        );
        let row = ui
            .row()
            .id(ui, "title-badges")
            .gap(ui, 8.0)
            .height(ui, UiLength::Px(28.0))
            .pointer_events(ui, PointerEvents::None)
            .child(ui, badge)
            .child(ui, status);

        ui.column()
            .id(ui, "title-panel")
            .style(ui, self.palette.panel_style())
            .width(ui, UiLength::Px(self.size.width))
            .height(ui, UiLength::Px(self.size.height))
            .margin(ui, self.margin)
            .pointer_events(ui, PointerEvents::None)
            .child(ui, title)
            .child(ui, subtitle)
            .child(ui, row)
    }
}

struct ControlsPanel {
    palette: Palette,
    click_count: u32,
    armed: bool,
    size: UiSize,
    margin: EdgeInsets,
}

impl Widget for ControlsPanel {
    fn build(&self, ui: &mut UiArena) -> UiNodeHandle {
        let title = text(
            ui,
            "controls-title",
            "Interactive Controls",
            self.palette.body_text(),
        )
        .height(ui, UiLength::Px(22.0));
        let primary = button(
            ui,
            "primary-button",
            "Click me",
            self.palette,
            self.palette.blue,
        );
        let toggle_label = if self.armed { "Armed" } else { "Disarmed" };
        let toggle_color = if self.armed {
            self.palette.green
        } else {
            self.palette.red
        };
        let toggle = button(
            ui,
            "toggle-button",
            toggle_label,
            self.palette,
            toggle_color,
        );
        let count = text(
            ui,
            "click-count",
            format!("Clicks recorded: {}", self.click_count),
            self.palette.label_text(),
        )
        .height(ui, UiLength::Px(18.0));
        let hint = text(
            ui,
            "controls-hint",
            "Pointer events update per-frame responses.",
            self.palette.small_text(),
        )
        .height(ui, UiLength::Px(18.0));

        ui.column()
            .id(ui, "controls-panel")
            .style(ui, self.palette.panel_style())
            .width(ui, UiLength::Px(self.size.width))
            .height(ui, UiLength::Px(self.size.height))
            .margin(ui, self.margin)
            .child(ui, title)
            .child(ui, primary)
            .child(ui, toggle)
            .child(ui, count)
            .child(ui, hint)
    }
}

struct MeterPanel {
    palette: Palette,
    pulse: f32,
    size: UiSize,
    margin: EdgeInsets,
}

impl Widget for MeterPanel {
    fn build(&self, ui: &mut UiArena) -> UiNodeHandle {
        let title = text(
            ui,
            "meters-title",
            "Progress Bars",
            self.palette.body_text(),
        )
        .height(ui, UiLength::Px(22.0));
        let first = meter_row(
            ui,
            "meter-a",
            "Power",
            0.78,
            self.palette.green,
            self.palette,
        );
        let second = meter_row(
            ui,
            "meter-b",
            "Cooldown",
            self.pulse,
            self.palette.blue,
            self.palette,
        );
        let third = meter_row(
            ui,
            "meter-c",
            "Warning",
            0.32,
            self.palette.amber,
            self.palette,
        );
        let fourth = meter_row(
            ui,
            "meter-d",
            "Capacity",
            0.92,
            self.palette.green,
            self.palette,
        );

        ui.column()
            .id(ui, "meters-panel")
            .style(ui, self.palette.panel_style())
            .width(ui, UiLength::Px(self.size.width))
            .height(ui, UiLength::Px(self.size.height))
            .margin(ui, self.margin)
            .pointer_events(ui, PointerEvents::None)
            .children(ui, [title, first, second, third, fourth])
    }
}

struct CompositionPanel {
    palette: Palette,
    size: UiSize,
    margin: EdgeInsets,
}

impl Widget for CompositionPanel {
    fn build(&self, ui: &mut UiArena) -> UiNodeHandle {
        let title = text(
            ui,
            "composition-title",
            "Layout Composition",
            self.palette.body_text(),
        )
        .height(ui, UiLength::Px(22.0));
        let blue = swatch(ui, "swatch-blue", self.palette.blue);
        let green = swatch(ui, "swatch-green", self.palette.green);
        let amber = swatch(ui, "swatch-amber", self.palette.amber);
        let red = swatch(ui, "swatch-red", self.palette.red);
        let row = ui
            .row()
            .id(ui, "composition-row")
            .gap(ui, 8.0)
            .height(ui, UiLength::Px(46.0))
            .pointer_events(ui, PointerEvents::None)
            .children(ui, [blue, green, amber, red]);
        let copy = text(
            ui,
            "composition-copy",
            "Rows, columns, stack positioning, spacing, borders, and radius.",
            self.palette.label_text(),
        )
        .height(ui, UiLength::Px(18.0));

        ui.column()
            .id(ui, "composition-panel")
            .style(ui, self.palette.panel_style())
            .width(ui, UiLength::Px(self.size.width))
            .height(ui, UiLength::Px(self.size.height))
            .margin(ui, self.margin)
            .pointer_events(ui, PointerEvents::None)
            .child(ui, title)
            .child(ui, row)
            .child(ui, copy)
    }
}

struct TokensPanel {
    palette: Palette,
    size: UiSize,
    margin: EdgeInsets,
}

impl Widget for TokensPanel {
    fn build(&self, ui: &mut UiArena) -> UiNodeHandle {
        let title = text(ui, "tokens-title", "Style Hooks", self.palette.body_text())
            .height(ui, UiLength::Px(22.0));
        let patches = text(
            ui,
            "tokens-patches",
            "StylePatch controls colors, spacing, fonts, hover, and pressed states.",
            self.palette.label_text(),
        )
        .width(ui, UiLength::Fill)
        .height(ui, UiLength::Px(20.0));
        let hover = button(
            ui,
            "style-demo-button",
            "Hover state",
            self.palette,
            self.palette.amber,
        );

        ui.column()
            .id(ui, "tokens-panel")
            .style(
                ui,
                self.palette
                    .panel_style()
                    .background(self.palette.panel_alt),
            )
            .width(ui, UiLength::Px(self.size.width))
            .height(ui, UiLength::Px(self.size.height))
            .margin(ui, self.margin)
            .child(ui, title)
            .child(ui, patches)
            .child(ui, hover)
    }
}

fn meter_row(
    ui: &mut UiArena,
    id: &'static str,
    label: &'static str,
    value: f32,
    fill: UiColor,
    palette: Palette,
) -> UiNodeHandle {
    let label =
        text(ui, format!("{id}-label"), label, palette.label_text()).height(ui, UiLength::Px(16.0));
    let value_label = text(
        ui,
        format!("{id}-value"),
        format!("{:03}%", (value.clamp(0.0, 1.0) * 100.0) as u32),
        palette.label_text(),
    )
    .width(ui, UiLength::Px(46.0))
    .height(ui, UiLength::Px(16.0));
    let header = ui
        .row()
        .id(ui, format!("{id}-header"))
        .justify_content(ui, JustifyContent::SpaceBetween)
        .height(ui, UiLength::Px(18.0))
        .pointer_events(ui, PointerEvents::None)
        .child(ui, label)
        .child(ui, value_label);
    let meter = ui
        .progress_bar(value, fill)
        .id(ui, format!("{id}-bar"))
        .background(ui, palette.empty_bar)
        .border(ui, Border::solid(palette.line, 1.0))
        .radius(ui, CornerRadius::all(3.0))
        .height(ui, UiLength::Px(14.0))
        .width(ui, UiLength::Fill)
        .pointer_events(ui, PointerEvents::None);

    ui.column()
        .id(ui, id)
        .gap(ui, 4.0)
        .height(ui, UiLength::Px(38.0))
        .pointer_events(ui, PointerEvents::None)
        .child(ui, header)
        .child(ui, meter)
}

fn pill(
    ui: &mut UiArena,
    id: &'static str,
    value: &'static str,
    palette: Palette,
    accent: UiColor,
) -> UiNodeHandle {
    let label = text(ui, format!("{id}-text"), value, palette.label_text());
    ui.container()
        .id(ui, id)
        .style(
            ui,
            StylePatch::default()
                .background(UiColor::rgba(accent.r, accent.g, accent.b, 48))
                .border(Border::solid(accent, 1.0))
                .radius(CornerRadius::all(12.0))
                .padding(EdgeInsets::symmetric(10.0, 3.0))
                .pointer_events(PointerEvents::None),
        )
        .width(ui, UiLength::Px(116.0))
        .height(ui, UiLength::Px(24.0))
        .child(ui, label)
}

fn swatch(ui: &mut UiArena, id: &'static str, color: UiColor) -> UiNodeHandle {
    ui.container()
        .id(ui, id)
        .background(ui, color)
        .border(ui, Border::solid(UiColor::rgba(255, 255, 255, 92), 1.0))
        .radius(ui, CornerRadius::all(4.0))
        .width(ui, UiLength::Px(42.0))
        .height(ui, UiLength::Px(42.0))
        .pointer_events(ui, PointerEvents::None)
}
