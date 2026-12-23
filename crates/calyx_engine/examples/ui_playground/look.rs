//! The colors, text styles and controls the pages share.

use calyx_engine::ui::{
    Border, CornerRadius, EdgeInsets, PointerEvents, StylePatch, UiArena, UiColor, UiLength,
    UiNodeHandle,
};

#[derive(Clone, Copy)]
pub struct Palette {
    pub panel: UiColor,
    pub panel_alt: UiColor,
    pub line: UiColor,
    pub text: UiColor,
    pub muted: UiColor,
    pub blue: UiColor,
    pub green: UiColor,
    pub amber: UiColor,
    pub red: UiColor,
    pub empty_bar: UiColor,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            panel: UiColor::rgba(18, 22, 27, 232),
            panel_alt: UiColor::rgba(25, 29, 35, 238),
            line: UiColor::rgba(92, 108, 122, 190),
            text: UiColor::rgba(238, 242, 246, 255),
            muted: UiColor::rgba(155, 166, 176, 230),
            blue: UiColor::rgba(94, 166, 255, 245),
            green: UiColor::rgba(84, 214, 142, 245),
            amber: UiColor::rgba(238, 190, 92, 245),
            red: UiColor::rgba(239, 95, 95, 245),
            empty_bar: UiColor::rgba(38, 43, 49, 245),
        }
    }
}

impl Palette {
    pub fn panel_style(self) -> StylePatch {
        StylePatch::default()
            .background(self.panel)
            .border(Border::solid(self.line, 1.0))
            .radius(CornerRadius::all(7.0))
            .padding(EdgeInsets::all(18.0))
            .gap(12.0)
            .clip(true)
    }

    pub fn title_text(self) -> StylePatch {
        StylePatch::default()
            .text_color(self.text)
            .font_size(26.0)
            .pointer_events(PointerEvents::None)
    }

    pub fn label_text(self) -> StylePatch {
        StylePatch::default()
            .text_color(self.muted)
            .font_size(12.0)
            .pointer_events(PointerEvents::None)
    }

    pub fn body_text(self) -> StylePatch {
        StylePatch::default()
            .text_color(self.text)
            .font_size(14.0)
            .pointer_events(PointerEvents::None)
    }

    pub fn small_text(self) -> StylePatch {
        StylePatch::default()
            .text_color(self.muted)
            .font_size(11.0)
            .pointer_events(PointerEvents::None)
    }
}

pub fn text(
    ui: &mut UiArena,
    id: impl Into<String>,
    value: impl Into<String>,
    style: StylePatch,
) -> UiNodeHandle {
    ui.text(value)
        .id(ui, id.into())
        .style(ui, style)
        .pointer_events(ui, PointerEvents::None)
}

pub fn button(
    ui: &mut UiArena,
    id: impl Into<String>,
    label: impl Into<String>,
    palette: Palette,
    accent: UiColor,
) -> UiNodeHandle {
    ui.button(label)
        .id(ui, id.into())
        .style(
            ui,
            StylePatch::default()
                .background(UiColor::rgba(accent.r, accent.g, accent.b, 42))
                .border(Border::solid(accent, 1.0))
                .radius(CornerRadius::all(5.0))
                .padding(EdgeInsets::symmetric(12.0, 7.0))
                .text_color(palette.text)
                .font_size(14.0),
        )
        .hover_style(
            ui,
            StylePatch::default().background(UiColor::rgba(accent.r, accent.g, accent.b, 92)),
        )
        .pressed_style(
            ui,
            StylePatch::default().background(UiColor::rgba(accent.r, accent.g, accent.b, 145)),
        )
        .height(ui, UiLength::Px(36.0))
        .width(ui, UiLength::Px(180.0))
}
