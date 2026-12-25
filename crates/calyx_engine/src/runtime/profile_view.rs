//! How a profile looks: the frame graph, the times over it, the counters, the
//! slowest frames and the tree of CPU scopes and GPU passes. The editor's Profiler
//! panel and the player's overlay both show it.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use crate::profiler::counters::{BUFFER_BYTES, COUNTERS, TEXTURE_BYTES};
use crate::profiler::{self, FrameSample, FrameTimeStats, ProfileReport, ScopeStats, TimeStats};
use crate::ui::{
    button, column, custom_paint, row, sized_box, text, AlignItems, Anchor, CornerRadius,
    EdgeInsets, Element, List, PaintCommand, ScrollArea, Theme, UiColor, UiContext, UiCursor,
    UiFrame, UiLength, UiPoint, UiRect, WidgetLook,
};

/// The scrolling area with all of the profile, and the one with the scopes.
const SUMMARY: &str = "profiler/summary";
const SCOPES: &str = "profiler/scopes";
const SCOPE: &str = "profiler/scope/";
const RESET: &str = "profiler/reset";
const SLOW_FRAME: &str = "profiler/slow frame/";
const AVERAGES: &str = "profiler/averages";

/// How often the shown report is rebuilt from the history.
const REFRESH: Duration = Duration::from_millis(250);

/// How high a line of numbers is, and a button beside a heading.
const LINE_HEIGHT: f32 = 22.0;
const BUTTON_HEIGHT: f32 = 28.0;
/// A column of numbers.
const NUMBER_WIDTH: f32 = 62.0;
const GRAPH_HEIGHT: f32 = 60.0;
/// The room of the 95th percentile when it has five digits or fewer, so that the 99th
/// behind it stays in place.
const PERCENTILE_WIDTH: f32 = 132.0;
/// How high [`ProfileView::summary`] is with one line of notes, and how high another is.
const SUMMARY_HEIGHT: f32 = 212.0;
const NOTE_HEIGHT: f32 = 20.0;
/// How high a line of counters is, and how wide their numbers.
const COUNTER_HEIGHT: f32 = 18.0;
const COUNTER_WIDTH: f32 = 54.0;
/// The share of the width that the first of two columns takes, whose names are longer.
const DRAWN_SHARE: f32 = 0.55;
/// How far a scope starts after the one it is in, and the side of the arrow before it.
const INDENT: f32 = 14.0;
const ARROW: f32 = 12.0;
/// With room for fewer scopes under the rest, that scrolls away and they get all of it.
const FEWEST_SCOPES: f32 = 8.0;

/// The color of the GPU's times.
const GPU: UiColor = UiColor::rgba(226, 178, 92, 255);

/// The colors of the frame, the CPU and the GPU.
fn colors(theme: &Theme) -> [UiColor; 3] {
    [theme.colors.muted.on.with_alpha(0.45), theme.axes[2], GPU]
}

/// The milliseconds of one frame.
#[derive(Clone, Copy)]
struct FrameTimes {
    frame: f64,
    cpu: f64,
    gpu: Option<f64>,
}

/// The profile that a host shows, and what its user collapsed and chose in it.
///
/// Every frame the host calls [`refresh`](Self::refresh), builds the parts it wants, and
/// hands the frame that showed them to [`update`](Self::update). The colors and the texts
/// come from its theme. The ids of the elements start with `profiler/`.
#[derive(Default)]
pub struct ProfileView {
    report: Option<ProfileReport>,
    /// The frames of the report, oldest first.
    recent: Vec<FrameTimes>,
    /// The slowest frames since the last reset, slowest first.
    slowest: Vec<FrameSample>,
    /// The slow frame whose breakdown shows in place of the averages. It stays when
    /// slower frames push it out of the list.
    chosen: Option<ProfileReport>,
    refreshed: Option<Instant>,
    /// Rows the user collapsed, by their path of names.
    collapsed: HashSet<String>,
}

