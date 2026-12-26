//! Prints how long one HUD frame takes on the CPU, for HUDs of 50, 500 and
//! 2000 elements, for lists of 100 and 10,000 rows, and for a combobox with 5000
//! options, and how long it takes to paint new outlined numbers. It opens no window
//! and shows nothing.
//!
//! ```text
//! cargo run --release -p calyx_ui_egui --example hud_benchmark
//! ```
//!
//! Compare numbers only between runs on the same machine, and keep [`hud`]
//! building the same tree when the API it is written with changes.

use std::hint::black_box;
use std::time::{Duration, Instant};

use calyx_ui::{
    button, collect_paint_commands, column, image, layout_tree, row, stack, text, Anchor, Border,
    Combobox, CornerRadius, EdgeInsets, Element, LayoutNode, List, ListOption, ListRow, OptionList,
    PaintText, PointerEvents, StylePatch, TextOutline, Theme, UiBackend, UiColor, UiContext,
    UiFont, UiInput, UiKeyboardEvent, UiLength, UiPoint, UiRect, UiRuntime, UiSize,
};
use calyx_ui_egui::{standalone_ui_context, EguiUiBackend};

const ELEMENT_COUNTS: [usize; 3] = [50, 500, 2000];
const WARM_UP_FRAMES: usize = 100;
const TIMED_FRAMES: usize = 1000;

/// The rows of the two lists, of which the second may cost at most half more.
const LIST_ROWS: [usize; 2] = [100, 10_000];
const LIST_ROW_HEIGHT: f32 = 28.0;
const ROWS_IN_VIEW: usize = 36;
/// How many frames a list scrolls one way, which stays within the shorter one.
const LIST_FRAMES_ONE_WAY: usize = 20;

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
    println!("  build   making the element tree");
    println!("  frame   UiRuntime::frame: layout, input, style transitions and paint commands");
    println!("  total   build + frame of the same frame");
    println!("  layout  one layout_tree call, timed on its own");
    println!("  paint   one collect_paint_commands call, timed on its own");
    println!("  free    freeing the element tree");
    println!();
    println!("Layout and paint are also inside frame, which may run the layout more than once.");
    println!("Input and style transitions are not timed on their own: only frame runs them.");
    println!("Drawing the paint commands is not timed.");
    println!();
    println!(
        "{:>8} {:>9} {:>9} {:>9} {:>9} {:>9} {:>9}",
        "elements", "build", "frame", "total", "layout", "paint", "free"
    );
    for elements in ELEMENT_COUNTS {
        let times = measure(elements);
        println!(
            "{elements:>8} {:>9.1} {:>9.1} {:>9.1} {:>9.1} {:>9.1} {:>9.1}",
            median_micros(times.build),
            median_micros(times.frame),
            median_micros(times.total),
            median_micros(times.layout),
            median_micros(times.paint),
            median_micros(times.free),
        );
    }

    println!();
    println!(
        "Median CPU time of build + frame for a list of which {ROWS_IN_VIEW} rows are in view."
    );
    println!("The lists take turns frame by frame, so that both run under the same load.");
    println!();
    println!("{:>8} {:>9} {:>9}", "rows", "resting", "scrolling");
    let resting = measure_lists(0.0).map(median_micros);
    let scrolling = measure_lists(-3.0 * LIST_ROW_HEIGHT).map(median_micros);
    for (index, rows) in LIST_ROWS.into_iter().enumerate() {
        println!(
            "{rows:>8} {:>9.1} {:>9.1}",
            resting[index], scrolling[index]
        );
    }
    let ratio = |times: [f64; 2]| times[1] / times[0];
    println!(
        "{:>8} {:>9.2} {:>9.2}",
        "ratio",
        ratio(resting),
        ratio(scrolling)
    );
    print_options();
    print_outlined_numbers();
}

