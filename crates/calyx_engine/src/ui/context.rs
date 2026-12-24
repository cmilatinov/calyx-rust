use std::cell::OnceCell;
use std::rc::Rc;

use super::backend::text::{measure, standalone_fonts, MeasuringFonts, TextLine};
use super::geometry::UiSize;
use super::text::UiFont;
use super::theme::Theme;

/// What the code that builds and lays out a HUD needs of its host: the HUD's
/// theme and scale, and the size text will have where the HUD is painted.
pub struct UiContext {
    /// Loaded by the first measurement, unless the host gave the fonts it
    /// paints with.
    fonts: Rc<OnceCell<MeasuringFonts>>,
    theme: Theme,
    scale: f32,
}

impl Default for UiContext {
    /// Measures text for one pixel per point, in the default theme.
    fn default() -> Self {
        Self::with_fonts(OnceCell::new())
    }
}

impl UiContext {
    /// A context that measures text with the fonts and pixel density of `ctx`,
    /// which must be in a pass.
    pub fn painted_by(ctx: &egui::Context) -> Self {
        Self::with_fonts(MeasuringFonts::new(ctx.fonts(Clone::clone)).into())
    }

    fn with_fonts(fonts: OnceCell<MeasuringFonts>) -> Self {
        Self {
            fonts: Rc::new(fonts),
            theme: Theme::default(),
            scale: 1.0,
        }
    }

    /// The context of a HUD with `theme` in a view of size `view`. The engine
    /// makes it for each HUD component. A host that builds a HUD by itself
    /// calls this with the theme it gives [`UiRuntime::frame`](super::UiRuntime::frame).
    pub fn with_theme(&self, theme: &Theme, view: UiSize) -> Self {
        Self {
            fonts: self.fonts.clone(),
            theme: *theme,
            scale: theme.scale_in(view),
        }
    }

    /// The theme of the HUD being built.
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// How many points one unit of the HUD takes in the view. Everything a HUD
    /// is built from is in units: its viewport, sizes, font sizes and the
    /// positions custom painting gets.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// The size of `text` at `font_size` without wrapping, as a [`PaintText`](super::PaintText)
    /// at scale 1 paints it. One whose `max_width` is this width shows all its text.
    ///
    /// Glyphs sit on whole pixels, so the size depends on the display's pixel density. The
    /// context `ComponentHud::build_hud` gets measures for the display the HUD is painted on;
    /// `UiContext::default()` measures for one pixel per point.
    pub fn measure_text(&self, font: UiFont, font_size: f32, text: &str) -> UiSize {
        self.measure(font, font_size, text, None)
    }

    /// `text` as a text field paints it at `font_size` points of the view, to
    /// find characters in it. `None` for a font size that paints nothing.
    pub(super) fn text_line(&self, font: UiFont, font_size: f32, text: &str) -> Option<TextLine> {
        self.fonts().line(font, font_size, text)
    }

    /// The size of `text` when lines longer than `max_width` wrap. Its width is in whole points
    /// of the view, and text wrapped at that width has the same lines.
    pub fn measure_wrapped_text(
        &self,
        font: UiFont,
        font_size: f32,
        text: &str,
        max_width: f32,
    ) -> UiSize {
        self.measure(font, font_size, text, Some(max_width))
    }

    /// Measures the text at the size it is painted at in the view.
    fn measure(&self, font: UiFont, size: f32, text: &str, max_width: Option<f32>) -> UiSize {
        let max_width = max_width.map(|width| width * self.scale);
        let painted = measure(self.fonts(), font, size * self.scale, text, max_width);
        UiSize::new(painted.width / self.scale, painted.height / self.scale)
    }

    /// `length`, which is in units of the HUD, in points of the view and rounded
    /// to whole pixels of the display, at least one.
    pub(super) fn whole_pixels(&self, length: f32) -> f32 {
        let density = self.fonts().pixels_per_point();
        (length * self.scale * density).round().max(1.0) / density
    }

    fn fonts(&self) -> &MeasuringFonts {
        self.fonts
            .get_or_init(|| MeasuringFonts::new(standalone_fonts()))
    }
}