/// A line of the breakdown: a scope, or the thread or the GPU that scopes are under.
struct ScopeRow<'a> {
    path: String,
    name: String,
    depth: usize,
    /// Whether what is under it shows. Without anything under it there is none.
    is_open: Option<bool>,
    stats: Option<&'a ScopeStats>,
}

impl ProfileView {
    /// Rebuilds the report from the last `window` frames of the history four times a
    /// second, so reading it stays cheap and its numbers readable.
    pub fn refresh(&mut self, window: usize) {
        if self
            .refreshed
            .is_some_and(|refreshed| refreshed.elapsed() < REFRESH)
        {
            return;
        }
        self.refreshed = Some(Instant::now());
        let report = profiler::report(window);
        if report.frames == 0 {
            self.report = None;
            self.recent.clear();
            return;
        }
        self.recent = profiler::with_history(|history| {
            let skip = history.len().saturating_sub(window);
            history
                .iter()
                .skip(skip)
                .map(|frame| FrameTimes {
                    frame: ms(frame.frame_ns),
                    cpu: ms(frame.cpu_ns()),
                    gpu: frame.gpu_ns().map(ms),
                })
                .collect()
        })
        .unwrap_or_default();
        self.report = Some(report);
        self.slowest = profiler::slowest_frames();
        // The GPU's timings of a new frame arrive after it is in the list.
        if let Some(chosen) = &self.chosen {
            self.choose(chosen.first_frame);
        }
    }

    /// Makes the next [`refresh`](Self::refresh) rebuild the report at once.
    pub fn refresh_now(&mut self) {
        self.refreshed = None;
    }

    /// Forgets the shown profile, but not which scopes the user collapsed.
    pub fn clear(&mut self) {
        *self = Self {
            collapsed: std::mem::take(&mut self.collapsed),
            ..Self::default()
        };
    }

    /// The shown profile, once there are recorded frames.
    pub fn report(&self) -> Option<&ProfileReport> {
        self.report.as_ref()
    }

    /// Shows the breakdown of the frame `index`, if it is one of the slowest.
    fn choose(&mut self, index: u64) {
        if let Some(frame) = self.slowest.iter().find(|frame| frame.index == index) {
            let timing = profiler::gpu::status();
            self.chosen = Some(ProfileReport::from_frames(&[frame], timing));
        }
    }

    /// Carries out what the user did in `frame`, which showed the profile.
    pub fn update(&mut self, frame: &UiFrame) {
        if frame.clicked(AVERAGES) {
            self.chosen = None;
        }
        if frame.clicked(RESET) {
            profiler::reset_slowest_frames();
            self.chosen = None;
            self.slowest.clear();
            self.refresh_now();
        }
        for id in frame.clicked_ids() {
            if let Some(index) = id.as_str().strip_prefix(SLOW_FRAME) {
                if let Ok(index) = index.parse() {
                    self.choose(index);
                }
            }
            if let Some(path) = id.as_str().strip_prefix(SCOPE) {
                if !self.collapsed.remove(path) {
                    self.collapsed.insert(path.to_owned());
                }
            }
        }
    }

    /// The times of the frame, the CPU and the GPU, the graph, and under it `note` and why
    /// GPU times are missing, if they are.
    pub fn summary(&self, theme: &Theme, report: &ProfileReport, note: String) -> Element {
        let average = report.frame.time.avg_ms;
        let fps = if average > 0.0 { 1000.0 / average } else { 0.0 };
        let [frame, cpu, gpu] = colors(theme);
        let rows = [
            summary_row(
                theme,
                &format!("Frame ({fps:.0} fps)"),
                frame,
                Some(&report.frame.time),
            ),
            percentiles(theme, &report.frame),
            summary_row(theme, "CPU (main thread)", cpu, Some(&report.cpu)),
            summary_row(theme, "GPU", gpu, report.gpu.as_ref()),
        ];
        let reason = report.gpu_timing.reason.as_ref();
        let notes = [
            Some(note),
            reason.map(|reason| format!("GPU timing: {reason}")),
        ];
        let notes = notes.into_iter().flatten().map(|note| {
            caption(theme, note)
                .text_wrap(true)
                .width(UiLength::Fill)
                .margin(EdgeInsets {
                    top: theme.spacing.xs,
                    ..EdgeInsets::ZERO
                })
        });
        column()
            .width(UiLength::Fill)
            .flex_shrink(0.0)
            .child(header(theme, "", &["avg ms", "max ms", "last ms"]))
            .children(rows)
            .child(self.graph(theme))
            .children(notes)
    }

