use std::cell::OnceCell;

use super::backend::text::{measure, standalone_fonts};
use super::geometry::UiSize;
use super::text::UiFont;

/// What the host gives the code that builds a HUD: the size text will have
/// where the HUD is painted.
#[derive(Default)]
pub struct UiContext {
    /// Loaded by the first measurement, unless the host gave the fonts it
    /// paints with.
    fonts: OnceCell<egui::text::Fonts>,
}

impl UiContext {
    /// A context that measures text with the fonts and pixel density of `ctx`,
    /// which must be in a pass.
    pub(crate) fn painted_by(ctx: &egui::Context) -> Self {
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
        let fonts = self.fonts.get_or_init(standalone_fonts);
        measure(fonts, font, font_size, text)
    }
}
