use super::*;
use crate::{standalone_ui_context, ui_context_painted_by, EguiUiBackend};
use calyx_ui::{
    button, column, render_commands, text, EdgeInsets, TextOutline, Theme, UiBackend, UiContext,
    UiInput, UiLength, UiRect, UiRuntime,
};

#[test]
fn real_faces_measure_elide_align_and_outline_without_duplicate_text_shapes() {
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), install_fonts);
    let output = ctx.run(Default::default(), |ctx| {
        let painter = ctx.layer_painter(egui::LayerId::background());
        let mut label = PaintText {
            position: UiPoint::new(100.0, 70.0),
            text: "WWWWWWWWWWWW".into(),
            font: UiFont::Bold,
            font_size: 28.0,
            scale: 1.0,
            color: UiColor::WHITE,
            anchor: Anchor::Center,
            max_width: Some(90.0),
            wrap: false,
            outline: TextOutline::none(),
        };
        let galley = ctx.fonts(|fonts| layout(fonts, FontSet::Bundled, &label));
        assert!(galley.elided);
        assert!(galley.size().x <= 90.0);
        assert_eq!(galley.rows[0].glyphs.last().unwrap().chr, '…');
        assert_eq!(
            anchor_position(label.position, label.anchor, &galley, 1.0).x + galley.size().x / 2.0,
            100.0
        );
        label.text = "-142!".into();
        label.font = UiFont::BoldItalic;
        label.outline = TextOutline::solid(UiColor::BLACK, 3.0);
        let g = ctx.fonts(|fonts| layout(fonts, FontSet::Bundled, &label));
        let atlas = ctx.fonts(|f| f.texture_atlas());
        let (image, _) = outlined_image(
            &g,
            atlas.lock().image(),
            1.0,
            3.0,
            UiColor::WHITE,
            UiColor::BLACK,
        );
        assert!(image.pixels.iter().any(|p| p.a() > 0 && p.r() == 0));
        assert!(image.pixels.iter().any(|p| p.r() > 200));
        paint_text(&painter, FontSet::Bundled, &label, &Transforms::default());
        label.color.a = 127;
        label.outline.color.a = 127;
        label.scale = 1.2;
        paint_text(&painter, FontSet::Bundled, &label, &Transforms::default());
        assert_eq!(
            ctx.data_mut(|data| data
                .get_temp_mut_or_default::<OutlineCache>(egui::Id::new("calyx-ui-outline-textures"))
                .0
                .len()),
            1,
            "fade and pop reuse one glyph mask"
        );
        label.text = "   ".into();
        paint_text(&painter, FontSet::Bundled, &label, &Transforms::default());
        label.max_width = Some(0.0);
        paint_text(&painter, FontSet::Bundled, &label, &Transforms::default());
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

#[test]
fn an_outline_is_the_whole_texts_coverage_dilated_by_a_disc() {
    let texts = [
        ("-1482!", UiFont::BoldItalic, false),
        ("Wave 13: AVATAR ffi", UiFont::Bold, false),
        ("Too long to fit into its width", UiFont::Medium, false),
        (
            "Several lines, wrapped at a width ★ 准备",
            UiFont::Regular,
            true,
        ),
    ];
    for pixels_per_point in [1.0, 1.5, 2.0] {
        let fonts = with_hud_fonts(Default::default(), None);
        let fonts = egui::text::Fonts::new(pixels_per_point, 1024, fonts);
        for (text, font, wrap) in texts {
            for radius in [1, 2, 3, 5, 16] {
                let case = format!("{text:?} at {pixels_per_point}, radius {radius}");
                let max_width = Some(if wrap { 90.0 } else { 160.0 });
                let label = PaintText {
                    text: text.into(),
                    anchor: Anchor::Center,
                    wrap,
                    ..label(font, 21.0, max_width)
                };
                let galley = layout(&fonts, FontSet::Bundled, &label);
                assert_eq!(galley.rows.len() > 1, wrap, "{case}");
                let atlas = fonts.texture_atlas();
                let atlas = atlas.lock();
                let masks = OutlineMasks::new(&galley, atlas.image(), pixels_per_point, radius);

                let [width, height] = masks.size.map(|side| side as i32);
                let ink = |x: i32, y: i32| masks.coverage[(y * width + x) as usize];
                let near = |middle: i32, side: i32| {
                    (middle - radius as i32).max(0)..(middle + radius as i32 + 1).min(side)
                };
                assert!(masks.coverage.contains(&1.0), "{case}");
                for y in 0..height {
                    for x in 0..width {
                        let mut greatest = 0.0f32;
                        for from_y in near(y, height) {
                            for from_x in near(x, width) {
                                let (dx, dy) = (from_x - x, from_y - y);
                                if dx * dx + dy * dy <= (radius * radius) as i32 {
                                    greatest = greatest.max(ink(from_x, from_y));
                                }
                            }
                        }
                        let dilated = masks.dilated[(y * width + x) as usize];
                        assert_eq!(dilated, greatest, "{case}: pixel {x}, {y}");
                    }
                }
            }
        }
    }
}

/// The galley `label` paints through the egui backend at `pixels_per_point`.
fn painted_galley(
    pixels_per_point: f32,
    mut label: impl FnMut(&egui::Context) -> PaintText,
) -> Arc<egui::Galley> {
    let mut galleys = painted_galleys(pixels_per_point, |ctx, backend| {
        backend.draw_text(&label(ctx));
    });
    galleys.pop().expect("the label paints")
}

/// The galleys `paint` draws through the egui backend at `pixels_per_point`.
fn painted_galleys(
    pixels_per_point: f32,
    paint: impl FnMut(&egui::Context, &mut EguiUiBackend),
) -> Vec<Arc<egui::Galley>> {
    let texts = painted_texts(pixels_per_point, paint);
    texts.into_iter().map(|text| text.galley).collect()
}

/// The texts `paint` draws through the egui backend at `pixels_per_point`.
fn painted_texts(
    pixels_per_point: f32,
    mut paint: impl FnMut(&egui::Context, &mut EguiUiBackend),
) -> Vec<egui::epaint::TextShape> {
    let ctx = egui::Context::default();
    let mut input = egui::RawInput::default();
    input
        .viewports
        .entry(input.viewport_id)
        .or_default()
        .native_pixels_per_point = Some(pixels_per_point);
    let _ = ctx.run(input.clone(), install_fonts);
    let output = ctx.run(input, |ctx| {
        assert_eq!(ctx.pixels_per_point(), pixels_per_point);
        let painter = ctx.layer_painter(egui::LayerId::background());
        paint(ctx, &mut EguiUiBackend::new(&painter));
    });
    output
        .shapes
        .into_iter()
        .filter_map(|shape| match shape.shape {
            egui::Shape::Text(text) => Some(text),
            _ => None,
        })
        .collect()
}

fn label(font: UiFont, font_size: f32, max_width: Option<f32>) -> PaintText {
    PaintText {
        position: UiPoint::new(10.0, 10.0),
        text: "Rolled 7 · Players 2, 3, 4 discard".into(),
        font,
        font_size,
        scale: 1.0,
        color: UiColor::WHITE,
        anchor: Anchor::TopLeft,
        max_width,
        wrap: false,
        outline: TextOutline::none(),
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
                    measured = ui_context_painted_by(ctx).measure_text(font, font_size, &text);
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
    let ui = standalone_ui_context();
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
    let fonts = MeasuringFonts::new(standalone_fonts(), FontSet::Bundled);
    let faces = [
        UiFont::Regular,
        UiFont::Medium,
        UiFont::Bold,
        UiFont::BoldItalic,
    ];
    let widths =
        faces.map(|font| measure(&fonts, font, 40.0, "Give 3 wheat for 1 stone", None).width);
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
    let _ = ctx.run(Default::default(), install_fonts);
    let mut edges = [0.0; 2];
    let output = ctx.run(Default::default(), |ctx| {
        let ui = ui_context_painted_by(ctx);
        edges = ["W", "Wi日"].map(|start| ui.measure_text(UiFont::Bold, 20.0, start).width);
        let painter = ctx.layer_painter(egui::LayerId::background());
        EguiUiBackend::new(&painter).draw_text_field(&TextFieldText {
            rect: UiRect::from_min_size(UiPoint::new(50.0, 10.0), UiSize::new(200.0, 30.0)),
            text: text.into(),
            font: UiFont::Bold,
            font_size: 20.0,
            color: UiColor::WHITE,
            indent: 0.0,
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
fn the_caret_does_not_touch_the_placeholder() {
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), install_fonts);
    let output = ctx.run(Default::default(), |ctx| {
        let painter = ctx.layer_painter(egui::LayerId::background());
        let field = calyx_ui::TextField::new("search", "").placeholder("Search");
        let input = UiInput {
            focus_request: Some(calyx_ui::FocusRequest::Focus("search".into())),
            ..Default::default()
        };
        let view = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(400.0, 100.0));
        let ui = ui_context_painted_by(ctx);
        let frame = UiRuntime::default().frame(&field.build(), &ui, view, input, &Theme::default());
        for command in &frame.paint_commands {
            if let calyx_ui::PaintCommand::TextField(field) = command {
                EguiUiBackend::new(&painter).draw_text_field(field);
            }
        }
    });
    let [text, caret] = &output.shapes[..] else {
        panic!("{:?}", output.shapes);
    };
    let ink = text.shape.visual_bounding_rect();
    let caret = caret.shape.visual_bounding_rect();
    assert!(ink.min.x - caret.max.x >= 1.0, "{ink:?} {caret:?}");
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
            let frame = frame_with(&ui_context_painted_by(ctx));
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
            let unpainted = frame_with(&standalone_ui_context());
            let text = unpainted.layout.find(&"text".into()).unwrap();
            assert_eq!(text.rect.size(), sizes[0]);
        }
    }
}

#[test]
fn characters_the_bundled_fonts_lack_come_from_the_fonts_of_egui() {
    let barlow = egui::FontId::new(16.0, egui::FontFamily::Name(BOLD.into()));
    assert!(standalone_fonts().has_glyph(&barlow, '★'));

    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), install_fonts);
    let _ = ctx.run(Default::default(), |ctx| {
        assert!(ctx.fonts(|fonts| fonts.has_glyph(&barlow, '★')));
    });
}

const PARAGRAPH: &str = "Give 3 wheat for 1 stone, or keep every card until the next turn.";

/// The lines of `galley` without the spaces at their ends.
fn lines(galley: &egui::Galley) -> Vec<String> {
    let line = |row: &egui::epaint::text::Row| row.text().trim_end().to_owned();
    galley.rows.iter().map(line).collect()
}

#[test]
fn wrapped_text_paints_the_lines_it_was_measured_with() {
    let view = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(800.0, 600.0));
    for pixels_per_point in [1.0, 1.25, 1.5, 2.0] {
        for max_width in [90.0, 133.3, 180.7, 2000.0] {
            let case = format!("{max_width} at {pixels_per_point}");
            let build = |max_width| {
                let paragraph = text(PARAGRAPH).font(UiFont::Bold);
                let paragraph = paragraph.font_size(17.3).text_wrap(true);
                let paragraph = paragraph.max_width(UiLength::Px(max_width)).id("text");
                column().padding(EdgeInsets::all(3.3)).child(paragraph)
            };
            let mut size = UiSize::ZERO;
            let mut paint = |max_width| {
                let galleys = painted_galleys(pixels_per_point, |ctx, backend| {
                    let ui = ui_context_painted_by(ctx);
                    let (input, theme) = (UiInput::default(), Theme::default());
                    let root = build(max_width);
                    let frame = UiRuntime::default().frame(&root, &ui, view, input, &theme);
                    render_commands(backend, view, 1.0, &frame.paint_commands, |_| {
                        unreachable!("no images")
                    });
                    size = frame.layout.find(&"text".into()).unwrap().rect.size();
                });
                (galleys[0].clone(), size)
            };

            let (galley, size) = paint(max_width);

            assert_eq!(lines(&galley).join(" "), PARAGRAPH, "{case}");
            assert_eq!(galley.rows.len() > 1, max_width < 800.0, "{case}");
            assert!((galley.size().y - size.height).abs() < 0.01, "{case}");
            assert!(size.width <= max_width, "{case}");
            for row in &galley.rows {
                assert!(row.rect.width() <= max_width + 1.0, "{case}");
            }
            let (as_wide_as_its_text, _) = paint(size.width);
            assert_eq!(lines(&as_wide_as_its_text), lines(&galley), "{case}");
        }
    }
}