/// The time of building and running each frame of the two lists, which the wheel
/// moves by `scroll` points in each frame, back and forth.
fn measure_lists(scroll: f32) -> [Vec<Duration>; 2] {
    let viewport = UiRect::from_min_size(UiPoint::ZERO, VIEW);
    let theme = Theme::default();
    let ui = standalone_ui_context();
    let names = LIST_ROWS.map(|rows| (0..rows).map(|row| format!("Object {row}")).collect());
    let names: [Vec<String>; 2] = names;
    let mut runtimes = [UiRuntime::default(), UiRuntime::default()];
    let mut times = [Vec::new(), Vec::new()];
    for index in 0..WARM_UP_FRAMES + TIMED_FRAMES {
        let back = index / LIST_FRAMES_ONE_WAY % 2 == 1;
        for ((names, runtime), times) in names.iter().zip(&mut runtimes).zip(&mut times) {
            let input = UiInput {
                pointer_position: Some(POINTER),
                delta_time: 1.0 / 60.0,
                scroll: if back { -scroll } else { scroll },
                ..Default::default()
            };
            let start = Instant::now();
            let frame = runtime.build_frame(&ui, viewport, input, &theme, |ui| list(ui, names));
            let taken = start.elapsed();
            black_box(&frame);
            if index >= WARM_UP_FRAMES {
                times.push(taken);
            }
        }
    }
    times
}

/// A list with a row for each name: an icon, the name and a button.
fn list(ui: &UiContext, names: &[String]) -> Element {
    List::new("list", LIST_ROW_HEIGHT, names.len())
        .build(ui, |index| {
            let icon = image("icon")
                .width(UiLength::Px(16.0))
                .height(UiLength::Px(16.0));
            ListRow::new(text(&names[index]))
                .leading(icon)
                .trailing(button("Show").id(format!("show-{index}")))
                .build()
                .id(format!("row-{index}"))
        })
        .width(UiLength::Px(400.0))
        .height(UiLength::Px(ROWS_IN_VIEW as f32 * LIST_ROW_HEIGHT))
}

const OPTIONS: usize = 5000;
/// How many times the list of options is opened.
const TIMED_OPENINGS: usize = 100;
/// What the player types, a letter in each frame. The first two are in every label.
const TYPED: [&str; 4] = ["e", "_", "4", "2"];

/// Times opening a combobox with many options, resting there and typing.
fn print_options() {
    println!();
    println!("Median CPU time of build + frame for a combobox with {OPTIONS} options, in");
    println!("microseconds, over {TIMED_OPENINGS} openings.");
    println!();
    let mut times: [Vec<Duration>; 3 + TYPED.len()] = Default::default();
    let ui = standalone_ui_context();
    for _ in 0..TIMED_OPENINGS {
        let steps = open_and_type(&ui);
        for (times, step) in times.iter_mut().zip(steps) {
            times.push(step);
        }
    }
    let typing = TYPED.map(|letter| format!("type {letter}"));
    let names = ["closed", "opening", "open"].map(str::to_owned);
    for (name, times) in names.into_iter().chain(typing).zip(times) {
        println!("{name:>8} {:>9.1}", median_micros(times));
    }
}

/// The time of each step: a frame with the list closed, the one it opens in, one in
/// which it rests, and one for each letter.
fn open_and_type(ui: &UiContext) -> [Duration; 3 + TYPED.len()] {
    let viewport = UiRect::from_min_size(UiPoint::ZERO, VIEW);
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut frame = |open: bool, letter: Option<&str>| {
        let typed = letter.map(|letter| UiKeyboardEvent::Text(letter.to_owned()));
        let input = UiInput {
            keyboard: typed.into_iter().collect(),
            delta_time: 1.0 / 60.0,
            ..Default::default()
        };
        let start = Instant::now();
        let frame = runtime.build_frame(ui, viewport, input, &theme, |ui| {
            let list = open.then(|| {
                let option = |index: usize| {
                    ListOption::new(index.to_string(), format!("texture_{index:04}"))
                        .hint("game/textures")
                };
                OptionList::new("textures")
                    .options((0..OPTIONS).map(option))
                    .chosen(["2500"])
                    .build(ui)
            });
            let button = Combobox::new("texture", "texture_2500").build();
            stack().child(button.width(UiLength::Px(200.0)).children(list))
        });
        let taken = start.elapsed();
        black_box(frame);
        taken
    };
    let resting = [frame(false, None), frame(true, None), frame(true, None)];
    let typing = TYPED.map(|letter| frame(true, Some(letter)));
    let mut steps = [Duration::ZERO; 3 + TYPED.len()];
    for (step, time) in steps.iter_mut().zip(resting.into_iter().chain(typing)) {
        *step = time;
    }
    steps
}

