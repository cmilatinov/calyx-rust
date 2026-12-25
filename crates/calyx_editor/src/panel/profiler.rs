//! The profiler panel: frame time, the CPU and GPU time of recent frames,
//! and every CPU scope and GPU pass averaged over a window of frames.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use calyx_engine::profiler::{self, ProfileReport, ScopeStats, TimeStats};
use calyx_engine::ui::{
    column, custom_paint, row, sized_box, text, AlignItems, Anchor, CornerRadius, EdgeInsets,
    Element, List, NumberField, PaintCommand, ScrollArea, Theme, UiColor, UiContext, UiCursor,
    UiFrame, UiInput, UiLength, UiPoint, UiRect, UiSize,
};

use crate::panel::Panel;
use crate::ui::theme::{
    self, caption, check_box, field, hairline, icon, option_room, quiet, row_look, strong,
    LINE_HEIGHT,
};
use crate::ui::{place_of, Held, Screen};
use crate::EditorAppState;

const PLACE: &str = "profiler";
const CAPTURE: &str = "profiler/capture";
const WINDOW: &str = "profiler/window";
const SUMMARY: &str = "profiler/summary";
const SCOPES: &str = "profiler/scopes";
const SCOPE: &str = "profiler/scope/";

const DEFAULT_WINDOW: usize = 120;
/// How often the shown report is rebuilt from the history.
const REFRESH: Duration = Duration::from_millis(250);
const GRAPH_HEIGHT: f32 = 60.0;
/// The width of a column of numbers.
const NUMBER_WIDTH: f32 = 62.0;
const INDENT: f32 = 14.0;
/// From this width on, the scopes lie beside the summary and not under it.
const WIDE: f32 = 760.0;
/// How wide the summary beside the scopes is.
const SUMMARY_WIDTH: f32 = 380.0;
/// The height of the toolbar with the space around what is under it.
const TOOLBAR_HEIGHT: f32 = 62.0;
/// The height of the summary over the scopes.
const SUMMARY_HEIGHT: f32 = 210.0;
/// With room for fewer scopes under the summary, the summary scrolls away and they get
/// the whole panel.
const FEWEST_SCOPES: f32 = 8.0;

/// The panel with the [`Profiler`].
#[derive(Default)]
pub struct PanelProfiler {
    profiler: Profiler,
}

impl Panel for PanelProfiler {
    fn screen(&self) -> Option<&dyn Screen> {
        Some(&self.profiler)
    }

    fn screen_mut(&mut self) -> Option<&mut dyn Screen> {
        Some(&mut self.profiler)
    }
}

/// The milliseconds of one frame.
#[derive(Clone, Copy)]
struct FrameTimes {
    frame: f64,
    cpu: f64,
    gpu: Option<f64>,
}

struct Profiler {
    window: usize,
    report: Option<ProfileReport>,
    /// The frames in the window, oldest first.
    recent: Vec<FrameTimes>,
    refreshed: Option<Instant>,
    /// Rows the user collapsed, by their path of names.
    collapsed: HashSet<String>,
    /// How large the panel was in the last frame.
    size: UiSize,
}