    /// One column per recent frame: its frame time in grey, its main
    /// thread's CPU time over it, and a tick at its GPU time.
    fn graph(&self, theme: &Theme) -> Element {
        let recent = self.recent.clone();

        let longest = recent
            .iter()
            .map(|it| it.frame.max(it.cpu).max(it.gpu.unwrap_or(0.0)))
            .fold(1.0_f64, f64::max);
        let thin = theme.borders.thin;
        let colors = colors(theme);
        let bars = custom_paint(move |rect| graph_bars(rect, &recent, longest, thin, colors))
            .width(UiLength::Fill)
            .height(UiLength::Fill);
        column()
            .width(UiLength::Fill)
            .height(UiLength::Px(GRAPH_HEIGHT))
            .margin(EdgeInsets {
                top: theme.spacing.xs,
                ..EdgeInsets::ZERO
            })
            .padding(EdgeInsets::symmetric(theme.spacing.md, theme.spacing.xs))
            .background(theme.colors.muted.color)
            .radius(CornerRadius::all(theme.corners.sm))
            .children([caption(theme, format!("{longest:.1} ms")), bars])
    }

    /// The averages of what the frames of `report` drew and what their scene held. They are
    /// in one column beside the slowest frames, and else in two: what the frame draws, and
    /// the memory and the scene. A counter that no frame has shows as a dash.
    fn counters(&self, theme: &Theme, report: &ProfileReport, is_beside: bool) -> Element {
        let title = strong(theme, "Counters (average)");
        let (title, widths) = if is_beside {
            // As high as the title of the slowest frames.
            let title = title.text_anchor(Anchor::CenterLeft);
            let title = title.height(UiLength::Px(BUTTON_HEIGHT));
            (title, vec![UiLength::Fill])
        } else {
            let title = title.height(UiLength::Px(LINE_HEIGHT));
            (title, vec![UiLength::Percent(DRAWN_SHARE), UiLength::Fill])
        };
        let counter = |name: &str| {
            let stats = report.counters.iter().find(|counter| counter.name == name);
            let average = stats.map(|counter| counter.avg);
            let (name, shown) = match name {
                TEXTURE_BYTES => ("Texture memory", average.map(megabytes)),
                BUFFER_BYTES => ("Buffer memory", average.map(megabytes)),
                name => (name, average.map(short)),
            };
            row()
                .width(UiLength::Fill)
                .height(UiLength::Px(COUNTER_HEIGHT))
                .flex_shrink(0.0)
                .align_items(AlignItems::Center)
                .children([
                    caption(theme, name).width(UiLength::Fill),
                    text(shown.unwrap_or_else(|| "-".into()))
                        .text_style(theme.text.caption.colored(theme.text.body.color))
                        .text_anchor(Anchor::CenterRight)
                        .width(UiLength::Px(COUNTER_WIDTH))
                        .flex_shrink(0.0),
                ])
        };
        let rows = COUNTERS.len() / widths.len();
        let columns = COUNTERS.chunks(rows).map(|counters| {
            column()
                .flex_shrink(0.0)
                .children(counters.iter().map(|(name, _)| counter(name)))
        });
        let columns = columns
            .zip(widths)
            .map(|(column, width)| column.width(width));
        self::column()
            .width(UiLength::Fill)
            .flex_shrink(0.0)
            .margin(EdgeInsets {
                top: theme.spacing.md,
                ..EdgeInsets::ZERO
            })
            .children([
                title,
                row()
                    .width(UiLength::Fill)
                    .gap(theme.spacing.xl)
                    .children(columns),
            ])
    }

