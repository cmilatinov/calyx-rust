//! Backend-neutral runtime UI and HUD composition APIs.
//!
//! The crate knows nothing of egui, wgpu, a window or the engine. A backend
//! paints its commands through [`UiBackend`] and measures its text through
//! [`TextMeasurer`]; `calyx_ui_egui` is the one there is.

pub mod backend;
pub mod button;
pub mod context;
pub mod cursor;
pub mod dialog;
pub mod drag_drop;
pub mod element;
pub mod events;
pub mod fitted_text;
pub mod gamepad;
pub mod geometry;
pub mod layout;
pub mod list;
pub mod list_row;
pub mod menu;
pub mod motion;
pub mod paint;
pub mod popover;
pub mod runtime;
pub mod scroll_area;
pub mod slider;
pub mod split;
pub mod style;
pub mod tabs;
pub mod text;
pub mod text_field;
pub mod text_measurer;
pub mod theme;
pub mod toggle;
pub mod transition;
pub mod widgets;

pub use backend::*;
pub use button::*;
pub use context::*;
pub use cursor::*;
pub use dialog::*;
pub use drag_drop::*;
pub use element::*;
pub use events::*;
pub use fitted_text::*;
pub use geometry::*;
pub use layout::*;
pub use list::*;
pub use list_row::*;
pub use menu::*;
pub use motion::*;
pub use paint::*;
pub use popover::*;
pub use runtime::*;
pub use scroll_area::*;
pub use slider::*;
pub use split::*;
pub use style::*;
pub use tabs::*;
pub use text::*;
pub use text_field::*;
pub use text_measurer::*;
pub use theme::*;
pub use toggle::*;
pub use transition::*;
pub use widgets::*;

#[cfg(test)]
mod tests;
