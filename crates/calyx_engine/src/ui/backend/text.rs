//! Real font layout and coverage-mask outlines for the egui adapter.
use std::collections::VecDeque;
use std::sync::{Arc, LazyLock};

use super::{to_egui_color, to_egui_rect, Transforms};
use crate::ui::{Anchor, PaintText, TextFieldText};
use crate::ui::{UiColor, UiFont, UiPoint, UiSize};

const REGULAR: &str = "calyx-hud-regular";
const MEDIUM: &str = "calyx-hud-medium";
const BOLD: &str = "calyx-hud-bold";
const ITALIC: &str = "calyx-hud-bold-italic";

/// How far a text may be wider than its `max_width` before it is cut or wrapped, so rounding in
/// the layout of a box as wide as its text changes nothing.
const WIDTH_TOLERANCE: f32 = 1.0 / 32.0;

struct FontFile {
    name: &'static str,
    bytes: &'static [u8],
}

const FONT_FILES: [FontFile; 4] = [
    FontFile {
        name: REGULAR,
        bytes: include_bytes!("../fonts/Barlow-Regular.ttf"),
    },
    FontFile {
        name: MEDIUM,
        bytes: include_bytes!("../fonts/Barlow-Medium.ttf"),
    },
    FontFile {
        name: BOLD,
        bytes: include_bytes!("../fonts/Barlow-Bold.ttf"),
    },
    FontFile {
        name: ITALIC,
        bytes: include_bytes!("../fonts/Barlow-BoldItalic.ttf"),
    },
];

/// Adds the HUD's fonts to `ctx`, which must be in a pass. They are ready in the next one.
pub(crate) fn install_fonts(ctx: &egui::Context) {
    let missing = ctx.fonts(|fonts| {
        let fonts = fonts.lock();
        let definitions = fonts.fonts.definitions();
        (!definitions.font_data.contains_key(BOLD)).then(|| definitions.clone())
    });
    if let Some(definitions) = missing {
        ctx.set_fonts(with_hud_fonts(definitions));
    }
}

/// The HUD's fonts and egui's own at one pixel per point, to measure text that no egui context
/// paints.
pub(in crate::ui) fn standalone_fonts() -> egui::text::Fonts {
    egui::text::Fonts::new(1.0, 1024, with_hud_fonts(Default::default()))
}

/// Egui fonts that measure text, and the families the HUD's fonts have in them. Finding a family
/// takes about as long as measuring a short text, so it is done once.
pub(in crate::ui) struct MeasuringFonts {
    fonts: egui::text::Fonts,
    /// By [`UiFont`], in the order it declares them.
    families: [egui::FontFamily; 4],
}

impl MeasuringFonts {
    pub(in crate::ui) fn new(fonts: egui::text::Fonts) -> Self {
        let families = [
            UiFont::Regular,
            UiFont::Medium,
            UiFont::Bold,
            UiFont::BoldItalic,
        ]
        .map(|font| family_in(&fonts, font));
        Self { fonts, families }
    }

    fn id(&self, font: UiFont, size: f32) -> egui::FontId {
        egui::FontId::new(size, self.families[font as usize].clone())
    }

    /// How many pixels of the display one point takes.
    pub(in crate::ui) fn pixels_per_point(&self) -> f32 {
        self.fonts.pixels_per_point()
    }

    /// `text` on one line, or `None` for a font size that paints nothing.
    pub(in crate::ui) fn line(&self, font: UiFont, size: f32, text: &str) -> Option<TextLine> {
        TextLine::new(&self.fonts, self.id(font, size), text)
    }
}

/// Adds a family for each HUD font. A character the font lacks, such as an emoji, comes from
/// egui's proportional fonts.
fn with_hud_fonts(mut definitions: egui::FontDefinitions) -> egui::FontDefinitions {
    let fallback = definitions
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for file in FONT_FILES {
        definitions.font_data.insert(
            file.name.into(),
            Arc::new(egui::FontData::from_static(file.bytes)),
        );
        let mut family = vec![file.name.into()];
        family.extend(fallback.iter().cloned());
        definitions
            .families
            .insert(egui::FontFamily::Name(file.name.into()), family);
    }
    definitions
}

