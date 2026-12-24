use super::*;
use crate::ui::{
    button, column, render_commands, text, EdgeInsets, EguiUiBackend, TextOutline, Theme,
    UiBackend, UiContext, UiInput, UiRect, UiRuntime,
};

#[test]
fn real_faces_measure_elide_align_and_outline_without_duplicate_text_shapes() {
    let ctx = egui::Context::default();
    install_fonts(&ctx);
    let _ = ctx.run(Default::default(), |_| {});
    let output = ctx.run(Default::default(), |ctx| {
        let painter = ctx.layer_painter(egui::LayerId::background());
        let mut label = TextLabel {
            position: UiPoint::new(100.0, 70.0),
            text: "WWWWWWWWWWWW".into(),
            font: UiFont::Bold,
            font_size: 28.0,
            scale: 1.0,
            color: UiColor::WHITE,
            anchor: TextAnchor::Center,
            max_width: Some(90.0),
            outline: None,
        };
        let galley = ctx.fonts(|fonts| layout(fonts, &label));
        assert!(galley.elided);
        assert!(galley.size().x <= 90.0);
        assert_eq!(galley.rows[0].glyphs.last().unwrap().chr, '…');
        assert_eq!(
            anchor_position(&label, galley.size()).x + galley.size().x / 2.0,
            100.0
        );
        label.text = "-142!".into();
        label.font = UiFont::BoldItalic;
        label.outline = Some(TextOutline {
            width: 3.0,
            color: UiColor::BLACK,
        });
        let g = ctx.fonts(|fonts| layout(fonts, &label));
        let atlas = ctx.fonts(|f| f.image());
        let (image, _) = outlined_image(&g, &atlas, 1.0, 3.0, UiColor::WHITE, UiColor::BLACK);
        assert!(image.pixels.iter().any(|p| p.a() > 0 && p.r() == 0));
        assert!(image.pixels.iter().any(|p| p.r() > 200));
        paint_label(&painter, &label);
        label.color.a = 127;
        label.outline.as_mut().unwrap().color.a = 127;
        label.scale = 1.2;
        paint_label(&painter, &label);
        assert_eq!(
            ctx.data_mut(|data| data
                .get_temp_mut_or_default::<OutlineCache>(egui::Id::new("calyx-ui-outline-textures"))
                .0
                .len()),
            1,
            "fade and pop reuse one glyph mask"
        );
        label.text = "   ".into();
        paint_label(&painter, &label);
        label.max_width = Some(0.0);
        paint_label(&painter, &label);
    });
    assert_eq!(
        output
            .shapes
            .iter()
            .filter(|s| matches!(s.shape, egui::Shape::Mesh(_)))
            .count(),
        2
    );
    assert!(!output
        .shapes
        .iter()
        .any(|s| matches!(s.shape, egui::Shape::Text(_))));
}

/// The galley `label` paints through the egui backend at `pixels_per_point`.
fn painted_galley(
    pixels_per_point: f32,
    mut label: impl FnMut(&egui::Context) -> TextLabel,
) -> Arc<egui::Galley> {
    let mut galleys = painted_galleys(pixels_per_point, |ctx, backend| {
        backend.draw_label(&label(ctx));
    });
    galleys.pop().expect("the label paints")
}

/// The galleys `paint` draws through the egui backend at `pixels_per_point`.
fn painted_galleys(
    pixels_per_point: f32,
    mut paint: impl FnMut(&egui::Context, &mut EguiUiBackend),
) -> Vec<Arc<egui::Galley>> {
    let ctx = egui::Context::default();
    let mut input = egui::RawInput::default();
    input
        .viewports
        .entry(input.viewport_id)
        .or_default()
        .native_pixels_per_point = Some(pixels_per_point);
    install_fonts(&ctx);
    let _ = ctx.run(input.clone(), |_| {});
    let output = ctx.run(input, |ctx| {
        assert_eq!(ctx.pixels_per_point(), pixels_per_point);
        let painter = ctx.layer_painter(egui::LayerId::background());
        paint(ctx, &mut EguiUiBackend::new(&painter));
    });
    output
        .shapes
        .into_iter()
        .filter_map(|shape| match shape.shape {
            egui::Shape::Text(text) => Some(text.galley),
            _ => None,
        })
        .collect()
}

fn label(font: UiFont, font_size: f32, max_width: Option<f32>) -> TextLabel {
    TextLabel {
        position: UiPoint::new(10.0, 10.0),
        text: "Rolled 7 · Players 2, 3, 4 discard".into(),
        font,
        font_size,
        scale: 1.0,
        color: UiColor::WHITE,
        anchor: TextAnchor::TopLeft,
        max_width,
        outline: None,
    }
}

#[test]
fn a_label_as_wide_as_its_measured_text_paints_whole_at_the_measured_size() {
    for font in [UiFont::Bold, UiFont::BoldItalic] {
        for pixels_per_point in [1.0, 1.25, 1.5, 2.0] {
            for font_size in [13.0, 17.3, 24.0] {
                let case = format!("{font:?} {font_size} at {pixels_per_point}");
                let mut measured = UiSize::ZERO;
                let fitted = painted_galley(pixels_per_point, |ctx| {
                    let text = label(font, font_size, None).text;
                    measured = UiContext::painted_by(ctx).measure_text(font, font_size, &text);
                    label(font, font_size, Some(measured.width))
                });
                let unbounded = painted_galley(pixels_per_point, |_| label(font, font_size, None));

                assert!(!fitted.elided, "{case} is cut short");
                assert_eq!(unbounded.size().x, measured.width, "{case}");
                assert_eq!(unbounded.size().y, measured.height, "{case}");
                assert_eq!(fitted.size(), unbounded.size(), "{case}");
            }
        }
    }
}

