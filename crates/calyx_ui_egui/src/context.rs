use std::cell::OnceCell;
use std::rc::Rc;

use calyx_ui::{MeasuredLine, TextMeasurer, UiContext, UiFont, UiSize};

use crate::backend::text::{standalone_fonts, MeasuringFonts};
use crate::FontSet;

/// A context that measures text with the bundled fonts at the pixel density of
/// `ctx`, which must be in a pass.
pub fn ui_context_painted_by(ctx: &egui::Context) -> UiContext {
    ui_context_with_fonts(ctx, FontSet::Bundled)
}

/// [`ui_context_painted_by`] with the fonts of `set`, for a [`UiHost`](crate::UiHost) that paints
/// with them too.
pub fn ui_context_with_fonts(ctx: &egui::Context, set: FontSet) -> UiContext {
    let fonts = ctx.fonts(Clone::clone);
    UiContext::new(Rc::new(MeasuringFonts::new(fonts, set)))
}

/// A context that measures text for one pixel per point with the bundled fonts,
/// for a UI that no egui context paints, such as one in a test.
pub fn standalone_ui_context() -> UiContext {
    UiContext::new(Rc::new(StandaloneFonts::default()))
}

/// The bundled fonts, loaded by the first measurement.
#[derive(Default)]
struct StandaloneFonts(OnceCell<MeasuringFonts>);

impl StandaloneFonts {
    fn fonts(&self) -> &MeasuringFonts {
        self.0
            .get_or_init(|| MeasuringFonts::new(standalone_fonts(), FontSet::Bundled))
    }
}

impl TextMeasurer for StandaloneFonts {
    fn pixels_per_point(&self) -> f32 {
        self.fonts().pixels_per_point()
    }

    fn measure(&self, font: UiFont, font_size: f32, text: &str, max_width: Option<f32>) -> UiSize {
        self.fonts().measure(font, font_size, text, max_width)
    }

    fn line(&self, font: UiFont, font_size: f32, text: &str) -> Option<Box<dyn MeasuredLine>> {
        TextMeasurer::line(self.fonts(), font, font_size, text)
    }
}
