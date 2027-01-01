//! Real font layout and coverage-mask outlines for the egui adapter.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, PoisonError, RwLock};

use super::{to_egui_color, to_egui_rect, Transforms};
use calyx_ui::{Anchor, PaintText, TextFieldText};
use calyx_ui::{MeasuredLine, TextMeasurer, UiColor, UiFont, UiPoint, UiSize};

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

/// Which fonts a UI measures and paints its text with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FontSet {
    /// The bundled fonts, for the engine's own screens.
    #[default]
    Bundled,
    /// The fonts of [`set_hud_fonts`], or the bundled ones when there are none, for the HUD of a
    /// project.
    Project,
}

/// How the names of a project's fonts begin in egui.
const PROJECT: &str = "calyx-project-hud-";

/// The fonts a project brings, by [`UiFont`] in the order it declares them.
///
/// Each call of [`set_hud_fonts`] names them anew, so nothing laid out or cached with the fonts
/// before them is taken for theirs.
struct ProjectFonts {
    names: [String; 4],
    families: [egui::FontFamily; 4],
    data: [Arc<egui::FontData>; 4],
}

static PROJECT_FONTS: RwLock<Option<Arc<ProjectFonts>>> = RwLock::new(None);

/// Draws the HUD of the project from now on with these TrueType or OpenType files, by [`UiFont`]
/// in the order it declares them, or with the bundled ones for `None`. The files are copied. Only
/// a UI with [`FontSet::Project`] shows them.
pub fn set_hud_fonts(files: Option<[&[u8]; 4]>) {
    static SETS: AtomicU64 = AtomicU64::new(0);
    let fonts = files.map(|files| {
        let set = SETS.fetch_add(1, Ordering::Relaxed);
        let names = [0, 1, 2, 3].map(|font| format!("{PROJECT}{set}-{font}"));
        Arc::new(ProjectFonts {
            families: names
                .each_ref()
                .map(|name| egui::FontFamily::Name(name.as_str().into())),
            names,
            data: files.map(|file| Arc::new(egui::FontData::from_owned(file.to_vec()))),
        })
    });
    *PROJECT_FONTS
        .write()
        .unwrap_or_else(PoisonError::into_inner) = fonts;
}

fn project_fonts() -> Option<Arc<ProjectFonts>> {
    let fonts = PROJECT_FONTS.read().unwrap_or_else(PoisonError::into_inner);
    fonts.clone()
}

/// Adds the bundled fonts and the project's to `ctx`, which must be in a pass. They are ready in
/// the next one.
pub fn install_fonts(ctx: &egui::Context) {
    let project = project_fonts();
    let outdated = ctx.fonts(|fonts| {
        let fonts = fonts.lock();
        let definitions = fonts.fonts.definitions();
        let mut names = definitions.font_data.keys();
        let installed = names.find(|name| name.starts_with(PROJECT));
        let is_current = installed == project.as_ref().map(|project| &project.names[0]);
        let is_installed = is_current && definitions.font_data.contains_key(BOLD);
        (!is_installed).then(|| definitions.clone())
    });
    if let Some(definitions) = outdated {
        ctx.set_fonts(with_hud_fonts(definitions, project.as_deref()));
    }
}

/// The bundled fonts and egui's own at one pixel per point, to measure text that no egui context
/// paints.
pub(crate) fn standalone_fonts() -> egui::text::Fonts {
    egui::text::Fonts::new(1.0, 1024, with_hud_fonts(Default::default(), None))
}

/// Egui fonts that measure text, and the families the HUD's fonts have in them. Finding a family
/// takes about as long as measuring a short text, so it is done once.
pub(crate) struct MeasuringFonts {
    fonts: egui::text::Fonts,
    /// By [`UiFont`], in the order it declares them.
    families: [egui::FontFamily; 4],
}