impl Default for Profiler {
    fn default() -> Self {
        Self {
            window: DEFAULT_WINDOW,
            report: None,
            recent: Vec::new(),
            refreshed: None,
            collapsed: HashSet::new(),
            size: UiSize::ZERO,
        }
    }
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

impl Profiler {
    /// Rebuilds the report from the history every [`REFRESH`], so reading
    /// it stays cheap and its numbers readable.
    fn refresh(&mut self) {
        if self
            .refreshed
            .is_some_and(|refreshed| refreshed.elapsed() < REFRESH)
        {
            return;
        }
        self.refreshed = Some(Instant::now());
        let report = profiler::report(self.window);
        if report.frames == 0 {
            self.report = None;
            self.recent.clear();
            return;
        }
        self.recent = profiler::with_history(|history| {
            let skip = history.len().saturating_sub(self.window);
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
    }

    fn toolbar(&self, theme: &Theme) -> Element {
        let capture = check_box("Capture", profiler::capture_requested()).id(CAPTURE);
        let window = NumberField::new(WINDOW, self.window as f64)
            .range(1.0..=profiler::HISTORY_FRAMES as f64)
            .decimals(0)
            .trailing(quiet(theme, "frames"))
            .build();
        let window = field(theme, window).width(UiLength::Px(110.0));
        row()
            .width(UiLength::Fill)
            .padding(EdgeInsets::symmetric(theme::PANEL_MARGIN, theme.spacing.md))
            .gap(theme.spacing.xl)
            .align_items(AlignItems::Center)
            .flex_shrink(0.0)
            .children([
                option_room(theme, capture),
                row()
                    .gap(theme.spacing.md)
                    .align_items(AlignItems::Center)
                    .children([quiet(theme, "Average over"), window]),
            ])
    }

    fn summary(&self, theme: &Theme, report: &ProfileReport) -> Element {
        let fps = if report.frame.avg_ms > 0.0 {
            1000.0 / report.frame.avg_ms
        } else {
            0.0
        };
        let [frame, cpu, gpu] = colors(theme);
        let rows = [
            summary_row(
                theme,
                &format!("Frame ({fps:.0} fps)"),
                frame,
                Some(&report.frame),
            ),
            summary_row(theme, "CPU (main thread)", cpu, Some(&report.cpu)),
            summary_row(theme, "GPU", gpu, report.gpu.as_ref()),
        ];
        let bound = match &report.gpu {
            Some(gpu) if gpu.avg_ms > report.cpu.avg_ms => "GPU-bound",
            Some(_) => "CPU-bound",
            None => "GPU time unknown",
        };
        let note = format!(
            "{} frames from frame {}, {} with GPU timings: {bound}",
            report.frames, report.first_frame, report.gpu_frames
        );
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
            // The scroll bar lies here.
            .padding(EdgeInsets {
                right: theme.spacing.lg,
                ..EdgeInsets::ZERO
            })
            .child(header(theme, "", &["avg ms", "max ms", "last ms"]))
            .children(rows)
            .child(self.graph(theme))
            .children(notes)
    }

    /// One column per recent frame: its frame time in grey, its main
    /// thread's CPU time over it, and a tick at its GPU time.
    fn graph(&self, theme: &Theme) -> Element {
        let recent = self.recent.clone();
        let colors = colors(theme);
        let longest = recent
            .iter()
            .map(|it| it.frame.max(it.cpu).max(it.gpu.unwrap_or(0.0)))
            .fold(1.0_f64, f64::max);
        let bars = custom_paint(move |rect| graph_bars(rect, &recent, longest, colors))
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

    fn breakdown(&self, ui: &UiContext, theme: &Theme, report: &ProfileReport) -> Element {
        let rows = self.rows(report);
        let list = List::new(SCOPES, LINE_HEIGHT, rows.len())
            .build(ui, |index| scope_row(theme, &rows[index]))
            .width(UiLength::Fill)
            .height(UiLength::Fill);
        let header = header(theme, "Scope", &["avg ms", "max ms", "last ms", "calls"]);
        // The rows end before the bar of the list, and the header with them.
        let bar = theme.scroll_bar.width + theme.spacing.xs;
        column()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .children([
                header.padding(EdgeInsets {
                    left: theme.spacing.sm,
                    right: theme.spacing.sm + bar,
                    ..EdgeInsets::ZERO
                }),
                list,
            ])
    }
}

/// The colors of the frame, the CPU and the GPU.
fn colors(theme: &Theme) -> [UiColor; 3] {
    let frame = theme.colors.muted.on.with_alpha(0.45);
    [frame, theme::CHART, theme::WARNING]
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
    let side = 8.0;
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

fn scope_row(theme: &Theme, scope: &ScopeRow) -> Element {
    let arrow = match scope.is_open {
        Some(true) => icon("down", 12.0, theme.colors.muted.on),
        Some(false) => icon("right", 12.0, theme.colors.muted.on),
        None => sized_box().width(UiLength::Px(12.0)),
    };
    let name = if scope.stats.is_some() {
        text(&scope.name)
    } else {
        strong(theme, &scope.name)
    };
    let numbers = scope.stats.map(|ScopeStats { time, calls, .. }| {
        [
            number(theme, Some(time.avg_ms), 3),
            number(theme, Some(time.max_ms), 3),
            number(theme, Some(time.last_ms), 3),
            number(theme, Some(*calls), 1),
        ]
    });
    let row = line()
        .padding(EdgeInsets {
            left: theme.spacing.sm + INDENT * scope.depth as f32,
            right: theme.spacing.sm,
            ..EdgeInsets::ZERO
        })
        .radius(CornerRadius::all(theme.corners.sm))
        .children([
            arrow.flex_shrink(0.0),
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

fn graph_bars(
    rect: UiRect,
    recent: &[FrameTimes],
    longest: f64,
    [frame, cpu, gpu]: [UiColor; 3],
) -> Vec<PaintCommand> {
    let column = rect.width() / recent.len().max(1) as f32;
    let top = |value: f64| rect.max.y - (value / longest) as f32 * rect.height();
    let mut commands = Vec::with_capacity(3 * recent.len());
    for (index, times) in recent.iter().enumerate() {
        let left = rect.min.x + index as f32 * column;
        let right = (left + column - 1.0).max(left + 1.0);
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
            commands.push(bar(at - 1.0, at + 1.0, gpu));
        }
    }
    commands
}

fn ms(ns: u64) -> f64 {
    ns as f64 / 1_000_000.0
}

impl Screen for Profiler {
    fn prepare(&mut self, _input: &mut UiInput, _held: Held, _state: &mut EditorAppState) {
        self.refresh();
    }

    fn build(&self, ui: &UiContext, theme: &Theme, _state: &EditorAppState) -> Element {
        let content = match &self.report {
            None => quiet(theme, "Turn capture on to record frames.")
                .padding(EdgeInsets::all(theme::PANEL_MARGIN)),
            Some(report) => {
                let summary = self.summary(theme, report);
                let breakdown = self.breakdown(ui, theme, report);
                let parts = if self.size.width >= WIDE {
                    let summary = ScrollArea::new(SUMMARY)
                        .build()
                        .width(UiLength::Px(SUMMARY_WIDTH))
                        .height(UiLength::Fill)
                        .flex_shrink(0.0)
                        .child(summary);
                    row().gap(theme.spacing.xl).children([summary, breakdown])
                } else {
                    let room = self.size.height - TOOLBAR_HEIGHT;
                    let under = room - SUMMARY_HEIGHT;
                    let height = if under >= FEWEST_SCOPES * LINE_HEIGHT {
                        under
                    } else {
                        room.max(0.0)
                    };
                    let height = UiLength::Px(height);
                    ScrollArea::new(SUMMARY)
                        .build()
                        .child(summary)
                        .child(breakdown.height(height).flex_shrink(0.0))
                };
                parts
                    .width(UiLength::Fill)
                    .height(UiLength::Fill)
                    .padding(EdgeInsets::symmetric(theme::PANEL_MARGIN, theme.spacing.md))
            }
        };
        column()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .id(PLACE)
            .tab_stop(false)
            .children([self.toolbar(theme), hairline(theme), content])
    }

    fn update(&mut self, frame: &UiFrame, _state: &mut EditorAppState) {
        if let Some(place) = place_of(frame, PLACE) {
            self.size = place.size();
        }
        if frame.clicked(CAPTURE) {
            profiler::set_capture(!profiler::capture_requested());
            self.refreshed = None;
        }
        if let Some(window) = frame.number(WINDOW) {
            self.window = window as usize;
            self.refreshed = None;
        }
        for id in frame.clicked_ids() {
            if let Some(path) = id.as_str().strip_prefix(SCOPE) {
                if !self.collapsed.remove(path) {
                    self.collapsed.insert(path.to_owned());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
