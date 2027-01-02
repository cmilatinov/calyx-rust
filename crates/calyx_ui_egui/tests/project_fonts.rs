//! Fonts of a project in place of the bundled ones. They belong to the process, so this is a test
//! binary with one test.
use calyx_ui::{text, TextOutline, Theme, UiColor, UiFont, UiInput, UiPoint, UiRect, UiSize};
use calyx_ui_egui::{set_hud_fonts, ui_context_with_fonts, FontSet, UiHost, UiImage};

const ITALIC: &[u8] = include_bytes!("../src/fonts/Barlow-BoldItalic.ttf");
const WORD: &str = "Riftrunner";
const SIZE: f32 = 40.0;

/// How wide [`WORD`] is in each font of `set`, and the texture of its outlined picture.
fn paint(ctx: &egui::Context, set: FontSet) -> ([f32; 4], egui::TextureId) {
    let mut widths = [0.0; 4];
    let mut host = UiHost::with_fonts(set);
    let mut frame = || {
        ctx.run(Default::default(), |ctx| {
            let ui = ui_context_with_fonts(ctx, set);
            widths = [
                UiFont::Regular,
                UiFont::Medium,
                UiFont::Bold,
                UiFont::BoldItalic,
            ]
            .map(|font| ui.measure_text(font, SIZE, WORD).width);
            let word = text(WORD)
                .font(UiFont::Regular)
                .font_size(SIZE)
                .text_outline(TextOutline::solid(UiColor::BLACK, 2.0));
            let view = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(400.0, 100.0));
            let frame = host.frame(&word, &ui, view, UiInput::default(), &Theme::default());
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 100.0));
            let painter = ctx.layer_painter(egui::LayerId::background());
            host.paint(&painter, rect, &frame, |_| UiImage::Loading);
        })
    };
    // Fonts are ready a frame after they are installed.
    frame();
    let output = frame();
    let mut shapes = output.shapes.iter();
    let picture = shapes.find_map(|shape| match shape.shape.texture_id() {
        egui::TextureId::Managed(0) => None,
        picture => Some(picture),
    });
    (widths, picture.expect("the outlined word paints"))
}

#[test]
fn a_projects_fonts_are_only_its_huds_until_it_drops_them() {
    let ctx = egui::Context::default();
    let (bundled, bundled_picture) = paint(&ctx, FontSet::Project);
    assert_ne!(bundled[0], bundled[3]);
    set_hud_fonts(Some([ITALIC; 4]));
    let (project, project_picture) = paint(&ctx, FontSet::Project);
    assert_eq!(project, [bundled[3]; 4]);
    assert_ne!(project_picture, bundled_picture);
    assert_eq!(paint(&ctx, FontSet::Bundled), (bundled, bundled_picture));
    set_hud_fonts(None);
    assert_eq!(paint(&ctx, FontSet::Project), (bundled, bundled_picture));
}