impl MeasuringFonts {
    pub(crate) fn new(fonts: egui::text::Fonts, set: FontSet) -> Self {
        let families = [
            UiFont::Regular,
            UiFont::Medium,
            UiFont::Bold,
            UiFont::BoldItalic,
        ]
        .map(|font| family_in(&fonts, set, font));
        Self { fonts, families }
    }

    fn id(&self, font: UiFont, size: f32) -> egui::FontId {
        egui::FontId::new(size, self.families[font as usize].clone())
    }

    /// `text` on one line, or `None` for a font size that paints nothing.
    pub(crate) fn line(&self, font: UiFont, size: f32, text: &str) -> Option<TextLine> {
        TextLine::new(&self.fonts, self.id(font, size), text)
    }
}

impl TextMeasurer for MeasuringFonts {
    fn pixels_per_point(&self) -> f32 {
        self.fonts.pixels_per_point()
    }

    fn measure(&self, font: UiFont, font_size: f32, text: &str, max_width: Option<f32>) -> UiSize {
        measure(self, font, font_size, text, max_width)
    }

    fn line(&self, font: UiFont, font_size: f32, text: &str) -> Option<Box<dyn MeasuredLine>> {
        let line = self.line(font, font_size, text)?;
        Some(Box::new(line))
    }
}

/// Adds a family for each bundled font and each of `project`, in place of the last project's. A
/// character the font lacks, such as an emoji, comes from egui's proportional fonts.
fn with_hud_fonts(
    mut definitions: egui::FontDefinitions,
    project: Option<&ProjectFonts>,
) -> egui::FontDefinitions {
    definitions
        .font_data
        .retain(|name, _| !name.starts_with(PROJECT));
    definitions.families.retain(
        |family, _| !matches!(family, egui::FontFamily::Name(name) if name.starts_with(PROJECT)),
    );
    let fallback = definitions
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut add = |name: &str, data: Arc<egui::FontData>| {
        definitions.font_data.insert(name.into(), data);
        let mut family = vec![name.into()];
        family.extend(fallback.iter().cloned());
        definitions
            .families
            .insert(egui::FontFamily::Name(name.into()), family);
    };
    for file in FONT_FILES {
        add(file.name, Arc::new(egui::FontData::from_static(file.bytes)));
    }
    if let Some(project) = project {
        for (name, data) in project.names.iter().zip(&project.data) {
            add(name, data.clone());
        }
    }
    definitions
}

