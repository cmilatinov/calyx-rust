//! The runtime UI and HUD composition APIs. The library is `calyx_ui`, and
//! `calyx_ui_egui` measures its text, paints it and reads its input with egui.
//! What needs a scene is in [`SceneHud`](crate::scene::SceneHud).

use crate::reflect::type_registry::TypeRegistry;

pub use calyx_ui::*;
pub use calyx_ui_egui::*;

/// The HUD's font files by [`UiFont`], in the order it declares them.
pub type HudFontFiles = [&'static [u8]; 4];

/// A project's own HUD fonts in a [`TypeRegistry`], where a reload of the project's assembly drops
/// them with its types.
pub trait HudFontRegistration {
    /// Draws the HUD with these TrueType or OpenType files instead of the bundled fonts. A
    /// project's `plugin_main` calls it. One file may stand for several fonts.
    fn register_hud_fonts(&mut self, files: HudFontFiles);

    /// The files registered last.
    fn hud_fonts(&self) -> Option<HudFontFiles>;
}

/// So that no other registration of a project is taken for its fonts.
struct HudFonts(HudFontFiles);

impl HudFontRegistration for TypeRegistry {
    fn register_hud_fonts(&mut self, files: HudFontFiles) {
        self.project_registrations.push(Box::new(HudFonts(files)));
    }

    fn hud_fonts(&self) -> Option<HudFontFiles> {
        let mut last_first = self.project_registrations.iter().rev();
        last_first.find_map(|registration| Some(registration.downcast_ref::<HudFonts>()?.0))
    }
}

#[cfg(test)]
mod tests;