    /// The slowest frames, of which the chosen one is marked, and the button that forgets
    /// them.
    fn slowest_frames(&self, theme: &Theme) -> Element {
        let chosen = self.chosen.as_ref().map(|chosen| chosen.first_frame);
        let title = row()
            .width(UiLength::Fill)
            .align_items(AlignItems::Center)
            .children([
                strong(theme, "Slowest frames").width(UiLength::Fill),
                action(theme, "Reset").id(RESET),
            ]);
        let sides = EdgeInsets::symmetric(theme.spacing.sm, 0.0);
        let rows = self.slowest.iter().map(|frame| {
            let times = [
                Some(ms(frame.frame_ns)),
                Some(ms(frame.cpu_ns())),
                frame.gpu_ns().map(ms),
            ];
            line()
                .id(format!("{SLOW_FRAME}{}", frame.index))
                .cursor(UiCursor::Hand)
                .look(row_look(theme))
                .selected(chosen == Some(frame.index))
                .padding(sides)
                .radius(CornerRadius::all(theme.corners.sm))
                .child(text(format!("Frame {}", frame.index)).width(UiLength::Fill))
                .children(times.map(|time| number(theme, time, 2)))
        });
        column()
            .width(UiLength::Fill)
            .flex_shrink(0.0)
            .margin(EdgeInsets::symmetric(0.0, theme.spacing.md))
            .children([
                title,
                header(theme, "", &["frame ms", "CPU ms", "GPU ms"]).padding(sides),
            ])
            .children(rows)
    }

    /// The least width for the counters beside the slowest frames.
    pub const BESIDE_WIDTH: f32 = 580.0;

    /// The counters over the slowest frames, or before them with `is_beside`, which needs a
    /// width of [`Self::BESIDE_WIDTH`].
    pub fn figures(&self, theme: &Theme, report: &ProfileReport, is_beside: bool) -> Element {
        let figures = if is_beside {
            row().gap(theme.spacing.xl)
        } else {
            column()
        };
        figures.width(UiLength::Fill).flex_shrink(0.0).children([
            self.counters(theme, report, is_beside),
            self.slowest_frames(theme),
        ])
    }

    /// How high a summary and [`Self::figures`] are together.
    pub fn top_height(&self, theme: &Theme, report: &ProfileReport, is_beside: bool) -> f32 {
        let summary = match report.gpu_timing.reason {
            Some(_) => SUMMARY_HEIGHT + NOTE_HEIGHT,
            None => SUMMARY_HEIGHT,
        };
        let slowest =
            BUTTON_HEIGHT + (self.slowest.len() + 1) as f32 * LINE_HEIGHT + 2.0 * theme.spacing.md;
        let counters = COUNTERS.len() as f32 * COUNTER_HEIGHT;
        if is_beside {
            summary + slowest.max(theme.spacing.md + BUTTON_HEIGHT + counters)
        } else {
            summary + theme.spacing.md + LINE_HEIGHT + 0.5 * counters + slowest
        }
    }