/// The size `text` takes when `fonts` lays it out, wrapped at `wrap_width` when there is one. The
/// width of wrapped text is in whole points, so a box of that width breaks the same lines.
pub(crate) fn measure(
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

/// The family of `font` of `set` in `fonts`. Fonts given to an egui context become active in its
/// next pass, so the first frame with a project's fonts is laid out and painted in the bundled
/// ones, and the first frame of all in egui's proportional font.
fn family_in(fonts: &egui::text::Fonts, set: FontSet, font: UiFont) -> egui::FontFamily {
    // Made once, as a new name allocates.
    static FAMILIES: LazyLock<[egui::FontFamily; 4]> = LazyLock::new(|| {
        [REGULAR, MEDIUM, BOLD, ITALIC].map(|name| egui::FontFamily::Name(name.into()))
    });
    let project = match set {
        FontSet::Bundled => None,
        FontSet::Project => project_fonts(),
    };
    let project = project.as_ref().map(|project| &project.families);
    let fonts = fonts.lock();
    let installed = &fonts.fonts.definitions().families;
    let family = project
        .into_iter()
        .chain([&*FAMILIES])
        .map(|families| &families[font as usize])
        .find(|family| installed.contains_key(family))
        .cloned();
    family.unwrap_or(egui::FontFamily::Proportional)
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
fn layout(fonts: &egui::text::Fonts, set: FontSet, text: &PaintText) -> Arc<egui::Galley> {
    let wrap_width = text.max_width.filter(|_| text.wrap);
    let galley = lay_out_lines(
        fonts,
        egui::FontId::new(text.font_size, family_in(fonts, set, text.font)),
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

/// Paints `text` in a font of `set`, with `transforms` around it.
pub(super) fn paint_text(
    painter: &egui::Painter,
    set: FontSet,
    text: &PaintText,
    transforms: &Transforms,
) {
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
                layout(fonts, set, text)
            } else {
                let font_size = text.font_size * text.scale;
                layout(
                    fonts,
                    set,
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
    let galley = painter.ctx().fonts(|fonts| layout(fonts, set, text));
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
        // Read in place: copying the whole atlas would take longer than all of the rest.
        let atlas = ctx.fonts(|fonts| fonts.texture_atlas());
        let (image, offset) = outlined_image(&galley, atlas.lock().image(), ppp, width, fill, edge);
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

/// The image of an outlined text: its fill over its outline, and the image's offset from the
/// text in points. Each outlined string becomes one image; no repeated text draws or guessed
/// metrics.
fn outlined_image(
    galley: &egui::Galley,
    atlas: &egui::FontImage,
    ppp: f32,
    width: f32,
    fill: UiColor,
    edge: UiColor,
) -> (egui::ColorImage, egui::Vec2) {
    let radius = (width * ppp).ceil().clamp(1.0, 16.0) as usize;
    let masks = OutlineMasks::new(galley, atlas, ppp, radius);
    // Not `f32::round`, a function call that takes most of the time in here.
    let round = |value: f32| (value + 0.5) as u8;
    let pixels = masks
        .coverage
        .iter()
        .zip(masks.dilated)
        .map(|(&inside, outside)| {
            let a = inside * fill.a as f32 / 255.0;
            let b = outside * edge.a as f32 / 255.0 * (1.0 - a);
            let alpha = a + b;
            if alpha <= 0.0 {
                return egui::Color32::TRANSPARENT;
            }
            let channel = |f: u8, e: u8| round((f as f32 * a + e as f32 * b) / alpha);
            to_egui_color(UiColor {
                r: channel(fill.r, edge.r),
                g: channel(fill.g, edge.g),
                b: channel(fill.b, edge.b),
                a: round(alpha * 255.0),
            })
        })
        .collect();
    (
        egui::ColorImage {
            size: masks.size,
            pixels,
        },
        egui::vec2(masks.start[0] as f32, masks.start[1] as f32) / ppp,
    )
}

/// How much of each pixel the glyphs of a text cover, and how much their outline does.
struct OutlineMasks {
    size: [usize; 2],
    /// Where the first pixel is, in pixels from the text.
    start: [i32; 2],
    /// The greatest coverage any glyph has in the pixel.
    coverage: Vec<f32>,
    /// The greatest `coverage` in the disc around the pixel.
    dilated: Vec<f32>,
}

impl OutlineMasks {
    /// Copies the *laid-out glyphs* of `galley` out of `atlas`, and dilates each one by `radius`
    /// pixels on its way.
    fn new(galley: &egui::Galley, atlas: &egui::FontImage, ppp: f32, radius: usize) -> Self {
        // Room around every glyph for the disc, and an empty edge for the texture's filter.
        let padding = radius as i32 + 2;
        let bounds = galley.mesh_bounds;
        let left = (bounds.min.x * ppp).floor() as i32 - padding;
        let top = (bounds.min.y * ppp).floor() as i32 - padding;
        let width = ((bounds.max.x * ppp).ceil() as i32 - left + padding).max(1) as usize;
        let height = ((bounds.max.y * ppp).ceil() as i32 - top + padding).max(1) as usize;
        let mut coverage = vec![0.0f32; width * height];
        let mut dilated = vec![0.0f32; width * height];
        let mut disc = Disc::new(radius);
        for glyph in galley.rows.iter().flat_map(|row| &row.glyphs) {
            let uv = glyph.uv_rect;
            let start = glyph.pos + uv.offset;
            let x = ((start.x * ppp).round() as i32 - left) as usize;
            let y = ((start.y * ppp).round() as i32 - top) as usize;
            let columns = usize::from(uv.min[0])..usize::from(uv.max[0]);
            for (line, atlas_line) in (uv.min[1]..uv.max[1]).enumerate() {
                let atlas_line = &atlas.pixels[usize::from(atlas_line) * atlas.size[0]..];
                let glyph_line = &atlas_line[columns.clone()];
                let index = (y + line) * width + x;
                keep_greatest(&mut coverage[index..], glyph_line);
                disc.dilate_line(&mut dilated, width, index, glyph_line);
            }
        }
        Self {
            size: [width, height],
            start: [left, top],
            coverage,
            dilated,
        }
    }
}

/// Raises each value of `into` to the one beside it in `from`.
fn keep_greatest(into: &mut [f32], from: &[f32]) {
    for (into, from) in into.iter_mut().zip(from) {
        *into = into.max(*from);
    }
}

/// A disc of pixels that dilates coverage a line at a time. The disc is a stack of lines, so a
/// line of a glyph goes into each line above and below it, spread sideways as far as the disc is
/// wide there.
struct Disc {
    /// How far the disc reaches to each side, by the distance from its middle line.
    reach: Vec<usize>,
    /// The line spread as far as it is so far, and room for the next step.
    spread: Vec<f32>,
    wider: Vec<f32>,
}

impl Disc {
    fn new(radius: usize) -> Self {
        let reach = |distance: usize| (radius * radius - distance * distance).isqrt();
        Self {
            reach: (0..=radius).map(reach).collect(),
            spread: Vec::new(),
            wider: Vec::new(),
        }
    }

    /// Dilates `line`, which starts at `index` of a mask, into `mask`, whose lines are `width`
    /// wide.
    fn dilate_line(&mut self, mask: &mut [f32], width: usize, index: usize, line: &[f32]) {
        // The radius and one more, which stays empty.
        let margin = self.reach.len();
        for buffer in [&mut self.spread, &mut self.wider] {
            buffer.clear();
            buffer.resize(line.len() + 2 * margin, 0.0);
        }
        self.spread[margin..][..line.len()].copy_from_slice(line);
        let start = index - margin;
        let mut spread_by = 0;
        for (distance, &reach) in self.reach.iter().enumerate().rev() {
            while spread_by < reach {
                let neighbours = self.spread.windows(3);
                for (wider, near) in self.wider[1..].iter_mut().zip(neighbours) {
                    *wider = near[0].max(near[1]).max(near[2]);
                }
                std::mem::swap(&mut self.spread, &mut self.wider);
                spread_by += 1;
            }
            keep_greatest(&mut mask[start - distance * width..], &self.spread);
            keep_greatest(&mut mask[start + distance * width..], &self.spread);
        }
    }
}

/// A text field's text laid out on one line, with positions in points from
/// its left end.
pub(crate) struct TextLine {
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
}

impl MeasuredLine for TextLine {
    fn position(&self, index: usize) -> f32 {
        let cursor = egui::text::CCursor::new(index);
        self.galley.pos_from_ccursor(cursor).min.x
    }

    fn index_at(&self, x: f32) -> usize {
        self.galley.rows.first().map_or(0, |row| row.char_at(x))
    }

    fn width(&self) -> f32 {
        self.galley.size().x
    }

    fn caret_width(&self) -> f32 {
        self.caret_width
    }
}

/// Paints a text field's text inside its rect, over the highlight of its
/// selection, and the caret as a thin bar, with `transforms` around them.
pub(super) fn paint_text_field(
    painter: &egui::Painter,
    set: FontSet,
    field: &TextFieldText,
    transforms: &Transforms,
) {
    let line = painter.ctx().fonts(|fonts| {
        let font = egui::FontId::new(field.font_size, family_in(fonts, set, field.font));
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
        origin + egui::vec2(field.indent, 0.0),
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
