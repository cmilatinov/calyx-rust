//! The panels that only show something: the console, the profiler and the
//! animator.

use calyx_ui::{
    column, custom_paint, progress_bar, row, sized_box, stack, text, AlignItems, Anchor, Border,
    CornerRadius, EdgeInsets, Element, PaintCommand, ScrollArea, Theme, UiColor, UiLength, UiPoint,
    UiSize,
};

use crate::design::{quiet, CONTROL_HEIGHT, TAB_STRIP};

/// The time of the first line the player causes, in seconds after midnight.
const STARTED: u32 = 12 * 3600 + 41 * 60 + 7;

pub struct Console {
    lines: Vec<(String, String)>,
}

impl Default for Console {
    fn default() -> Self {
        let lines = [
            ("12:38:54", "Opened scene arena"),
            ("12:38:54", "Project assembly loaded"),
            ("12:39:10", "User started scene simulation"),
            ("12:39:10", "Physics world ready, objects=1284"),
            ("12:39:42", "User stopped scene simulation"),
        ];
        Self {
            lines: lines.map(|(at, line)| (at.into(), line.into())).into(),
        }
    }
}

impl Console {
    pub fn log(&mut self, line: impl Into<String>) {
        let at = STARTED + 9 * self.lines.len() as u32;
        let at = format!("{:02}:{:02}:{:02}", at / 3600, at / 60 % 60, at % 60);
        self.lines.push((at, line.into()));
    }

    pub fn build(&self, theme: &Theme) -> Element {
        let lines = self.lines.iter().map(|(at, line)| {
            row().width(UiLength::Fill).gap(14.0).children([
                quiet(theme, at).flex_shrink(0.0),
                text(line).width(UiLength::Fill),
            ])
        });
        ScrollArea::new("console").build().child(
            column()
                .width(UiLength::Fill)
                .padding(EdgeInsets::symmetric(14.0, 10.0))
                .gap(theme.spacing.xs)
                .children(lines),
        )
    }
}

/// The most milliseconds the bars have room for.
const LONGEST: f32 = 3.0;
/// The milliseconds each part of a frame takes on the graphics card.
const PASSES: [(&str, f32); 5] = [
    ("Shadows", 1.4),
    ("G-buffer", 2.1),
    ("Lighting", 0.9),
    ("Post-processing", 1.2),
    ("Editor UI", 0.6),
];

pub fn profiler(theme: &Theme) -> Element {
    let rows = PASSES.map(|(name, milliseconds)| {
        let bar = progress_bar(milliseconds / LONGEST, theme.colors.primary.color)
            .background(UiColor::TRANSPARENT)
            .width(UiLength::Fill)
            .max_width(UiLength::Px(LONGEST * 70.0))
            .height(UiLength::Px(10.0))
            .radius(CornerRadius::all(3.0));
        row()
            .width(UiLength::Fill)
            .gap(theme.spacing.md)
            .align_items(AlignItems::Center)
            .children([
                quiet(theme, name)
                    .width(UiLength::Px(110.0))
                    .flex_shrink(0.0),
                text(format!("{milliseconds:.1} ms"))
                    .width(UiLength::Px(44.0))
                    .flex_shrink(0.0),
                bar,
            ])
    });
    ScrollArea::new("profiler").build().child(
        column()
            .width(UiLength::Fill)
            .padding(EdgeInsets::symmetric(14.0, 10.0))
            .gap(theme.spacing.sm)
            .children(rows),
    )
}

const GRAPH: UiSize = UiSize::new(640.0, 260.0);
const STATE: UiSize = UiSize::new(120.0, 36.0);
/// The states of the tank's animation and where their boxes are.
const STATES: [(&str, f32, f32); 4] = [
    ("Entry", 30.0, 112.0),
    ("Idle", 200.0, 112.0),
    ("Drive", 440.0, 112.0),
    ("Fire", 200.0, 200.0),
];
/// Where the arrows between them start and end.
const CHANGES: [[f32; 4]; 4] = [
    [150.0, 130.0, 200.0, 130.0],
    [320.0, 123.0, 440.0, 123.0],
    [440.0, 137.0, 320.0, 137.0],
    [260.0, 148.0, 260.0, 200.0],
];

/// The states of the tank's animation, with the one it is in marked. They get smaller
/// in a panel of a `size` that does not have room for them.
pub fn animator(theme: &Theme, is_playing: bool, size: UiSize) -> Element {
    let fit = (size.width / GRAPH.width)
        .min((size.height - TAB_STRIP) / GRAPH.height)
        .min(1.0);
    let length = |length: f32| UiLength::Px(length * fit);
    let color = theme.colors.muted.on;
    let arrows = custom_paint(move |rect| {
        let at = |x: f32, y: f32| UiPoint::new(rect.min.x + x, rect.min.y + y);
        // The view and the graph may be scaled, and the arrows with them.
        let scale = rect.width() / GRAPH.width;
        CHANGES
            .iter()
            .flat_map(|&[x0, y0, x1, y1]| arrow(at, scale, [x0, y0, x1, y1], color))
            .collect()
    })
    .width(length(GRAPH.width))
    .height(length(GRAPH.height));
    let current = if is_playing { "Drive" } else { "Idle" };
    let states = STATES.map(|(name, x, y)| {
        let (fill, edge) = if name == current {
            (
                theme.list_row.selected.background,
                theme.colors.primary.color,
            )
        } else {
            (theme.colors.muted.color, theme.tooltip.border)
        };
        row()
            .width(length(STATE.width))
            .height(length(STATE.height))
            .offset(UiPoint::new(x * fit, y * fit))
            .background(fill)
            .border(Border::solid(edge, theme.borders.thin))
            .radius(CornerRadius::all(theme.corners.md))
            .child(
                text(name)
                    .width(UiLength::Fill)
                    .height(UiLength::Fill)
                    .text_anchor(Anchor::Center),
            )
    });
    let graph = stack()
        .width(length(GRAPH.width))
        .height(length(GRAPH.height))
        .anchor(Anchor::Center)
        .child(arrows)
        .children(states);
    let height = sized_box().height(UiLength::Px(CONTROL_HEIGHT));
    stack().clip(true).children([height, graph])
}

fn arrow(
    at: impl Fn(f32, f32) -> UiPoint,
    scale: f32,
    [x0, y0, x1, y1]: [f32; 4],
    color: UiColor,
) -> [PaintCommand; 2] {
    const HEAD: f32 = 8.0;
    let length = (x1 - x0).hypot(y1 - y0);
    let (along_x, along_y) = ((x1 - x0) / length, (y1 - y0) / length);
    let (back_x, back_y) = (x1 - along_x * HEAD, y1 - along_y * HEAD);
    let point = |x: f32, y: f32| at(x * scale, y * scale);
    let side = |way: f32| point(back_x - along_y * way, back_y + along_x * way);
    [
        PaintCommand::Line {
            start: point(x0, y0),
            end: point(back_x, back_y),
            color,
            width: 1.5 * scale,
        },
        PaintCommand::FillPolygon {
            points: vec![point(x1, y1), side(4.0), side(-4.0)],
            color,
        },
    ]
}
