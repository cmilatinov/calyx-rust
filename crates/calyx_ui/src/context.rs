use std::rc::Rc;
use std::sync::Arc;

use super::color_picker::{ColorEdit, Hsv};
use super::geometry::UiSize;
use super::list::{ListView, ListViews};
use super::style::UiColor;
use super::text::UiFont;
use super::text_measurer::{MeasuredLine, TextMeasurer};
use super::theme::Theme;
use super::widgets::ElementId;

/// What the code that builds and lays out a HUD needs of its host: the HUD's
/// theme and scale, and the size text will have where the HUD is painted.
pub struct UiContext {
    measurer: Rc<dyn TextMeasurer>,
    theme: Theme,
    scale: f32,
    /// What the lists of the last frame show.
    lists: Arc<ListViews>,
    memory: Arc<WidgetMemory>,
}

/// What the runtime keeps for the code that builds the widgets of the next UI.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct WidgetMemory {
    /// The color last picked, as its picker shows it.
    pub(super) color: Option<ColorEdit>,
    /// The open option list with a search field, and what the player typed there.
    pub(super) search: Option<(ElementId, String)>,
}

impl WidgetMemory {
    /// What the player typed in the search field of the option list `id`.
    pub(super) fn query(&self, id: &ElementId) -> &str {
        let search = self.search.as_ref().filter(|(list, _)| list == id);
        search.map_or("", |(_, query)| query)
    }

    /// `color` as the picker `id` shows it.
    pub(super) fn color_edit(&self, id: &ElementId, color: UiColor) -> ColorEdit {
        let kept = self.color.as_ref().filter(|edit| edit.picker == *id);
        let same = kept.filter(|edit| edit.color == color);
        same.cloned().unwrap_or_else(|| ColorEdit {
            picker: id.clone(),
            // The game may not have stored the last change yet.
            hsv: Hsv::of(color, kept.map(|edit| edit.hsv)),
            color,
        })
    }
}

impl UiContext {
    /// A context that measures text with `measurer`, in the default theme. The
    /// backend that paints the UI makes it.
    pub fn new(measurer: Rc<dyn TextMeasurer>) -> Self {
        Self {
            measurer,
            theme: Theme::default(),
            scale: 1.0,
            lists: Arc::default(),
            memory: Arc::default(),
        }
    }

    /// The context of a HUD with `theme` in a view of size `view`. The engine
    /// makes it for each HUD component. A host that builds a HUD by itself
    /// calls this with the theme it gives [`UiRuntime::frame`](super::UiRuntime::frame).
    pub fn with_theme(&self, theme: &Theme, view: UiSize) -> Self {
        Self {
            measurer: self.measurer.clone(),
            theme: *theme,
            scale: theme.scale_in(view),
            lists: self.lists.clone(),
            memory: self.memory.clone(),
        }
    }

    /// The same context for a UI whose lists show `lists` and whose runtime keeps
    /// `memory`.
    pub(super) fn with_kept(&self, lists: Arc<ListViews>, memory: Arc<WidgetMemory>) -> Self {
        Self {
            measurer: self.measurer.clone(),
            theme: self.theme,
            scale: self.scale,
            lists,
            memory,
        }
    }

    /// What the list `id` shows, unless it was not in the last frame.
    pub(super) fn list_view(&self, id: &ElementId) -> Option<&ListView> {
        self.lists.get(id)
    }

    pub(super) fn memory(&self) -> &WidgetMemory {
        &self.memory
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
    /// context `ComponentHud::build_hud` gets measures for the display the HUD is painted on.
    pub fn measure_text(&self, font: UiFont, font_size: f32, text: &str) -> UiSize {
        self.measure(font, font_size, text, None)
    }

    /// `text` as a text field paints it at `font_size` points of the view, to
    /// find characters in it. `None` for a font size that paints nothing.
    pub(super) fn text_line(
        &self,
        font: UiFont,
        font_size: f32,
        text: &str,
    ) -> Option<Box<dyn MeasuredLine>> {
        self.measurer.line(font, font_size, text)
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
        let painted = self
            .measurer
            .measure(font, size * self.scale, text, max_width);
        UiSize::new(painted.width / self.scale, painted.height / self.scale)
    }

    /// How many pixels of the display one point of the view has. Custom painting rounds
    /// to it what has to lie on whole pixels, such as a picture that must stay sharp.
    pub fn pixels_per_point(&self) -> f32 {
        self.measurer.pixels_per_point()
    }

    /// `length`, which is in units of the HUD, in points of the view and rounded
    /// to whole pixels of the display, at least one.
    pub(super) fn whole_pixels(&self, length: f32) -> f32 {
        let density = self.measurer.pixels_per_point();
        (length * self.scale * density).round().max(1.0) / density
    }
}
