//! Real font layout and coverage-mask outlines for the egui adapter.
use std::collections::VecDeque;
use std::sync::Arc;

use super::{to_egui_color, to_egui_rect};
use crate::ui::{TextAnchor, TextFieldText, TextLabel, UiColor, UiFont, UiPoint, UiSize};

const REGULAR: &str = "calyx-hud-regular";
const MEDIUM: &str = "calyx-hud-medium";
const BOLD: &str = "calyx-hud-bold";
const ITALIC: &str = "calyx-hud-bold-italic";

/// How far a label may be wider than its `max_width` before it is cut short, so rounding in
/// the layout of a box as wide as its text cuts nothing.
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

pub(super) fn install_fonts(ctx: &egui::Context) {
    for file in FONT_FILES {
        ctx.add_font(egui::epaint::text::FontInsert::new(
            file.name,
            egui::FontData::from_static(file.bytes),
            vec![egui::epaint::text::InsertFontFamily {
                family: egui::FontFamily::Name(file.name.into()),
                priority: egui::epaint::text::FontPriority::Highest,
            }],
        ));
    }
}

/// The HUD's fonts and egui's own at one pixel per point, to measure text that no egui context
/// paints.
pub(in crate::ui) fn standalone_fonts() -> egui::text::Fonts {
    let mut definitions = egui::FontDefinitions::default();
    for file in FONT_FILES {
        definitions.font_data.insert(
            file.name.into(),
            Arc::new(egui::FontData::from_static(file.bytes)),
        );
        definitions.families.insert(
            egui::FontFamily::Name(file.name.into()),
            vec![file.name.into()],
        );
    }
    egui::text::Fonts::new(1.0, 1024, definitions)
}

/// The size `text` takes when `fonts` lays it out on one line, uncut.
pub(in crate::ui) fn measure(
    fonts: &egui::text::Fonts,
    font: UiFont,
    font_size: f32,
    text: &str,
) -> UiSize {
    if !font_size.is_finite() || font_size <= 0.0 {
        return UiSize::ZERO;
    }
    let label = TextLabel {
        position: UiPoint::new(0.0, 0.0),
        text: text.to_owned(),
        font,
        font_size,
        scale: 1.0,
        color: UiColor::WHITE,
        anchor: TextAnchor::TopLeft,
        max_width: None,
        outline: None,
    };
    let size = layout(fonts, &label).size();
    UiSize::new(size.x, size.y)
}

/// The font a [`PaintCommand::Text`](crate::ui::PaintCommand::Text) is painted in.
pub(super) fn plain_font(font_size: f32) -> egui::FontId {
    egui::FontId::proportional(font_size)
}

/// The size `text` takes when `fonts` lays it out in [`plain_font`].
pub(in crate::ui) fn measure_plain(
    fonts: &egui::text::Fonts,
    font_size: f32,
    text: &str,
) -> UiSize {
    if !font_size.is_finite() || font_size <= 0.0 {
        return UiSize::ZERO;
    }
    let color = egui::Color32::PLACEHOLDER;
    let galley = fonts.layout_no_wrap(text.to_owned(), plain_font(font_size), color);
    UiSize::new(galley.size().x, galley.size().y)
}

/// Lays `label` out on one line, cut short with an ellipsis when it is wider than its
/// `max_width`.
fn layout(fonts: &egui::text::Fonts, label: &TextLabel) -> Arc<egui::Galley> {
    let family = egui::FontFamily::Name(
        match label.font {
            UiFont::Regular => REGULAR,
            UiFont::Medium => MEDIUM,
            UiFont::Bold => BOLD,
            UiFont::BoldItalic => ITALIC,
        }
        .into(),
    );
    // add_font becomes active on the next pass. The first frame still uses real
    // backend metrics; subsequent frames use the requested bundled face.
    let family = if fonts.families().contains(&family) {
        family
    } else {
        egui::FontFamily::Proportional
    };
    let mut job = egui::text::LayoutJob::simple_singleline(
        label.text.clone(),
        egui::FontId::new(label.font_size, family),
        to_egui_color(label.color),
    );
    let whole = fonts.layout_job(job.clone());
    match label.max_width {
        // Egui rounds the width it cuts at to whole points, so it could cut a label that fits.
        Some(width) if whole.size().x > width + WIDTH_TOLERANCE => {
            job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
            fonts.layout_job(job)
        }
        _ => whole,
    }
}

fn anchor_position(label: &TextLabel, size: egui::Vec2) -> egui::Pos2 {
    let (x, y) = match label.anchor {
        TextAnchor::TopLeft => (0.0, 0.0),
        TextAnchor::TopCenter => (0.5, 0.0),
        TextAnchor::Center => (0.5, 0.5),
        TextAnchor::CenterLeft => (0.0, 0.5),
        TextAnchor::CenterRight => (1.0, 0.5),
    };
    egui::pos2(label.position.x - x * size.x, label.position.y - y * size.y)
}