/// The size `text` takes when `fonts` lays it out, wrapped at `wrap_width` when there is one. The
/// width of wrapped text is in whole points, so a box of that width breaks the same lines.
pub(in crate::ui) fn measure(
    fonts: &MeasuringFonts,
    font: UiFont,
    font_size: f32,
    text: &str,
    wrap_width: Option<f32>,
) -> UiSize {
    if !font_size.is_finite() || font_size <= 0.0 {
        return UiSize::ZERO;
    }
    let galley = lay_out_lines(
        &fonts.fonts,
        fonts.id(font, font_size),
        text.to_owned(),
        wrap_width,
    );
    let width = if wrap_width.is_some() {
        let line_ends = galley.rows.iter().filter_map(|row| row.glyphs.last());
        line_ends
            .map(|glyph| glyph.max_x())
            .fold(0.0, f32::max)
            .ceil()
    } else {
        galley.size().x
    };
    UiSize::new(width, galley.size().y)
}

/// The family of `font` in `fonts`. Fonts given to an egui context become active in its next pass,
/// so the first frame of a HUD is laid out and painted in egui's proportional font.
fn family_in(fonts: &egui::text::Fonts, font: UiFont) -> egui::FontFamily {
    // Made once, as a new name allocates.
    static FAMILIES: LazyLock<[egui::FontFamily; 4]> = LazyLock::new(|| {
        [REGULAR, MEDIUM, BOLD, ITALIC].map(|name| egui::FontFamily::Name(name.into()))
    });
    let family = &FAMILIES[font as usize];
    let fonts = fonts.lock();
    if fonts.fonts.definitions().families.contains_key(family) {
        family.clone()
    } else {
        egui::FontFamily::Proportional
    }
}

/// Lays `text` out from x = 0 to the right, wrapped at `wrap_width` when there is one.
///
/// The galley has no color of its own, so measuring and painting a text share it in egui's cache.
fn lay_out_lines(
    fonts: &egui::text::Fonts,
    font: egui::FontId,
    text: String,
    wrap_width: Option<f32>,
) -> Arc<egui::Galley> {
    fonts.layout(
        text,
        font,
        egui::Color32::PLACEHOLDER,
        // Egui wraps at whole points. Rounding up keeps every word that fits.
        wrap_width.map_or(f32::INFINITY, |width| {
            (width - WIDTH_TOLERANCE).ceil().max(0.0)
        }),
    )
}

/// Lays `text` out. Text wider than its `max_width` wraps, or is cut to one line with an
/// ellipsis. The lines of an [`aligned`](is_aligned) galley lie around x = 0, where the anchor is.
fn layout(fonts: &egui::text::Fonts, text: &PaintText) -> Arc<egui::Galley> {
    let wrap_width = text.max_width.filter(|_| text.wrap);
    let galley = lay_out_lines(
        fonts,
        egui::FontId::new(text.font_size, family_in(fonts, text.font)),
        text.text.clone(),
        wrap_width,
    );
    match text.max_width {
        // Egui rounds the width it cuts at to whole points, so it could cut a text that fits.
        Some(width) if !text.wrap && galley.size().x > width + WIDTH_TOLERANCE => {
            let mut job = (*galley.job).clone();
            job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
            return fonts.layout_job(job);
        }
        _ => {}
    }
    let halign = match text.anchor {
        Anchor::TopLeft | Anchor::CenterLeft | Anchor::BottomLeft => egui::Align::LEFT,
        Anchor::TopCenter | Anchor::Center | Anchor::BottomCenter => egui::Align::Center,
        Anchor::TopRight | Anchor::CenterRight | Anchor::BottomRight => egui::Align::RIGHT,
    };
    if galley.rows.len() == 1 || halign == egui::Align::LEFT {
        return galley;
    }
    let mut job = (*galley.job).clone();
    job.halign = halign;
    fonts.layout_job(job)
}