#[test]
fn a_context_without_a_painter_measures_the_bundled_fonts_at_one_pixel_per_point() {
    let ui = UiContext::default();
    let mut widths = Vec::new();
    for font in [UiFont::Bold, UiFont::BoldItalic] {
        let label = label(font, 17.3, None);
        let painted = painted_galley(1.0, |_| label.clone());

        let measured = ui.measure_text(font, 17.3, &label.text);

        assert_eq!(measured, UiSize::new(painted.size().x, painted.size().y));
        widths.push(measured.width);
    }
    assert_ne!(widths[0], widths[1], "each font has its own widths");
    for font_size in [0.0, -1.0, f32::NAN] {
        assert_eq!(
            ui.measure_text(UiFont::Bold, font_size, "text"),
            UiSize::ZERO,
            "a size of {font_size} paints nothing"
        );
    }
}

#[test]
fn every_font_draws_with_its_own_face() {
    let fonts = standalone_fonts();
    let faces = [
        UiFont::Regular,
        UiFont::Medium,
        UiFont::Bold,
        UiFont::BoldItalic,
    ];
    let widths = faces.map(|font| measure(&fonts, font, 40.0, "Give 3 wheat for 1 stone").width);
    for (index, width) in widths.iter().enumerate() {
        assert!(*width > 0.0);
        assert!(
            !widths[..index].contains(width),
            "two faces measure the same: {widths:?}"
        );
    }
}

#[test]
fn a_text_field_paints_its_selection_under_its_scrolled_text() {
    let text = "Wi日é";
    let ctx = egui::Context::default();
    install_fonts(&ctx);
    let _ = ctx.run(Default::default(), |_| {});
    let mut edges = [0.0; 2];
    let output = ctx.run(Default::default(), |ctx| {
        let ui = UiContext::painted_by(ctx);
        edges = ["W", "Wi日"].map(|start| ui.measure_text(UiFont::Bold, 20.0, start).width);
        let painter = ctx.layer_painter(egui::LayerId::background());
        EguiUiBackend::new(&painter).draw_text_field(&TextFieldText {
            rect: UiRect::from_min_size(UiPoint::new(50.0, 10.0), UiSize::new(200.0, 30.0)),
            text: text.into(),
            font: UiFont::Bold,
            font_size: 20.0,
            color: UiColor::WHITE,
            scroll: 5.0,
            selection: 1..3,
            selection_color: UiColor::rgba(0, 0, 255, 255),
            caret: Some(3),
            caret_color: UiColor::WHITE,
        });
    });
    let [highlight, galley, caret] = &output.shapes[..] else {
        panic!("{:?}", output.shapes);
    };
    let egui::Shape::Rect(highlight) = &highlight.shape else {
        panic!("the highlight comes first");
    };
    assert_eq!(highlight.fill, egui::Color32::from_rgb(0, 0, 255));
    assert!((highlight.rect.min.x - (45.0 + edges[0])).abs() < 1.0);
    assert!((highlight.rect.max.x - (45.0 + edges[1])).abs() < 1.0);
    let egui::Shape::Text(galley) = &galley.shape else {
        panic!("the text comes over it");
    };
    assert_eq!(galley.pos.x, 45.0);
    let egui::Shape::Rect(caret) = &caret.shape else {
        panic!("the caret comes last");
    };
    assert_eq!(caret.rect.min.x, highlight.rect.max.x);
}

#[test]
fn text_and_buttons_are_as_large_as_the_text_they_paint() {
    let view = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(800.0, 600.0));
    let build = || {
        column().children([
            text("Wide WWW and narrow iii").font_size(17.3).id("text"),
            text("two\nlines").id("lines"),
            button("Ready · 准备")
                .padding(EdgeInsets::symmetric(12.0, 7.0))
                .id("button"),
        ])
    };
    let frame_with = |ui: &UiContext| {
        UiRuntime::default().frame(&build(), ui, view, UiInput::default(), &Theme::default())
    };
    for pixels_per_point in [1.0, 1.25, 2.0] {
        let mut sizes = Vec::new();
        let galleys = painted_galleys(pixels_per_point, |ctx, backend| {
            let frame = frame_with(&UiContext::painted_by(ctx));
            render_commands(backend, view, 1.0, &frame.paint_commands, |_| {
                unreachable!("no images")
            });
            sizes = ["text", "lines", "button"]
                .map(|id| frame.layout.find(&id.into()).unwrap().content_rect.size())
                .into();
        });
        assert_eq!(galleys.len(), sizes.len());
        for (galley, size) in galleys.iter().zip(&sizes) {
            let case = format!("{:?} at {pixels_per_point}", galley.text());
            assert!((galley.size().x - size.width).abs() < 0.01, "{case}");
            assert!((galley.size().y - size.height).abs() < 0.01, "{case}");
        }
        if pixels_per_point == 1.0 {
            let unpainted = frame_with(&UiContext::default());
            let text = unpainted.layout.find(&"text".into()).unwrap();
            assert_eq!(text.rect.size(), sizes[0]);
        }
    }
}
