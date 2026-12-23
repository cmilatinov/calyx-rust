//! Prints how long one HUD frame takes on the CPU, for HUDs of 50, 500 and
//! 2000 elements. It opens no window and paints nothing.
//!
//! ```text
//! cargo run --release -p calyx_engine --example hud_benchmark
//! ```
//!
//! Compare numbers only between runs on the same machine, and keep [`hud`]
//! building the same tree when the API it is written with changes.

use std::hint::black_box;
use std::time::{Duration, Instant};

use calyx_engine::ui::{
    collect_paint_commands, layout_tree, Border, CornerRadius, EdgeInsets, LayoutNode,
    PointerEvents, StylePatch, Theme, UiArena, UiColor, UiInput, UiLength, UiNodeHandle, UiPoint,
    UiRect, UiRuntime, UiSize,
};

const ELEMENT_COUNTS: [usize; 3] = [50, 500, 2000];
const WARM_UP_FRAMES: usize = 100;
const TIMED_FRAMES: usize = 1000;

const VIEW: UiSize = UiSize::new(1920.0, 1080.0);
const ELEMENTS_PER_PANEL: usize = 50;
const ENTRIES_PER_PANEL: usize = 8;
const PANELS_PER_ROW: usize = 10;
const PANEL: UiSize = UiSize::new(184.0, 262.0);
/// Inside the button of the first panel's first entry.
const POINTER: UiPoint = UiPoint::new(140.0, 22.0);
const HOVERED_BUTTON: &str = "panel-0-entry-0-button";

fn main() {
    println!("Median CPU time of a HUD frame, in microseconds, over {TIMED_FRAMES} frames.");
    println!("The pointer rests on a button and nothing else changes.");
    println!();
    println!("  build   making the element tree in a new arena");
    println!("  frame   UiRuntime::frame: layout, input, style transitions and paint commands");
    println!("  total   build + frame of the same frame");
    println!("  layout  one layout_tree call, timed on its own");
    println!("  paint   one collect_paint_commands call, timed on its own");
    println!();
    println!("Layout and paint are also inside frame, which may run the layout more than once.");
    println!("Input and style transitions are not timed on their own: only frame runs them.");
    println!("Freeing the tree and drawing the paint commands are not timed.");
    println!();
    println!(
        "{:>8} {:>9} {:>9} {:>9} {:>9} {:>9}",
        "elements", "build", "frame", "total", "layout", "paint"
    );
    for elements in ELEMENT_COUNTS {
        let times = measure(elements);
        println!(
            "{elements:>8} {:>9.1} {:>9.1} {:>9.1} {:>9.1} {:>9.1}",
            median_micros(times.build),
            median_micros(times.frame),
            median_micros(times.total),
            median_micros(times.layout),
            median_micros(times.paint),
        );
    }
}

/// One entry per timed frame.
#[derive(Default)]
struct Times {
    build: Vec<Duration>,
    frame: Vec<Duration>,
    total: Vec<Duration>,
    layout: Vec<Duration>,
    paint: Vec<Duration>,
}

fn measure(elements: usize) -> Times {
    let viewport = UiRect::from_min_size(UiPoint::new(0.0, 0.0), VIEW);
    let theme = Theme::default();
    let input = UiInput {
        pointer_position: Some(POINTER),
        delta_time: 1.0 / 60.0,
        ..Default::default()
    };
    let mut runtime = UiRuntime::default();
    let mut times = Times::default();

    for index in 0..WARM_UP_FRAMES + TIMED_FRAMES {
        let input = input.clone();

        let start = Instant::now();
        // The scene HUD makes a new arena every frame too.
        let mut arena = UiArena::default();
        let root = hud(&mut arena, elements);
        let built = Instant::now();
        let frame = black_box(runtime.frame(&arena, root, viewport, input, &theme));
        let framed = Instant::now();

        let layout_start = Instant::now();
        let layout = black_box(layout_tree(
            &arena,
            root,
            viewport,
            &theme,
            &runtime.styles,
            &runtime.state,
        ));
        let laid_out = Instant::now();
        let commands = black_box(collect_paint_commands(&arena, &layout));
        let painted = Instant::now();

        if index == 0 {
            assert_eq!(count(&layout), elements);
            assert!(frame.hovered(HOVERED_BUTTON), "the pointer misses");
            assert_eq!(commands, frame.paint_commands);
        }
        if index >= WARM_UP_FRAMES {
            times.build.push(built - start);
            times.frame.push(framed - built);
            times.total.push(framed - start);
            times.layout.push(laid_out - layout_start);
            times.paint.push(painted - laid_out);
        }
    }
    times
}