/// Whether the lines of `galley` lie around x = 0 and not to the right of it.
fn is_aligned(galley: &egui::Galley) -> bool {
    galley.job.halign != egui::Align::LEFT
}

/// Where to paint `galley`, `scale` times as large, so that its `anchor` is at `position`.
fn anchor_position(
    position: UiPoint,
    anchor: Anchor,
    galley: &egui::Galley,
    scale: f32,
) -> egui::Pos2 {
    let (x, y) = anchor.fraction();
    let x = if is_aligned(galley) { 0.0 } else { x };
    let size = galley.size() * scale;
    egui::pos2(position.x - x * size.x, position.y - y * size.y)
}

#[derive(Clone, Default)]
struct OutlineCache(VecDeque<(String, egui::TextureHandle, egui::Vec2, egui::Vec2)>);

/// Paints `galley` at `position`. The lines stay those of the galley when `transforms` make it
/// larger or smaller.
fn paint_galley(
    painter: &egui::Painter,
    position: egui::Pos2,
    mut galley: Arc<egui::Galley>,
    color: UiColor,
    transforms: &Transforms,
) {
    if transforms.is_empty() {
        painter.galley(position, galley, to_egui_color(color));
        return;
    }
    let moved = Arc::make_mut(&mut galley);
    moved.mesh_bounds = egui::Rect::NOTHING;
    for row in &mut moved.rows {
        for vertex in &mut row.visuals.mesh.vertices {
            vertex.pos = transforms.apply(position + vertex.pos.to_vec2());
        }
        // Egui leaves out the lines whose bounds are clipped away.
        row.visuals.mesh_bounds = row.visuals.mesh.calc_bounds();
        moved.mesh_bounds = moved.mesh_bounds.union(row.visuals.mesh_bounds);
    }
    painter.galley(egui::Pos2::ZERO, galley, to_egui_color(color));
}

/// Paints `text` with `transforms` around it.
pub(super) fn paint_text(painter: &egui::Painter, text: &PaintText, transforms: &Transforms) {
    if !text.font_size.is_finite()
        || text.font_size <= 0.0
        || text.text.is_empty()
        || text
            .max_width
            .is_some_and(|width| width <= 0.0 || !width.is_finite())
        || !text.scale.is_finite()
        || text.scale <= 0.0
    {
        return;
    }
    if !text.outline.is_visible() {
        if !text.color.is_visible() {
            return;
        }
        let galley = painter.ctx().fonts(|fonts| {
            if text.scale == 1.0 {
                layout(fonts, text)
            } else {
                let font_size = text.font_size * text.scale;
                layout(
                    fonts,
                    &PaintText {
                        font_size,
                        ..text.clone()
                    },
                )
            }
        });
        let position = anchor_position(text.position, text.anchor, &galley, 1.0);
        paint_galley(painter, position, galley, text.color, transforms);
        return;
    }
    // The mask holds the colors at full opacity, so a fading text reuses it.
    let opacity = text.color.a.max(text.outline.color.a);
    let opaque = |color: UiColor| UiColor {
        a: (u16::from(color.a) * 255 / u16::from(opacity)) as u8,
        ..color
    };
    let (fill, edge) = (opaque(text.color), opaque(text.outline.color));
    let galley = painter.ctx().fonts(|fonts| layout(fonts, text));
    if !galley.mesh_bounds.is_finite() || !galley.mesh_bounds.is_positive() {
        return;
    }
    let position = anchor_position(text.position, text.anchor, &galley, text.scale);
    let ctx = painter.ctx();
    let ppp = ctx.pixels_per_point();
    let width = text.outline.width;
    let key = format!("{fill:?}/{edge:?}/{width}/{:?}/{ppp}", galley.job);
    let cache_id = egui::Id::new("calyx-ui-outline-textures");
    let cached = ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<OutlineCache>(cache_id)
            .0
            .iter()
            .find(|(k, ..)| k == &key)
            .cloned()
    });
    let (_, texture, offset, size) = cached.unwrap_or_else(|| {
        let atlas = ctx.fonts(|fonts| fonts.image());
        let (image, offset) = outlined_image(&galley, &atlas, ppp, width, fill, edge);
        let size = egui::vec2(image.size[0] as f32 / ppp, image.size[1] as f32 / ppp);
        let texture = ctx.load_texture("outlined HUD text", image, egui::TextureOptions::LINEAR);
        let entry = (key, texture, offset, size);
        ctx.data_mut(|data| {
            let cache = data.get_temp_mut_or_default::<OutlineCache>(cache_id);
            if cache.0.len() >= 128 {
                cache.0.pop_front();
            }
            cache.0.push_back(entry.clone());
        });
        entry
    });
    let rect = egui::Rect::from_min_size(position + offset * text.scale, size * text.scale);
    let tint = egui::Color32::from_white_alpha(opacity);
    painter.add(transforms.image(rect, texture.id(), tint));
}