/// How many outlined numbers each frame shows.
const NUMBERS: usize = 10;
const TIMED_NUMBER_FRAMES: usize = 300;
/// The side of the largest texture most desktop GPUs give wgpu. It is also how wide egui makes
/// its font atlas.
const MAX_TEXTURE_SIDE: usize = 8192;
/// The font sizes of a HUD, whose letters are in the font atlas too.
const HUD_FONT_SIZES: [f32; 6] = [12.0, 14.0, 18.0, 24.0, 28.0, 40.0];

/// Times painting outlined numbers, such as those that show damage: in a frame that shows new
/// ones, and in the next one, which shows them again.
fn print_outlined_numbers() {
    let ctx = egui::Context::default();
    let paint = |texts: &[PaintText]| {
        let input = egui::RawInput {
            max_texture_side: Some(MAX_TEXTURE_SIDE),
            ..Default::default()
        };
        let mut taken = Duration::ZERO;
        let output = ctx.run(input, |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            let mut backend = EguiUiBackend::new(&painter);
            let start = Instant::now();
            for text in texts {
                backend.draw_text(text);
            }
            taken = start.elapsed();
        });
        black_box(output);
        taken
    };
    // The fonts are ready from the second frame on.
    paint(&[]);
    paint(&hud_letters());
    let mut times = [Vec::new(), Vec::new()];
    for index in 0..WARM_UP_FRAMES + TIMED_NUMBER_FRAMES {
        let first = index * NUMBERS;
        let numbers: Vec<_> = (first..first + NUMBERS).map(outlined_number).collect();
        for times in &mut times {
            let taken = paint(&numbers);
            if index >= WARM_UP_FRAMES {
                times.push(taken);
            }
        }
    }
    let [width, height] = ctx.fonts(|fonts| fonts.font_image_size());
    println!();
    println!("Median CPU time of painting {NUMBERS} outlined numbers, in microseconds, over");
    println!("{TIMED_NUMBER_FRAMES} frames, without the upload to the GPU. The font atlas has {width} x {height} pixels.");
    println!();
    for (name, times) in ["new", "again"].into_iter().zip(times) {
        println!("{name:>8} {:>9.1}", median_micros(times));
    }
}

fn outlined_number(number: usize) -> PaintText {
    PaintText {
        outline: TextOutline::solid(UiColor::BLACK, 3.0),
        ..plain_text(format!("-{}", 1000 + number), UiFont::BoldItalic, 28.0)
    }
}

/// Every letter of a HUD in all of its sizes.
fn hud_letters() -> Vec<PaintText> {
    let letters: String = (' '..='~').collect();
    let fonts = [UiFont::Regular, UiFont::Bold];
    let texts = fonts.into_iter().flat_map(|font| {
        let letters = &letters;
        HUD_FONT_SIZES.map(|size| plain_text(letters.clone(), font, size))
    });
    texts.collect()
}