#[test]
fn lines_align_to_the_side_the_anchor_is_on() {
    let painted = |anchor: Anchor| {
        let texts = painted_texts(1.0, |_, backend| {
            backend.draw_text(&PaintText {
                position: UiPoint::new(300.0, 200.0),
                text: PARAGRAPH.into(),
                anchor,
                wrap: true,
                ..label(UiFont::Medium, 17.0, Some(150.0))
            });
        });
        let text = &texts[0];
        assert!(text.galley.rows.len() > 2);
        // Without the space a line can end in.
        let edges = text.galley.rows.iter().map(|row| {
            let end = row.glyphs.iter().rev().find(|glyph| glyph.chr != ' ');
            (
                text.pos.x + row.glyphs[0].pos.x,
                text.pos.x + end.unwrap().max_x(),
            )
        });
        let edges: Vec<_> = edges.collect();
        let center = text.pos.y + text.galley.size().y * 0.5;
        (edges, text.pos.y, center)
    };
    // Glyphs sit on whole pixels.
    let near = |a: f32, b: f32| (a - b).abs() <= 1.0;

    let (edges, top, _) = painted(Anchor::TopLeft);
    assert!(edges.iter().all(|&(left, _)| near(left, 300.0)));
    assert_eq!(top, 200.0);
    let (edges, top, _) = painted(Anchor::TopRight);
    assert!(edges.iter().all(|&(_, right)| near(right, 300.0)));
    assert_eq!(top, 200.0);
    let (edges, _, center) = painted(Anchor::Center);
    assert!(edges.iter().all(|&(left, right)| near(left + right, 600.0)));
    assert!(near(center, 200.0));
}

#[test]
fn a_text_field_stays_on_one_line_when_its_value_has_a_line_break() {
    let fonts = MeasuringFonts::new(standalone_fonts(), FontSet::Bundled);
    let line = |text| fonts.line(UiFont::Bold, 20.0, text).unwrap();
    let (broken, plain) = (line("ab\ncd"), line("ab cd"));
    assert_eq!(broken.galley.rows.len(), 1);
    assert_eq!(broken.position(4), plain.position(4));
    assert_eq!(broken.index_at(1000.0), 5);
}
