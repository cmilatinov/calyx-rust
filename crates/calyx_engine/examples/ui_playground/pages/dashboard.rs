//! The original page: a dashboard of buttons, progress bars and swatches placed by hand.

use calyx_engine::ui::{
    column, container, progress_bar, row, stack, Border, CornerRadius, EdgeInsets, Element,
    JustifyContent, PointerEvents, StylePatch, UiColor, UiFrame, UiLength, UiSize,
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

    fn build(&self, view: PageView) -> Element {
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
        .build();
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
        .build();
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
        .build();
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
        .build();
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
        .build();

        stack()
            .id("dashboard")
            .width(UiLength::Px(view.size.width))
            .height(UiLength::Px(view.size.height))
            .pointer_events(PointerEvents::None)
            .children([title, controls, meters, composition, tokens])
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

impl TitlePanel {
    fn build(self) -> Element {
        let title = text("title", "Engine UI Playground", self.palette.title_text())
            .height(UiLength::Px(36.0));
        let subtitle = text(
            "subtitle",
            "A live dashboard built from text, containers, rows, columns, buttons, progress bars, custom paint, and style patches.",
            self.palette.label_text(),
        )
        .height(UiLength::Px(20.0));
        let badge = pill(
            "backend-pill",
            "egui backend",
            self.palette,
            self.palette.blue,
        );
        let status = pill(
            "composition-pill",
            "Element values",
            self.palette,
            self.palette.green,
        );
        let row = row()
            .id("title-badges")
            .gap(8.0)
            .height(UiLength::Px(28.0))
            .pointer_events(PointerEvents::None)
            .child(badge)
            .child(status);

        column()
            .id("title-panel")
            .tab_stop(false)
            .style(self.palette.panel_style())
            .width(UiLength::Px(self.size.width))
            .height(UiLength::Px(self.size.height))
            .margin(self.margin)
            .pointer_events(PointerEvents::None)
            .child(title)
            .child(subtitle)
            .child(row)
    }
}

struct ControlsPanel {
    palette: Palette,
    click_count: u32,
    armed: bool,
    size: UiSize,
    margin: EdgeInsets,
}

impl ControlsPanel {
    fn build(self) -> Element {
        let title = text(
            "controls-title",
            "Interactive Controls",
            self.palette.body_text(),
        )
        .height(UiLength::Px(22.0));
        let primary = button(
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
        let toggle = button("toggle-button", toggle_label, self.palette, toggle_color);
        let count = text(
            "click-count",
            format!("Clicks recorded: {}", self.click_count),
            self.palette.label_text(),
        )
        .height(UiLength::Px(18.0));
        let hint = text(
            "controls-hint",
            "Pointer events update per-frame responses.",
            self.palette.small_text(),
        )
        .height(UiLength::Px(18.0));

        column()
            .id("controls-panel")
            .tab_stop(false)
            .style(self.palette.panel_style())
            .width(UiLength::Px(self.size.width))
            .height(UiLength::Px(self.size.height))
            .margin(self.margin)
            .child(title)
            .child(primary)
            .child(toggle)
            .child(count)
            .child(hint)
    }
}

struct MeterPanel {
    palette: Palette,
    pulse: f32,
    size: UiSize,
    margin: EdgeInsets,
}

impl MeterPanel {
    fn build(self) -> Element {
        let title = text("meters-title", "Progress Bars", self.palette.body_text())
            .height(UiLength::Px(22.0));
        let first = meter_row("meter-a", "Power", 0.78, self.palette.green, self.palette);
        let second = meter_row(
            "meter-b",
            "Cooldown",
            self.pulse,
            self.palette.blue,
            self.palette,
        );
        let third = meter_row("meter-c", "Warning", 0.32, self.palette.amber, self.palette);
        let fourth = meter_row(
            "meter-d",
            "Capacity",
            0.92,
            self.palette.green,
            self.palette,
        );

        column()
            .id("meters-panel")
            .tab_stop(false)
            .style(self.palette.panel_style())
            .width(UiLength::Px(self.size.width))
            .height(UiLength::Px(self.size.height))
            .margin(self.margin)
            .pointer_events(PointerEvents::None)
            .children([title, first, second, third, fourth])
    }
}

struct CompositionPanel {
    palette: Palette,
    size: UiSize,
    margin: EdgeInsets,
}

impl CompositionPanel {
    fn build(self) -> Element {
        let title = text(
            "composition-title",
            "Layout Composition",
            self.palette.body_text(),
        )
        .height(UiLength::Px(22.0));
        let blue = swatch("swatch-blue", self.palette.blue);
        let green = swatch("swatch-green", self.palette.green);
        let amber = swatch("swatch-amber", self.palette.amber);
        let red = swatch("swatch-red", self.palette.red);
        let row = row()
            .id("composition-row")
            .gap(8.0)
            .height(UiLength::Px(46.0))
            .pointer_events(PointerEvents::None)
            .children([blue, green, amber, red]);
        let copy = text(
            "composition-copy",
            "Rows, columns, stack positioning, spacing, borders, and radius.",
            self.palette.label_text(),
        )
        .height(UiLength::Px(18.0));

        column()
            .id("composition-panel")
            .tab_stop(false)
            .style(self.palette.panel_style())
            .width(UiLength::Px(self.size.width))
            .height(UiLength::Px(self.size.height))
            .margin(self.margin)
            .pointer_events(PointerEvents::None)
            .child(title)
            .child(row)
            .child(copy)
    }
}

struct TokensPanel {
    palette: Palette,
    size: UiSize,
    margin: EdgeInsets,
}

impl TokensPanel {
    fn build(self) -> Element {
        let title = text("tokens-title", "Style Hooks", self.palette.body_text())
            .height(UiLength::Px(22.0));
        let patches = text(
            "tokens-patches",
            "StylePatch controls colors, spacing, fonts, hover, and pressed states.",
            self.palette.label_text(),
        )
        .width(UiLength::Fill)
        .height(UiLength::Px(20.0));
        let hover = button(
            "style-demo-button",
            "Hover state",
            self.palette,
            self.palette.amber,
        );

        column()
            .id("tokens-panel")
            .tab_stop(false)
            .style(
                self.palette
                    .panel_style()
                    .background(self.palette.panel_alt),
            )
            .width(UiLength::Px(self.size.width))
            .height(UiLength::Px(self.size.height))
            .margin(self.margin)
            .child(title)
            .child(patches)
            .child(hover)
    }
}

fn meter_row(
    id: &'static str,
    label: &'static str,
    value: f32,
    fill: UiColor,
    palette: Palette,
) -> Element {
    let label = text(format!("{id}-label"), label, palette.label_text()).height(UiLength::Px(16.0));
    let value_label = text(
        format!("{id}-value"),
        format!("{:03}%", (value.clamp(0.0, 1.0) * 100.0) as u32),
        palette.label_text(),
    )
    .width(UiLength::Px(46.0))
    .height(UiLength::Px(16.0));
    let header = row()
        .id(format!("{id}-header"))
        .justify_content(JustifyContent::SpaceBetween)
        .width(UiLength::Fill)
        .height(UiLength::Px(18.0))
        .pointer_events(PointerEvents::None)
        .child(label)
        .child(value_label);
    let meter = progress_bar(value, fill)
        .id(format!("{id}-bar"))
        .background(palette.empty_bar)
        .border(Border::solid(palette.line, 1.0))
        .radius(CornerRadius::all(3.0))
        .height(UiLength::Px(14.0))
        .width(UiLength::Fill)
        .pointer_events(PointerEvents::None);

    column()
        .id(id)
        .gap(4.0)
        .width(UiLength::Fill)
        .height(UiLength::Px(38.0))
        .pointer_events(PointerEvents::None)
        .child(header)
        .child(meter)
}

fn pill(id: &'static str, value: &'static str, palette: Palette, accent: UiColor) -> Element {
    let label = text(format!("{id}-text"), value, palette.label_text());
    container()
        .id(id)
        .style(
            StylePatch::default()
                .background(UiColor::rgba(accent.r, accent.g, accent.b, 48))
                .border(Border::solid(accent, 1.0))
                .radius(CornerRadius::all(12.0))
                .padding(EdgeInsets::symmetric(10.0, 3.0))
                .pointer_events(PointerEvents::None),
        )
        .width(UiLength::Px(116.0))
        .height(UiLength::Px(24.0))
        .child(label)
}

fn swatch(id: &'static str, color: UiColor) -> Element {
    container()
        .id(id)
        .background(color)
        .border(Border::solid(UiColor::rgba(255, 255, 255, 92), 1.0))
        .radius(CornerRadius::all(4.0))
        .width(UiLength::Px(42.0))
        .height(UiLength::Px(42.0))
        .pointer_events(PointerEvents::None)
}
