//! The HUD's colours, and painting in points from the view's top left.
use calyx_engine::ui::{
    Anchor, CornerRadius, PaintCommand, PaintText, TextOutline, UiColor, UiFont, UiPoint, UiRect,
    UiSize,
};

/// What cards are made of, and what is written on them.
pub(crate) const PAPER: UiColor = UiColor::rgba(245, 240, 230, 255);
pub(crate) const INK: UiColor = UiColor::rgba(35, 40, 44, 255);
/// What sets a part of a card apart, such as the player's own row.
pub(crate) const SAND: UiColor = UiColor::rgba(227, 220, 203, 255);
/// The player's side and the other one.
pub(crate) const BLUE: UiColor = UiColor::rgba(47, 102, 176, 255);
pub(crate) const RED: UiColor = UiColor::rgba(181, 54, 43, 255);
/// What is nobody's or empty.
pub(crate) const GREY: UiColor = UiColor::rgba(107, 114, 118, 255);
/// A card's part that is not back yet.
pub(crate) const WAITING: UiColor = UiColor::rgba(189, 184, 172, 255);
pub(crate) const AMBER: UiColor = UiColor::rgba(255, 198, 79, 255);
pub(crate) const SKY: UiColor = UiColor::rgba(143, 227, 255, 255);
pub(crate) const WHITE: UiColor = UiColor::WHITE;

pub(crate) struct Painter {
    pub commands: Vec<PaintCommand>,
    pub origin: UiPoint,
}

impl Painter {
    pub fn new(viewport: UiRect) -> Self {
        Self {
            commands: vec![PaintCommand::PushClip(viewport)],
            origin: viewport.min,
        }
    }

    /// A painter whose coordinates start at `origin`, with no clip.
    pub fn at(origin: UiPoint) -> Self {
        Self {
            commands: Vec::new(),
            origin,
        }
    }

    pub fn point(&self, x: f32, y: f32) -> UiPoint {
        UiPoint::new(self.origin.x + x, self.origin.y + y)
    }

    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> UiRect {
        UiRect::from_min_size(self.point(x, y), UiSize::new(w, h))
    }

    pub fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, color: UiColor, radius: f32) {
        self.fill_corners(x, y, w, h, color, CornerRadius::all(radius));
    }

    pub fn fill_corners(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: UiColor,
        radius: CornerRadius,
    ) {
        self.commands.push(PaintCommand::FillRect {
            rect: self.rect(x, y, w, h),
            color,
            radius,
        });
    }

    /// The soft shadow of a card.
    pub fn shadow(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32) {
        for (grow, alpha) in [(3.0, 0.05), (2.0, 0.08), (1.0, 0.12)] {
            self.fill(
                x - grow,
                y + 1.0 - grow,
                w + 2.0 * grow,
                h + 2.0 * grow,
                UiColor::rgba(20, 24, 20, 255).with_alpha(alpha),
                radius + grow,
            );
        }
    }

    pub fn card(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32) {
        self.shadow(x, y, w, h, radius);
        self.fill(x, y, w, h, PAPER, radius);
    }

    pub fn polygon(&mut self, points: &[(f32, f32)], color: UiColor) {
        self.commands.push(PaintCommand::FillPolygon {
            points: points.iter().map(|&(x, y)| self.point(x, y)).collect(),
            color,
        });
    }

    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), color: UiColor, width: f32) {
        self.commands.push(PaintCommand::Line {
            start: self.point(a.0, a.1),
            end: self.point(b.0, b.1),
            color,
            width,
        });
    }

    /// Text in the bold font, with an ink outline `outline` wide.
    #[allow(clippy::too_many_arguments)]
    pub fn label(
        &mut self,
        x: f32,
        y: f32,
        text: impl Into<String>,
        size: f32,
        color: UiColor,
        anchor: Anchor,
        outline: Option<f32>,
    ) {
        self.commands.push(PaintCommand::Text(PaintText {
            position: self.point(x, y),
            text: text.into(),
            font: UiFont::Bold,
            font_size: size,
            scale: 1.0,
            color,
            anchor,
            max_width: None,
            wrap: false,
            outline: outline.map_or(TextOutline::none(), |width| TextOutline {
                width,
                color: INK.with_alpha(color.a as f32 / 255.0),
            }),
        }));
    }

    pub fn middle(&mut self, x: f32, y: f32, text: impl Into<String>, size: f32, color: UiColor) {
        self.label(x, y, text, size, color, Anchor::Center, None);
    }

    pub fn gradient(&mut self, points: &[(f32, f32)], colors: &[UiColor], indices: &[u32]) {
        self.commands.push(PaintCommand::ColorMesh {
            points: points.iter().map(|&(x, y)| self.point(x, y)).collect(),
            colors: colors.to_vec(),
            indices: indices.to_vec(),
        });
    }

    pub fn circle(&mut self, x: f32, y: f32, r: f32, color: UiColor) {
        self.fill(x - r, y - r, 2.0 * r, 2.0 * r, color, r);
    }

    /// `share` of the way round a circle, clockwise from its top. Its edges
    /// fade out over a point, since the backend does not smooth meshes.
    pub fn arc(&mut self, x: f32, y: f32, r: f32, share: f32, color: UiColor, width: f32) {
        let share = share.clamp(0.0, 1.0);
        let steps = (48.0 * share).ceil() as u32;
        if steps == 0 {
            return;
        }
        let clear = color.with_alpha(0.0);
        let solid = (width * 0.5 - 0.5).max(0.0);
        let faded = width * 0.5 + 0.5;
        // From the inside out.
        let across = [
            (r - faded, clear),
            (r - solid, color),
            (r + solid, color),
            (r + faded, clear),
        ];
        let sweep = share * std::f32::consts::TAU;
        let mut stops: Vec<_> = (0..=steps)
            .map(|i| (i as f32 / steps as f32 * sweep, true))
            .collect();
        if share < 1.0 {
            // The two ends fade out as well.
            let fade = 1.0 / r.max(1.0);
            stops.insert(0, (-fade, false));
            stops.push((sweep + fade, false));
        }
        let mut points = Vec::new();
        let mut colors = Vec::new();
        let mut indices = Vec::new();
        let row = across.len() as u32;
        for (i, (angle, shown)) in (0u32..).zip(stops) {
            for (radius, color) in across {
                points.push((x + angle.sin() * radius, y - angle.cos() * radius));
                colors.push(if shown { color } else { clear });
            }
            if i > 0 {
                for band in 0..row - 1 {
                    let at = i * row + band;
                    let before = at - row;
                    indices.extend([before, before + 1, at + 1, before, at + 1, at]);
                }
            }
        }
        self.gradient(&points, &colors, &indices);
    }

    /// The icon `name` around `x`, `y`, `size` points large.
    pub fn icon(&mut self, name: &str, x: f32, y: f32, size: f32, color: UiColor) {
        let side = size * ICON_MARGIN;
        self.commands.push(PaintCommand::Image {
            rect: self.rect(x - side * 0.5, y - side * 0.5, side, side),
            texture: icon_texture(name),
            tint: color,
            radius: CornerRadius::none(),
        });
    }
}

/// How much larger an icon's texture is than the icon, whose strokes may go
/// a little past it.
pub(super) const ICON_MARGIN: f32 = 36.0 / 32.0;

pub(super) fn icon_texture(name: &str) -> String {
    format!("game/hud/{name}")
}