/// Rasterize the *laid-out atlas glyphs*, then dilate their shared coverage mask.
/// Each outlined string becomes one image; no repeated text draws or guessed metrics.
fn outlined_image(
    galley: &egui::Galley,
    atlas: &egui::FontImage,
    ppp: f32,
    width: f32,
    fill: UiColor,
    edge: UiColor,
) -> (egui::ColorImage, egui::Vec2) {
    let radius = (width * ppp).ceil().clamp(1.0, 16.0) as i32;
    let padding = radius + 2;
    let bounds = galley.mesh_bounds;
    let left = (bounds.min.x * ppp).floor() as i32 - padding;
    let top = (bounds.min.y * ppp).floor() as i32 - padding;
    let w = ((bounds.max.x * ppp).ceil() as i32 - left + padding).max(1) as usize;
    let h = ((bounds.max.y * ppp).ceil() as i32 - top + padding).max(1) as usize;
    let mut coverage = vec![0.0f32; w * h];
    for row in &galley.rows {
        for glyph in &row.glyphs {
            let uv = glyph.uv_rect;
            let start = glyph.pos + uv.offset;
            let dx = (start.x * ppp).round() as i32 - left;
            let dy = (start.y * ppp).round() as i32 - top;
            for y in uv.min[1]..uv.max[1] {
                for x in uv.min[0]..uv.max[0] {
                    let px = dx + i32::from(x - uv.min[0]);
                    let py = dy + i32::from(y - uv.min[1]);
                    if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                        let value = atlas.pixels[usize::from(y) * atlas.size[0] + usize::from(x)];
                        let index = py as usize * w + px as usize;
                        coverage[index] = coverage[index].max(value);
                    }
                }
            }
        }
    }
    let mut dilated = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let value = coverage[y * w + x];
            if value <= 0.0 {
                continue;
            }
            for oy in -radius..=radius {
                for ox in -radius..=radius {
                    if ox * ox + oy * oy > radius * radius {
                        continue;
                    }
                    let px = x as i32 + ox;
                    let py = y as i32 + oy;
                    if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                        let index = py as usize * w + px as usize;
                        dilated[index] = dilated[index].max(value);
                    }
                }
            }
        }
    }
    let pixels = coverage
        .iter()
        .zip(dilated)
        .map(|(&inside, outside)| {
            let a = inside * fill.a as f32 / 255.0;
            let b = outside * edge.a as f32 / 255.0 * (1.0 - a);
            let alpha = a + b;
            if alpha <= 0.0 {
                return egui::Color32::TRANSPARENT;
            }
            let channel = |f: u8, e: u8| ((f as f32 * a + e as f32 * b) / alpha).round() as u8;
            egui::Color32::from_rgba_unmultiplied(
                channel(fill.r, edge.r),
                channel(fill.g, edge.g),
                channel(fill.b, edge.b),
                (alpha * 255.0).round() as u8,
            )
        })
        .collect();
    (
        egui::ColorImage {
            size: [w, h],
            pixels,
        },
        egui::vec2(left as f32 / ppp, top as f32 / ppp),
    )
}