fn plain_text(text: String, font: UiFont, font_size: f32) -> PaintText {
    PaintText {
        position: UiPoint::new(960.0, 540.0),
        text,
        font,
        font_size,
        scale: 1.0,
        color: UiColor::rgba(255, 214, 90, 255),
        anchor: Anchor::Center,
        max_width: None,
        wrap: false,
        outline: TextOutline::none(),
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
    free: Vec<Duration>,
}

fn measure(elements: usize) -> Times {
    let viewport = UiRect::from_min_size(UiPoint::new(0.0, 0.0), VIEW);
    let theme = Theme::default();
    let input = UiInput {
        pointer_position: Some(POINTER),
        delta_time: 1.0 / 60.0,
        ..Default::default()
    };
    let ui = standalone_ui_context();
    let mut runtime = UiRuntime::default();
    let mut times = Times::default();

    for index in 0..WARM_UP_FRAMES + TIMED_FRAMES {
        let input = input.clone();

        let start = Instant::now();
        let root = hud(elements);
        let built = Instant::now();
        let frame = black_box(runtime.frame(&root, &ui, viewport, input, &theme));
        let framed = Instant::now();

        let layout_start = Instant::now();
        let layout = black_box(layout_tree(&root, &ui, viewport, &theme, &runtime.state));
        let laid_out = Instant::now();
        let commands = black_box(collect_paint_commands(&root, &layout, viewport));
        let painted = Instant::now();

        if index == 0 {
            assert_eq!(count(&layout), elements);
            assert!(frame.hovered(HOVERED_BUTTON), "the pointer misses");
            assert_eq!(commands, frame.paint_commands);
        }
        let free_start = Instant::now();
        drop(black_box(root));
        let freed = Instant::now();

        if index >= WARM_UP_FRAMES {
            times.free.push(freed - free_start);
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
fn hud(elements: usize) -> Element {
    assert_eq!(elements % ELEMENTS_PER_PANEL, 0);
    let panels: Vec<_> = (0..elements / ELEMENTS_PER_PANEL).map(panel).collect();
    stack()
        .width(UiLength::Px(VIEW.width))
        .height(UiLength::Px(VIEW.height))
        .pointer_events(PointerEvents::None)
        .children(panels)
}

fn panel(index: usize) -> Element {
    let title = (index > 0).then(|| text(format!("Panel {index}")).style(text_style(14.0, 255)));
    let entries: Vec<_> = (0..ENTRIES_PER_PANEL)
        .map(|entry| self::entry(index, entry))
        .collect();
    let (across, down) = (index % PANELS_PER_ROW, index / PANELS_PER_ROW);
    column()
        .id(format!("panel-{index}"))
        .style(
            StylePatch::default()
                .background(UiColor::rgba(18, 22, 27, 232))
                .border(Border::solid(UiColor::rgba(92, 108, 122, 190), 1.0))
                .radius(CornerRadius::all(6.0))
                .padding(EdgeInsets::all(8.0))
                .gap(3.0),
        )
        .width(UiLength::Px(PANEL.width))
        .height(UiLength::Px(PANEL.height))
        .margin(EdgeInsets {
            top: 4.0 + down as f32 * (PANEL.height + 6.0),
            right: 0.0,
            bottom: 0.0,
            left: 4.0 + across as f32 * (PANEL.width + 6.0),
        })
        .children(title.into_iter().chain(entries))
}

fn entry(panel: usize, index: usize) -> Element {
    let id = format!("panel-{panel}-entry-{index}");
    let rank = text(format!("{}", index + 1)).style(text_style(12.0, 160));
    let name = text(format!("Player {index}")).style(text_style(11.0, 255));
    let status = text("Ready").style(text_style(8.0, 160));
    let labels = column()
        .width(UiLength::Px(92.0))
        .height(UiLength::Px(24.0))
        .pointer_events(PointerEvents::None)
        .children([name, status]);
    let button = button("Kick")
        .id(format!("{id}-button"))
        .style(
            StylePatch::default()
                .background(UiColor::rgba(94, 166, 255, 42))
                .border(Border::solid(UiColor::rgba(94, 166, 255, 245), 1.0))
                .radius(CornerRadius::all(4.0))
                .padding(EdgeInsets::symmetric(6.0, 2.0))
                .font_size(11.0),
        )
        .hover_style(StylePatch::default().background(UiColor::rgba(94, 166, 255, 92)))
        .pressed_style(StylePatch::default().background(UiColor::rgba(94, 166, 255, 145)))
        .width(UiLength::Px(40.0))
        .height(UiLength::Px(20.0));
    row()
        .id(id)
        .gap(6.0)
        .hover_style(StylePatch::default().background(UiColor::rgba(255, 255, 255, 24)))
        .width(UiLength::Px(PANEL.width - 16.0))
        .height(UiLength::Px(25.0))
        .children([rank, labels, button])
}

fn text_style(font_size: f32, alpha: u8) -> StylePatch {
    StylePatch::default()
        .text_color(UiColor::rgba(238, 242, 246, alpha))
        .font_size(font_size)
        .pointer_events(PointerEvents::None)
}