#[derive(Clone, Default)]
struct OutlineCache(VecDeque<(String, egui::TextureHandle, egui::Vec2, egui::Vec2)>);

pub(super) fn paint_label(painter: &egui::Painter, label: &TextLabel) {
    if !label.font_size.is_finite()
        || label.font_size <= 0.0
        || label.text.is_empty()
        || label
            .max_width
            .is_some_and(|width| width <= 0.0 || !width.is_finite())
    {
        return;
    }
    if !label.scale.is_finite() || label.scale <= 0.0 {
        return;
    }
    let mut normalized = label.clone();
    let opacity = if let Some(outline) = label.outline {
        label.color.a.max(outline.color.a)
    } else {
        label.color.a
    };
    if opacity == 0 {
        return;
    }
    if let Some(outline) = &mut normalized.outline {
        normalized.color.a = (u16::from(label.color.a) * 255 / u16::from(opacity)) as u8;
        outline.color.a = (u16::from(outline.color.a) * 255 / u16::from(opacity)) as u8;
    } else {
        normalized.font_size *= label.scale;
    }
    let galley = painter.ctx().fonts(|fonts| layout(fonts, &normalized));
    let visual_scale = if normalized.outline.is_some() {
        label.scale
    } else {
        1.0
    };
    let position = anchor_position(label, galley.size() * visual_scale);
    let Some(outline) = normalized
        .outline
        .filter(|o| o.width.is_finite() && o.width > 0.0)
    else {
        painter.galley(position, galley, to_egui_color(label.color));
        return;
    };
    if !galley.mesh_bounds.is_finite() || !galley.mesh_bounds.is_positive() {
        return;
    }
    let ctx = painter.ctx();
    let ppp = ctx.pixels_per_point();
    let key = format!(
        "{:?}/{:?}/{}/{:?}/{:?}/{ppp}",
        normalized.font, normalized.color, normalized.font_size, outline, galley.job
    );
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
        let (image, offset) = outlined_image(
            &galley,
            &atlas,
            ppp,
            outline.width,
            normalized.color,
            outline.color,
        );
        let size = egui::vec2(image.size[0] as f32 / ppp, image.size[1] as f32 / ppp);
        let texture = ctx.load_texture("outlined HUD label", image, egui::TextureOptions::LINEAR);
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
    painter.image(
        texture.id(),
        egui::Rect::from_min_size(position + offset * visual_scale, size * visual_scale),
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        egui::Color32::from_white_alpha(opacity),
    );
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
    pub(in crate::ui) fn new(
        fonts: &egui::text::Fonts,
        font: UiFont,
        font_size: f32,
        color: UiColor,
        text: &str,
    ) -> Option<Self> {
        if !font_size.is_finite() || font_size <= 0.0 {
            return None;
        }
        let label = TextLabel {
            position: UiPoint::ZERO,
            text: text.to_owned(),
            font,
            font_size,
            scale: 1.0,
            color,
            anchor: TextAnchor::TopLeft,
            max_width: None,
            outline: None,
        };
        Some(Self {
            galley: layout(fonts, &label),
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
/// selection, and the caret as a thin bar.
pub(super) fn paint_text_field(painter: &egui::Painter, field: &TextFieldText) {
    let line = painter
        .ctx()
        .fonts(|fonts| TextLine::new(fonts, field.font, field.font_size, field.color, &field.text));
    let Some(line) = line else {
        return;
    };
    let rect = to_egui_rect(field.rect);
    let line_height = line.galley.size().y.max(field.font_size);
    let origin = egui::pos2(
        rect.min.x - field.scroll,
        rect.center().y - line_height * 0.5,
    );
    let painter =
        painter.with_clip_rect(painter.clip_rect().intersect(rect.expand(line.caret_width)));
    let bar = |start: f32, end: f32, color: UiColor| {
        painter.rect_filled(
            egui::Rect::from_min_max(
                origin + egui::vec2(start, 0.0),
                origin + egui::vec2(end, line_height),
            ),
            0.0,
            to_egui_color(color),
        );
    };
    if !field.selection.is_empty() {
        let [start, end] =
            [field.selection.start, field.selection.end].map(|index| line.position(index));
        bar(start, end, field.selection_color);
    }
    painter.galley(origin, line.galley.clone(), to_egui_color(field.color));
    if let Some(caret) = field.caret {
        let x = line.position(caret);
        bar(x, x + line.caret_width, field.caret_color);
    }
}

#[cfg(test)]
mod tests;
