//! The picture in the viewport: a small arena drawn with flat blocks, trees and
//! a tank. It is no 3D scene.

use calyx_ui::{
    custom_paint, Border, CornerRadius, Element, PaintCommand, UiColor, UiPoint, UiRect, UiSize,
};

const INK: UiColor = UiColor::rgba(42, 43, 38, 255);
const INK_WIDTH: f32 = 1.6;
const GRASS: UiColor = UiColor::rgba(165, 193, 118, 255);
const ROAD: UiColor = UiColor::rgba(226, 205, 156, 255);
const SHADOW: UiColor = UiColor::rgba(110, 138, 76, 255);

/// The colors of a block: its top, its left side and its right side.
type Sides = [UiColor; 3];

/// The corners of the top of a block, from the farthest one to the right.
type Corners = [(f32, f32); 4];

const fn rgb(red: u8, green: u8, blue: u8) -> UiColor {
    UiColor::rgba(red, green, blue, 255)
}

const PAINTED_WOOD: Sides = [rgb(255, 248, 226), rgb(210, 202, 184), rgb(167, 161, 147)];
const CRATE: Sides = [rgb(226, 174, 105), rgb(184, 142, 86), rgb(147, 113, 68)];
const RED_CRATE: Sides = [rgb(217, 85, 65), rgb(176, 69, 53), rgb(140, 55, 42)];
const TRACKS: Sides = [rgb(79, 83, 76), rgb(65, 67, 62), rgb(51, 53, 49)];
const HULL: Sides = [rgb(84, 154, 214), rgb(68, 125, 175), rgb(54, 100, 139)];
const TURRET: Sides = [rgb(98, 169, 231), rgb(80, 138, 188), rgb(63, 109, 149)];

/// The size the picture is drawn in.
const SIZE: UiSize = UiSize::new(1400.0, 800.0);
/// The part of it around the tank.
const TANK: UiRect = UiRect {
    min: UiPoint::new(530.0, 200.0),
    max: UiPoint::new(850.0, 445.0),
};

/// What the viewport shows.
#[derive(Clone, Copy, Default)]
pub struct Shown {
    pub hides_tank: bool,
    pub hides_trees: bool,
    pub hides_crates: bool,
    pub hides_fence: bool,
    /// Where the arrows that move an object are.
    pub arrows: Option<UiPoint>,
    /// How far the tank has driven down the road, from 0 to 1.
    pub driven: f32,
}

/// The arena, which fills its element and is cut at two of its sides.
pub fn arena(shown: Shown) -> Element {
    custom_paint(move |rect| {
        let scale = (rect.width() / SIZE.width).max(rect.height() / SIZE.height);
        let mut picture = Picture::new(rect, scale, UiPoint::new(700.0, 400.0));
        picture.arena(shown);
        picture.commands
    })
    .background(GRASS)
    .clip(true)
}

/// The arena from above, with a dot for each of the `players` at a place from 0
/// to 1.
pub fn map(players: Vec<(UiPoint, UiColor)>) -> Element {
    custom_paint(move |rect| {
        let place = |x: f32, y: f32| {
            UiPoint::new(
                rect.min.x + x * rect.width(),
                rect.min.y + y * rect.height(),
            )
        };
        let road = [(0.0, 0.1), (0.0, 0.32), (1.0, 0.92), (1.0, 0.7)];
        let side_road = [(0.44, 0.4), (0.58, 0.48), (0.98, 0.0), (0.84, 0.0)];
        let mut commands: Vec<_> = [road, side_road]
            .into_iter()
            .map(|corners| PaintCommand::FillPolygon {
                points: corners.map(|(x, y)| place(x, y)).into(),
                color: ROAD,
            })
            .collect();
        let radius = rect.height() * 0.045;
        for (at, color) in &players {
            let middle = place(at.x, at.y);
            let min = UiPoint::new(middle.x - radius, middle.y - radius);
            let rect = UiRect::from_min_size(min, UiSize::new(2.0 * radius, 2.0 * radius));
            let radius = CornerRadius::all(radius);
            commands.extend([
                PaintCommand::FillRect {
                    rect,
                    color: *color,
                    radius,
                },
                PaintCommand::StrokeRect {
                    rect,
                    border: Border::solid(INK, 1.0),
                    radius,
                },
            ]);
        }
        commands
    })
    .background(GRASS)
    .clip(true)
}

/// The tank alone, as large as fits.
pub fn tank() -> Element {
    custom_paint(|rect| {
        let scale = (rect.width() / TANK.width()).min(rect.height() / TANK.height());
        let mut picture = Picture::new(rect, scale, TANK.center());
        picture.tank(0.0, 0.0);
        picture.commands
    })
}