    /// The scopes of the chosen frame, or else the averages of `report`. They scroll in the
    /// height the host gives them.
    pub fn breakdown(&self, ui: &UiContext, theme: &Theme, report: &ProfileReport) -> Element {
        let chosen = self.chosen.as_ref();
        let columns: &[Column] = match chosen {
            Some(_) => &[("ms", |scope| scope.time.last_ms, 3), CALLS],
            None => &[
                ("avg ms", |scope| scope.time.avg_ms, 3),
                ("max ms", |scope| scope.time.max_ms, 3),
                ("last ms", |scope| scope.time.last_ms, 3),
                CALLS,
            ],
        };
        let rows = self.rows(chosen.unwrap_or(report));
        let list = List::new(SCOPES, LINE_HEIGHT, rows.len())
            .build(ui, |index| scope_row(theme, &rows[index], columns))
            .width(UiLength::Fill)
            .height(UiLength::Fill);
        let names: Vec<&str> = columns.iter().map(|(name, ..)| *name).collect();
        let header = header(theme, "Scope", &names);
        // The rows end before the bar of the list, and the header with them.
        let bar = theme.scroll_bar.width + theme.spacing.xs;
        column()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .children(chosen.map(|frame| chosen_frame(theme, frame)))
            .children([
                header.padding(EdgeInsets {
                    left: theme.spacing.sm,
                    right: theme.spacing.sm + bar,
                    ..EdgeInsets::ZERO
                }),
                list,
            ])
    }

    /// `top`, which holds a summary and [`Self::figures`], in an area that scrolls.
    pub fn scrolling(top: Element) -> Element {
        ScrollArea::new(SUMMARY).build().child(top)
    }

    /// `top`, which is `top_height` high, over the breakdown, in a space `room` high. The
    /// breakdown gets the rest of the room. When that is too little, `top` scrolls away and
    /// leaves it all of the room.
    pub fn stacked(
        &self,
        ui: &UiContext,
        theme: &Theme,
        report: &ProfileReport,
        top: Element,
        top_height: f32,
        room: f32,
    ) -> Element {
        let under = room - top_height;
        let breakdown = self.breakdown(ui, theme, report);
        if under >= FEWEST_SCOPES * LINE_HEIGHT {
            return column().children([top, breakdown]);
        }
        let height = UiLength::Px(room.max(0.0));
        Self::scrolling(top).child(breakdown.height(height).flex_shrink(0.0))
    }

    /// The lines of the breakdown that show.
    fn rows<'a>(&self, report: &'a ProfileReport) -> Vec<ScopeRow<'a>> {
        let mut rows = Vec::new();
        for thread in &report.threads {
            let path = format!("cpu/{}", thread.name);
            let name = format!("CPU: {}", thread.name);
            self.add_section(&mut rows, path, name, &thread.scopes);
        }
        if !report.gpu_passes.is_empty() {
            self.add_section(&mut rows, "gpu".into(), "GPU".into(), &report.gpu_passes);
        }
        rows
    }

    fn add_section<'a>(
        &self,
        rows: &mut Vec<ScopeRow<'a>>,
        path: String,
        name: String,
        scopes: &'a [ScopeStats],
    ) {
        let is_open = !self.collapsed.contains(&path);
        rows.push(ScopeRow {
            path: path.clone(),
            name,
            depth: 0,
            is_open: Some(is_open),
            stats: None,
        });
        if is_open {
            self.add_scopes(rows, &path, scopes, 1);
        }
    }

    fn add_scopes<'a>(
        &self,
        rows: &mut Vec<ScopeRow<'a>>,
        parent: &str,
        scopes: &'a [ScopeStats],
        depth: usize,
    ) {
        for scope in scopes {
            let path = format!("{parent}/{}", scope.name);
            let is_open = !self.collapsed.contains(&path);
            rows.push(ScopeRow {
                path: path.clone(),
                name: scope.name.clone(),
                depth,
                is_open: (!scope.children.is_empty()).then_some(is_open),
                stats: Some(scope),
            });
            if is_open {
                self.add_scopes(rows, &path, &scope.children, depth + 1);
            }
        }
    }
}

