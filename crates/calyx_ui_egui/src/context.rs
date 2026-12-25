use std::cell::OnceCell;
use std::rc::Rc;

use calyx_ui::{MeasuredLine, TextMeasurer, UiContext, UiFont, UiSize};

use crate::backend::text::{standalone_fonts, MeasuringFonts};

/// A context that measures text with the fonts and pixel density of `ctx`,
/// which must be in a pass.
pub fn ui_context_painted_by(ctx: &egui::Context) -> UiContext {
    UiContext::new(Rc::new(MeasuringFonts::new(ctx.fonts(Clone::clone))))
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
            .get_or_init(|| MeasuringFonts::new(standalone_fonts()))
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
