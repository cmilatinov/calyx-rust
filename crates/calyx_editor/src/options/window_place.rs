//! The place and size of the editor's window, kept from one time to the next.

use eframe::egui;

use super::OptionsFile;

/// The name of the option, and of eframe's own entry for the window in its storage.
const WINDOW_OPTION: &str = "window";

/// Keeps the place and size of the window as the editor whose window was moved or resized
/// last left them.
///
/// eframe reads them from its storage when the editor starts, and puts them on the screens
/// that are there. It writes its whole storage from memory, so an editor with an older place
/// would put that back. The options file has the newest place, and each save gives it to eframe.
#[derive(Default)]
pub(crate) struct WindowPlace {
    /// What eframe had for the window when this editor started.
    stored: Option<String>,
    /// Where the window opened.
    opened: Option<Place>,
    /// Whether the window was moved or resized since it opened.
    moved: bool,
    minimized: bool,
}

/// Where a window is, in points.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    outer: Option<egui::Rect>,
    inner: Option<egui::Rect>,
    maximized: Option<bool>,
    fullscreen: Option<bool>,
}

impl WindowPlace {
    pub(crate) fn new(storage: Option<&dyn eframe::Storage>) -> Self {
        Self {
            stored: storage.and_then(|storage| storage.get_string(WINDOW_OPTION)),
            ..Self::default()
        }
    }

    /// Notes whether the window was moved. Call this in each frame.
    pub(crate) fn follow(&mut self, ctx: &egui::Context) {
        let (place, minimized) = ctx.input(|input| {
            let window = input.viewport();
            let place = Place {
                outer: window.outer_rect,
                inner: window.inner_rect,
                maximized: window.maximized,
                fullscreen: window.fullscreen,
            };
            (place, window.minimized == Some(true))
        });
        self.minimized = minimized;
        if !minimized {
            self.moved |= *self.opened.get_or_insert(place) != place;
        }
    }

    /// Writes the place into `options` if the window was moved, and gives eframe's `storage`
    /// the one that the options have then. eframe has just put this window's place there.
    pub(crate) fn store(&self, options: &mut OptionsFile, storage: &mut dyn eframe::Storage) {
        // A minimized window has no size, and its place is on no screen.
        if self.moved && !self.minimized {
            if let Some(place) = storage.get_string(WINDOW_OPTION) {
                options.store(WINDOW_OPTION, &place);
            }
        }
        let place = options.current(WINDOW_OPTION).or(self.stored.clone());
        // eframe opens a window of the default size for an empty place.
        let place = place.or_else(|| self.minimized.then(String::new));
        if let Some(place) = place {
            storage.set_string(WINDOW_OPTION, place);
        }
    }
}