/// A ball of a material, darker at its lower edge.
pub fn ball(color: UiColor) -> Element {
    custom_paint(move |rect| {
        let mut picture = Picture::new(rect, rect.height() / 56.0, UiPoint::new(28.0, 28.0));
        picture.circle(28.0, 28.0, 21.0, color);
        // Between the edge of the ball and a flatter curve above it.
        const STEPS: u32 = 14;
        let mut points = Vec::new();
        for step in 0..=STEPS {
            let angle = std::f32::consts::PI * step as f32 / STEPS as f32;
            let (sin, cos) = angle.sin_cos();
            let depth = 4.5 * sin;
            points.push(picture.at(28.0 + 20.5 * cos, 28.0 + 20.5 * sin));
            points.push(picture.at(28.0 + 20.5 * cos, 28.0 + 20.5 * sin - depth));
        }
        let indices = (0..STEPS * 2).flat_map(|first| [first, first + 1, first + 2]);
        picture.commands.push(PaintCommand::FillTriangleMesh {
            points,
            indices: indices.collect(),
            color: color.lerp(INK, 0.35),
        });
        picture.commands
    })
}

struct Picture {
    commands: Vec<PaintCommand>,
    /// How large a unit of the picture is in its element.
    scale: f32,
    origin: UiPoint,
}

impl Picture {
    /// A picture with its point `center` in the middle of `rect`.
    fn new(rect: UiRect, scale: f32, center: UiPoint) -> Self {
        let middle = rect.center();
        Self {
            commands: Vec::new(),
            scale,
            origin: UiPoint::new(middle.x - center.x * scale, middle.y - center.y * scale),
        }
    }

    fn at(&self, x: f32, y: f32) -> UiPoint {
        UiPoint::new(
            self.origin.x + x * self.scale,
            self.origin.y + y * self.scale,
        )
    }

    fn line(&mut self, start: UiPoint, end: UiPoint, color: UiColor, width: f32) {
        self.commands.push(PaintCommand::Line {
            start,
            end,
            color,
            width: width * self.scale,
        });
    }

    fn polygon(&mut self, corners: &[(f32, f32)], color: UiColor, edge: Option<UiColor>) {
        let points: Vec<_> = corners.iter().map(|&(x, y)| self.at(x, y)).collect();
        self.commands.push(PaintCommand::FillPolygon {
            points: points.clone(),
            color,
        });
        if let Some(edge) = edge {
            for (index, start) in points.iter().enumerate() {
                let end = points[(index + 1) % points.len()];
                self.line(*start, end, edge, INK_WIDTH);
            }
        }
    }

    fn circle(&mut self, x: f32, y: f32, radius: f32, color: UiColor) {
        let (min, side) = (self.at(x - radius, y - radius), 2.0 * radius * self.scale);
        let rect = UiRect::from_min_size(min, UiSize::new(side, side));
        let radius = CornerRadius::all(side * 0.5);
        self.commands.extend([
            PaintCommand::FillRect {
                rect,
                color,
                radius,
            },
            PaintCommand::StrokeRect {
                rect,
                border: Border::solid(INK, INK_WIDTH * self.scale),
                radius,
            },
        ]);
    }

    fn shadow(&mut self, x: f32, y: f32, width: f32, height: f32) {
        const CORNERS: usize = 32;
        let corner = |index: usize| {
            let angle = index as f32 / CORNERS as f32 * std::f32::consts::TAU;
            (x + width * angle.cos(), y + height * angle.sin())
        };
        let corners: Vec<_> = (0..CORNERS).map(corner).collect();
        self.polygon(&corners, SHADOW, None);
    }

    /// A block by its top and its height.
    fn block(&mut self, top: Corners, height: f32, colors: Sides) {
        let [_, right, near, left] = top;
        let down = |(x, y): (f32, f32)| (x, y + height);
        self.polygon(&top, colors[0], Some(INK));
        self.polygon(&[left, near, down(near), down(left)], colors[1], Some(INK));
        self.polygon(
            &[right, near, down(near), down(right)],
            colors[2],
            Some(INK),
        );
    }

    /// A cube by the middle of its top.
    fn cube(&mut self, x: f32, y: f32, size: f32, colors: Sides) {
        let (wide, deep) = (44.5 * size, 25.0 * size);
        let top = [(x, y - deep), (x + wide, y), (x, y + deep), (x - wide, y)];
        self.block(top, 43.0 * size, colors);
    }

    /// Posts and the rails between them, from the farthest post.
    fn fence(&mut self, x: f32, y: f32, posts: usize) {
        for post in 0..posts {
            let (x, y) = (x + post as f32 * 68.0, y + post as f32 * 38.0);
            let post = [
                (x, y),
                (x + 8.0, y + 5.0),
                (x, y + 10.0),
                (x - 9.0, y + 5.0),
            ];
            self.block(post, 36.0, PAINTED_WOOD);
            let rail = [
                (x, y + 12.0),
                (x + 64.0, y + 48.0),
                (x + 60.0, y + 51.0),
                (x - 4.0, y + 15.0),
            ];
            self.block(rail, 7.5, PAINTED_WOOD);
        }
    }