/// A text field's text laid out on one line, with positions in points from
/// its left end.
pub(in crate::ui) struct TextLine {
    galley: Arc<egui::Galley>,
    caret_width: f32,
}

impl TextLine {
    fn new(fonts: &egui::text::Fonts, font: egui::FontId, text: &str) -> Option<Self> {
        let font_size = font.size;
        if !font_size.is_finite() || font_size <= 0.0 {
            return None;
        }
        // The layout starts a new line at each line break.
        let text = text.replace('\n', " ");
        Some(Self {
            galley: lay_out_lines(fonts, font, text, None),
            caret_width: (font_size * 0.08).max(1.0),
        })
    }

    /// Where the character at `index` starts, or the text ends.
    fn position(&self, index: usize) -> f32 {
        let cursor = egui::text::CCursor::new(index);
        self.galley.pos_from_ccursor(cursor).min.x
    }

    /// The place between two characters, counted in characters, closest to `x`.
    pub(in crate::ui) fn index_at(&self, x: f32) -> usize {
        self.galley.rows.first().map_or(0, |row| row.char_at(x))
    }

    /// The scroll closest to `scroll` that shows the caret at `caret` in a
    /// field `width` wide and leaves no room free after the text.
    pub(in crate::ui) fn scroll_to(&self, caret: usize, scroll: f32, width: f32) -> f32 {
        let caret_x = self.position(caret);
        let longest = (self.galley.size().x + self.caret_width - width).max(0.0);
        scroll
            .max(caret_x + self.caret_width - width)
            .min(caret_x)
            .clamp(0.0, longest)
    }
}

/// Paints a text field's text inside its rect, over the highlight of its
/// selection, and the caret as a thin bar, with `transforms` around them.
pub(super) fn paint_text_field(
    painter: &egui::Painter,
    field: &TextFieldText,
    transforms: &Transforms,
) {
    let line = painter.ctx().fonts(|fonts| {
        let font = egui::FontId::new(field.font_size, family_in(fonts, field.font));
        TextLine::new(fonts, font, &field.text)
    });
    let Some(line) = line else {
        return;
    };
    let rect = to_egui_rect(field.rect);
    let line_height = line.galley.size().y.max(field.font_size);
    let origin = egui::pos2(
        rect.min.x - field.scroll,
        rect.center().y - line_height * 0.5,
    );
    let clip = transforms.bounds(rect.expand(line.caret_width));
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(clip));
    let bar = |start: f32, end: f32, color: UiColor| {
        let bar = egui::Rect::from_min_max(
            origin + egui::vec2(start, 0.0),
            origin + egui::vec2(end, line_height),
        );
        let color = to_egui_color(color);
        if transforms.is_empty() {
            painter.rect_filled(bar, 0.0, color);
        } else {
            let corners = transforms.corners(bar).to_vec();
            painter.add(egui::Shape::convex_polygon(
                corners,
                color,
                egui::Stroke::NONE,
            ));
        }
    };
    if !field.selection.is_empty() {
        let [start, end] =
            [field.selection.start, field.selection.end].map(|index| line.position(index));
        bar(start, end, field.selection_color);
    }
    paint_galley(
        &painter,
        origin,
        line.galley.clone(),
        field.color,
        transforms,
    );
    if let Some(caret) = field.caret {
        let x = line.position(caret);
        bar(x, x + line.caret_width, field.caret_color);
    }
}

#[cfg(test)]
mod tests;
