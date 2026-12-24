use std::cell::OnceCell;

use super::backend::text::{measure, measure_plain, standalone_fonts, TextLine};
use super::geometry::UiSize;
use super::style::UiColor;
use super::text::UiFont;

/// What the host gives the code that builds and lays out a HUD: the size text
/// will have where the HUD is painted.
#[derive(Default)]
pub struct UiContext {
    /// Loaded by the first measurement, unless the host gave the fonts it
    /// paints with.
    fonts: OnceCell<egui::text::Fonts>,
}

impl UiContext {
    /// A context that measures text with the fonts and pixel density of `ctx`,
    /// which must be in a pass.
    pub fn painted_by(ctx: &egui::Context) -> Self {
        Self {
            fonts: ctx.fonts(Clone::clone).into(),
        }
    }

    /// The size of `text` on one line at `font_size`, as a [`TextLabel`](super::TextLabel)
    /// at scale 1 paints it. A label whose `max_width` is this width shows all its text.
    ///
    /// Glyphs sit on whole pixels, so the size depends on the display's pixel density. The
    /// context `ComponentHud::build_hud` gets measures for the display the HUD is painted on;
    /// `UiContext::default()` measures for one pixel per point.
    pub fn measure_text(&self, font: UiFont, font_size: f32, text: &str) -> UiSize {
        measure(self.fonts(), font, font_size, text)
    }

    /// `text` as a text field paints it, to find characters in it. `None` for
    /// a font size that paints nothing.
    pub(super) fn text_line(&self, font: UiFont, font_size: f32, text: &str) -> Option<TextLine> {
        TextLine::new(self.fonts(), font, font_size, UiColor::WHITE, text)
    }

    /// The size of `text` at `font_size`, as a
    /// [`PaintCommand::Text`](super::PaintCommand::Text) paints it.
    pub(super) fn measure_plain_text(&self, font_size: f32, text: &str) -> UiSize {
        measure_plain(self.fonts(), font_size, text)
    }

    fn fonts(&self) -> &egui::text::Fonts {
        self.fonts.get_or_init(standalone_fonts)
    }
}