    /// A tree by the foot of its trunk.
    fn tree(&mut self, x: f32, y: f32, size: f32) {
        self.shadow(x + 14.0 * size, y + 3.0, 40.0 * size, 20.0 * size);
        let trunk = [(-6.0, 0.0), (-4.0, -46.0), (4.0, -46.0), (6.0, 0.0)];
        let trunk = trunk.map(|(dx, dy)| (x + dx * size, y + dy * size));
        self.polygon(&trunk, rgb(138, 98, 68), Some(INK));
        for (dx, dy, radius, color) in [
            (-17.0, -54.0, 22.0, rgb(95, 145, 80)),
            (17.0, -57.0, 23.0, rgb(87, 135, 72)),
            (0.0, -79.0, 26.0, rgb(116, 168, 93)),
        ] {
            self.circle(x + dx * size, y + dy * size, radius * size, color);
        }
    }

    fn tank(&mut self, dx: f32, dy: f32) {
        let parts: [(Corners, f32, Sides); 5] = [
            (
                [
                    (659.0, 248.0),
                    (826.0, 341.0),
                    (799.0, 357.0),
                    (632.0, 263.0),
                ],
                32.0,
                TRACKS,
            ),
            (
                [
                    (567.0, 300.0),
                    (734.0, 393.0),
                    (707.0, 408.0),
                    (540.0, 315.0),
                ],
                32.0,
                TRACKS,
            ),
            (
                [
                    (652.0, 242.0),
                    (805.0, 327.0),
                    (714.0, 378.0),
                    (561.0, 293.0),
                ],
                26.0,
                HULL,
            ),
            (
                [
                    (661.0, 240.0),
                    (739.0, 284.0),
                    (685.0, 314.0),
                    (606.0, 271.0),
                ],
                27.0,
                TURRET,
            ),
            (
                [
                    (718.0, 301.0),
                    (837.0, 368.0),
                    (825.0, 374.0),
                    (706.0, 308.0),
                ],
                11.0,
                TRACKS,
            ),
        ];
        for (top, height, colors) in parts {
            self.block(top.map(|(x, y)| (x + dx, y + dy)), height, colors);
        }
    }

    /// An arrow with its head at the second point.
    fn arrow(&mut self, from: UiPoint, dx: f32, dy: f32, color: UiColor) {
        let length = dx.hypot(dy);
        let (along, across) = ((dx / length, dy / length), (-dy / length, dx / length));
        let tip = (from.x + dx, from.y + dy);
        let back = (tip.0 - along.0 * 14.0, tip.1 - along.1 * 14.0);
        let (start, end) = (self.at(from.x, from.y), self.at(back.0, back.1));
        self.line(start, end, color, 4.0);
        let side = |way: f32| (back.0 + across.0 * way, back.1 + across.1 * way);
        self.polygon(&[tip, side(8.0), side(-8.0)], color, None);
    }

    fn arena(&mut self, shown: Shown) {
        let road = [
            (-259.0, -274.0),
            (1781.0, 866.0),
            (1598.0, 968.0),
            (-442.0, -172.0),
        ];
        self.polygon(&road, ROAD, Some(rgb(205, 182, 129)));
        let side_road = [
            (1414.0, -411.0),
            (1550.0, -335.0),
            (591.0, 201.0),
            (455.0, 125.0),
        ];
        self.polygon(&side_road, ROAD, None);
        if !shown.hides_fence {
            self.fence(333.0, -33.0, 2);
            self.fence(741.0, 195.0, 11);
        }
        if !shown.hides_trees {
            for (x, y, size) in [
                (734.0, -145.0, 1.0),
                (496.0, -50.0, 1.1),
                (972.0, 102.0, 1.0),
                (1482.0, 235.0, 1.0),
                (938.0, 235.0, 0.9),
                (1176.0, 254.0, 1.15),
                (1278.0, 387.0, 0.95),
                (1346.0, 501.0, 1.1),
            ] {
                self.tree(x, y, size);
            }
        }
        if !shown.hides_crates {
            self.shadow(968.0, 466.0, 48.0, 24.0);
            for (x, y) in [(958.0, 395.0), (1003.0, 427.0), (979.0, 367.0)] {
                self.cube(x, y, 1.0, CRATE);
            }
        }
        // It drives the way the road goes.
        let (dx, dy) = (shown.driven * 340.0, shown.driven * 190.0);
        if !shown.hides_tank {
            self.shadow(723.0 + dx, 371.0 + dy, 105.0, 46.0);
            self.tank(dx, dy);
        }
        if !shown.hides_trees {
            for (x, y, size) in [
                (-14.0, 159.0, 1.0),
                (156.0, 292.0, 1.2),
                (292.0, 520.0, 1.0),
                (496.0, 558.0, 1.25),
                (836.0, 634.0, 1.05),
                (870.0, 767.0, 1.2),
            ] {
                self.tree(x, y, size);
            }
        }
        if !shown.hides_crates {
            self.shadow(311.0, 316.0, 44.0, 22.0);
            self.cube(306.0, 266.0, 1.0, CRATE);
            self.cube(363.0, 305.0, 0.84, RED_CRATE);
        }
        if let Some(from) = shown.arrows {
            let from = UiPoint::new(from.x + dx, from.y + dy);
            self.arrow(from, 125.0, 69.0, rgb(228, 87, 61));
            self.arrow(from, 128.0, -72.0, rgb(62, 123, 224));
            self.arrow(from, 0.0, -115.0, rgb(76, 158, 63));
        }
    }
}