fn median_micros(mut times: Vec<Duration>) -> f64 {
    times.sort_unstable();
    times[times.len() / 2].as_secs_f64() * 1e6
}

fn count(node: &LayoutNode) -> usize {
    1 + node.children.iter().map(count).sum::<usize>()
}

/// A HUD of exactly `elements` elements, a multiple of 50:
///
/// ```text
/// stack                          the view, 1 element
///   column x (elements / 50)     a panel with an id, a fill and a border,
///                                placed ten to a row by its margin
///     text                       its title, left out of the first panel
///                                to make room for the stack
///     row x 8                    an entry with an id and a hover style
///       text                     a rank
///       column
///         text                   a name
///         text                   a status
///       button                   with an id, a hover and a pressed style
/// ```
///
/// Every element but the texts has an explicit size, so the tree does not
/// depend on how containers size themselves.
fn hud(ui: &mut UiArena, elements: usize) -> UiNodeHandle {
    assert_eq!(elements % ELEMENTS_PER_PANEL, 0);
    let panels: Vec<_> = (0..elements / ELEMENTS_PER_PANEL)
        .map(|index| panel(ui, index))
        .collect();
    ui.stack()
        .width(ui, UiLength::Px(VIEW.width))
        .height(ui, UiLength::Px(VIEW.height))
        .pointer_events(ui, PointerEvents::None)
        .children(ui, panels)
}

fn panel(ui: &mut UiArena, index: usize) -> UiNodeHandle {
    let title = (index > 0).then(|| {
        ui.text(format!("Panel {index}"))
            .style(ui, text_style(14.0, 255))
    });
    let entries: Vec<_> = (0..ENTRIES_PER_PANEL)
        .map(|entry| self::entry(ui, index, entry))
        .collect();
    let column = index % PANELS_PER_ROW;
    let row = index / PANELS_PER_ROW;
    ui.column()
        .id(ui, format!("panel-{index}"))
        .style(
            ui,
            StylePatch::default()
                .background(UiColor::rgba(18, 22, 27, 232))
                .border(Border::solid(UiColor::rgba(92, 108, 122, 190), 1.0))
                .radius(CornerRadius::all(6.0))
                .padding(EdgeInsets::all(8.0))
                .gap(3.0),
        )
        .width(ui, UiLength::Px(PANEL.width))
        .height(ui, UiLength::Px(PANEL.height))
        .margin(
            ui,
            EdgeInsets {
                top: 4.0 + row as f32 * (PANEL.height + 6.0),
                right: 0.0,
                bottom: 0.0,
                left: 4.0 + column as f32 * (PANEL.width + 6.0),
            },
        )
        .children(ui, title.into_iter().chain(entries))
}

fn entry(ui: &mut UiArena, panel: usize, index: usize) -> UiNodeHandle {
    let id = format!("panel-{panel}-entry-{index}");
    let rank = ui
        .text(format!("{}", index + 1))
        .style(ui, text_style(12.0, 160));
    let name = ui
        .text(format!("Player {index}"))
        .style(ui, text_style(11.0, 255));
    let status = ui.text("Ready").style(ui, text_style(8.0, 160));
    let labels = ui
        .column()
        .width(ui, UiLength::Px(92.0))
        .height(ui, UiLength::Px(24.0))
        .pointer_events(ui, PointerEvents::None)
        .children(ui, [name, status]);
    let button = ui
        .button("Kick")
        .id(ui, format!("{id}-button"))
        .style(
            ui,
            StylePatch::default()
                .background(UiColor::rgba(94, 166, 255, 42))
                .border(Border::solid(UiColor::rgba(94, 166, 255, 245), 1.0))
                .radius(CornerRadius::all(4.0))
                .padding(EdgeInsets::symmetric(6.0, 2.0))
                .font_size(11.0),
        )
        .hover_style(
            ui,
            StylePatch::default().background(UiColor::rgba(94, 166, 255, 92)),
        )
        .pressed_style(
            ui,
            StylePatch::default().background(UiColor::rgba(94, 166, 255, 145)),
        )
        .width(ui, UiLength::Px(40.0))
        .height(ui, UiLength::Px(20.0));
    ui.row()
        .id(ui, id)
        .gap(ui, 6.0)
        .hover_style(
            ui,
            StylePatch::default().background(UiColor::rgba(255, 255, 255, 24)),
        )
        .width(ui, UiLength::Px(PANEL.width - 16.0))
        .height(ui, UiLength::Px(25.0))
        .children(ui, [rank, labels, button])
}

fn text_style(font_size: f32, alpha: u8) -> StylePatch {
    StylePatch::default()
        .text_color(UiColor::rgba(238, 242, 246, alpha))
        .font_size(font_size)
        .pointer_events(PointerEvents::None)
}
