//! Fonts of a project instead of the bundled ones. They belong to the process, so this is a test
//! binary with one test.
use calyx_ui_egui::{install_fonts, set_hud_fonts};

const ITALIC: &[u8] = include_bytes!("../src/fonts/Barlow-BoldItalic.ttf");

/// How wide a word is in each HUD font, once the fonts are installed.
fn widths(ctx: &egui::Context) -> Vec<f32> {
    let _ = ctx.run(Default::default(), install_fonts);
    let mut widths = vec![];
    let _ = ctx.run(Default::default(), |ctx| {
        widths = ["regular", "medium", "bold", "bold-italic"]
            .map(|face| {
                let family = egui::FontFamily::Name(format!("calyx-hud-{face}").into());
                let id = egui::FontId::new(40.0, family);
                let white = egui::Color32::WHITE;
                ctx.fonts(|fonts| fonts.layout_no_wrap("Riftrunner".into(), id, white))
                    .size()
                    .x
            })
            .into();
    });
    widths
}

#[test]
fn a_projects_fonts_replace_the_bundled_ones_until_it_drops_them() {
    let ctx = egui::Context::default();
    let bundled = widths(&ctx);
    assert_ne!(bundled[0], bundled[3]);
    set_hud_fonts(Some([ITALIC; 4]));
    assert_eq!(widths(&ctx), [bundled[3]; 4]);
    set_hud_fonts(None);
    assert_eq!(widths(&ctx), bundled);
}