/// A column of the breakdown: its name, its value for a scope, and the decimals shown.
type Column = (&'static str, fn(&ScopeStats) -> f64, usize);

const CALLS: Column = ("calls", |scope| scope.calls, 1);

/// A heading.
fn strong(theme: &Theme, value: impl Into<String>) -> Element {
    text(value)
        .text_style(theme.text.body)
        .font(theme.text.title.font)
}

fn caption(theme: &Theme, value: impl Into<String>) -> Element {
    text(value).text_style(theme.text.caption)
}

/// A button at the end of a heading.
fn action(theme: &Theme, name: &str) -> Element {
    button(name)
        .height(UiLength::Px(BUTTON_HEIGHT))
        .padding(EdgeInsets::symmetric(theme.spacing.lg, 0.0))
        .flex_shrink(0.0)
}

/// The look of a row that can be clicked. The ring alone marks its focus, so that it is
/// not taken for the row under the pointer.
fn row_look(theme: &Theme) -> WidgetLook {
    WidgetLook {
        focused: theme.list_row.resting,
        ..theme.list_row
    }
}

fn number(theme: &Theme, value: Option<f64>, decimals: usize) -> Element {
    let shown = value.map_or("-".into(), |value| format!("{value:.decimals$}"));
    text(shown)
        .text_style(theme.text.body)
        .text_anchor(Anchor::CenterRight)
        .width(UiLength::Px(NUMBER_WIDTH))
        .flex_shrink(0.0)
}

/// The names of the columns, `first` over the wide one.
fn header(theme: &Theme, first: &str, names: &[&str]) -> Element {
    let names = names.iter().map(|name| {
        caption(theme, *name)
            .text_anchor(Anchor::CenterRight)
            .width(UiLength::Px(NUMBER_WIDTH))
            .flex_shrink(0.0)
    });
    line()
        .child(caption(theme, first).width(UiLength::Fill))
        .children(names)
}

fn line() -> Element {
    row()
        .width(UiLength::Fill)
        .height(UiLength::Px(LINE_HEIGHT))
        .flex_shrink(0.0)
        .align_items(AlignItems::Center)
}

fn summary_row(theme: &Theme, name: &str, color: UiColor, time: Option<&TimeStats>) -> Element {
    let side = theme.spacing.md;
    let dot = sized_box()
        .width(UiLength::Px(side))
        .height(UiLength::Px(side))
        .flex_shrink(0.0)
        .radius(CornerRadius::all(0.5 * side))
        .background(color);
    let numbers = [
        time.map(|time| time.avg_ms),
        time.map(|time| time.max_ms),
        time.map(|time| time.last_ms),
    ];
    line()
        .child(
            row()
                .width(UiLength::Fill)
                .gap(theme.spacing.md)
                .align_items(AlignItems::Center)
                .children([dot, text(name).width(UiLength::Fill)]),
        )
        .children(numbers.map(|value| number(theme, value, 2)))
}

/// Under the frame time, and as far from the left as its name.
fn percentiles(theme: &Theme, frame: &FrameTimeStats) -> Element {
    let FrameTimeStats { p95_ms, p99_ms, .. } = frame;
    let low = caption(theme, format!("95th percentile {p95_ms:.2} ms,"));
    line().gap(3.0).children([
        low.min_width(UiLength::Px(PERCENTILE_WIDTH))
            .flex_shrink(0.0)
            .margin(EdgeInsets {
                left: 2.0 * theme.spacing.md,
                ..EdgeInsets::ZERO
            }),
        caption(theme, format!("99th {p99_ms:.2} ms")),
    ])
}

/// Over the scopes of a slow frame: which frame it is, and the way back to the averages.
fn chosen_frame(theme: &Theme, frame: &ProfileReport) -> Element {
    let name = format!(
        "Frame {}: {:.2} ms",
        frame.first_frame, frame.frame.time.last_ms
    );
    row()
        .width(UiLength::Fill)
        .flex_shrink(0.0)
        .align_items(AlignItems::Center)
        .children([
            strong(theme, name).width(UiLength::Fill),
            action(theme, "Show averages").id(AVERAGES),
        ])
}

fn scope_row(theme: &Theme, scope: &ScopeRow, columns: &[Column]) -> Element {
    let name = if scope.stats.is_some() {
        text(&scope.name)
    } else {
        strong(theme, &scope.name)
    };
    let numbers = scope.stats.map(|stats| {
        let columns = columns.iter();
        columns.map(|(_, value, decimals)| number(theme, Some(value(stats)), *decimals))
    });
    let row = line()
        .padding(EdgeInsets {
            left: theme.spacing.sm + INDENT * scope.depth as f32,
            right: theme.spacing.sm,
            ..EdgeInsets::ZERO
        })
        .radius(CornerRadius::all(theme.corners.sm))
        .children([
            arrow(theme, scope.is_open),
            name.width(UiLength::Fill).margin(EdgeInsets {
                left: theme.spacing.sm,
                ..EdgeInsets::ZERO
            }),
        ])
        .children(numbers.into_iter().flatten());
    if scope.is_open.is_none() {
        return row;
    }
    row.id(format!("{SCOPE}{}", scope.path))
        .cursor(UiCursor::Hand)
        .look(row_look(theme))
}

/// Points down before a row that `is_open` and right before a closed one. Without either
/// it only takes its room.
fn arrow(theme: &Theme, is_open: Option<bool>) -> Element {
    // In shares of its side from the top left.
    const DOWN: [[f32; 2]; 3] = [[0.281, 0.406], [0.5, 0.625], [0.719, 0.406]];
    const RIGHT: [[f32; 2]; 3] = [[0.406, 0.281], [0.625, 0.5], [0.406, 0.719]];
    let color = theme.colors.muted.on;
    let width = theme.borders.thin;
    let points = is_open.map(|is_open| if is_open { DOWN } else { RIGHT });
    let lines = custom_paint(move |rect| {
        let place = |[x, y]: [f32; 2]| UiPoint::new(rect.min.x + x * ARROW, rect.min.y + y * ARROW);
        let [start, tip, end] = points.map_or([UiPoint::ZERO; 3], |points| points.map(place));
        let line = |start, end| PaintCommand::Line {
            start,
            end,
            color,
            width,
        };
        if points.is_some() {
            vec![line(start, tip), line(tip, end)]
        } else {
            Vec::new()
        }
    });
    let side = UiLength::Px(ARROW);
    lines.width(side).height(side).flex_shrink(0.0)
}

fn graph_bars(
    rect: UiRect,
    recent: &[FrameTimes],
    longest: f64,
    thin: f32,
    [frame, cpu, gpu]: [UiColor; 3],
) -> Vec<PaintCommand> {
    let column = rect.width() / recent.len().max(1) as f32;
    let top = |value: f64| rect.max.y - (value / longest) as f32 * rect.height();
    let mut commands = Vec::with_capacity(3 * recent.len());
    for (index, times) in recent.iter().enumerate() {
        let left = rect.min.x + index as f32 * column;
        let right = (left + column - thin).max(left + thin);
        let bar = |from: f32, to: f32, color| PaintCommand::FillRect {
            rect: UiRect {
                min: UiPoint::new(left, from),
                max: UiPoint::new(right, to),
            },
            color,
            radius: CornerRadius::none(),
        };
        commands.push(bar(top(times.frame), rect.max.y, frame));
        commands.push(bar(top(times.cpu), rect.max.y, cpu));
        if let Some(at) = times.gpu.map(top) {
            commands.push(bar(at - thin, at + thin, gpu));
        }
    }
    commands
}

/// `count` with four digits or fewer, or else in thousands or millions.
fn short(count: f64) -> String {
    match count {
        ..9_999.5 => format!("{count:.0}"),
        ..999_950.0 => format!("{:.1} k", count / 1e3),
        _ => format!("{:.1} M", count / 1e6),
    }
}

fn megabytes(bytes: f64) -> String {
    format!("{:.0} MB", bytes / 1e6)
}

fn ms(ns: u64) -> f64 {
    ns as f64 / 1_000_000.0
}

#[cfg(test)]
mod tests;
