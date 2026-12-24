use super::geometry::UiSize;
use super::text::UiFont;

/// Measures text for the layout. The backend that paints a text implements it
/// with the fonts it paints with, so that a text is as large as it was measured.
///
/// Sizes and positions are in points of the view.
pub trait TextMeasurer {
    /// The size `text` takes at `font_size`, with the lines longer than
    /// `max_width` wrapped when there is one. The width of wrapped text is in
    /// whole points, and text wrapped at that width has the same lines. A font
    /// size that paints nothing has no size.
    fn measure(&self, font: UiFont, font_size: f32, text: &str, max_width: Option<f32>) -> UiSize;

    /// `text` as a text field paints it at `font_size`, on one line. `None` for
    /// a font size that paints nothing.
    fn line(&self, font: UiFont, font_size: f32, text: &str) -> Option<Box<dyn MeasuredLine>>;

    /// How many pixels of the display a point of the view has.
    fn pixels_per_point(&self) -> f32;
}

/// A text field's text laid out on one line, with positions from its left end.
pub trait MeasuredLine {
    /// Where the character at `index` starts, or the text ends.
    fn position(&self, index: usize) -> f32;

    /// The place between two characters, counted in characters, closest to `x`.
    fn index_at(&self, x: f32) -> usize;

    /// How wide the text is.
    fn width(&self) -> f32;

    /// How wide the caret is.
    fn caret_width(&self) -> f32;
}

impl dyn MeasuredLine {
    /// The scroll closest to `scroll` that shows the caret at `caret` in a
    /// field `width` wide and leaves no room free after the text.
    pub(super) fn scroll_to(&self, caret: usize, scroll: f32, width: f32) -> f32 {
        let caret_x = self.position(caret);
        let longest = (self.width() + self.caret_width() - width).max(0.0);
        scroll
            .max(caret_x + self.caret_width() - width)
            .min(caret_x)
            .clamp(0.0, longest)
    }
}
