//! The profiler panel: the engine's [`ProfileView`] under the controls that switch
//! recording and set how many frames count.

use calyx_engine::profiler::{self, ProfileReport};
use calyx_engine::runtime::ProfileView;
use calyx_engine::ui::{
    column, row, AlignItems, EdgeInsets, Element, NumberField, Theme, UiContext, UiFrame, UiInput,
    UiLength, UiSize,
};

use crate::panel::Panel;
use crate::ui::theme::{self, check_box, field, hairline, option_room, quiet, CONTROL_HEIGHT};
use crate::ui::{place_of, Held, Screen};
use crate::EditorAppState;

const PLACE: &str = "profiler";
const CAPTURE: &str = "profiler/capture";
const WINDOW: &str = "profiler/window";

const DEFAULT_WINDOW: usize = 120;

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

struct Profiler {
    /// How many frames the report averages.
    window: usize,
    view: ProfileView,
    /// How large the panel was in the last frame.
    size: UiSize,
}

impl Default for Profiler {
    fn default() -> Self {
        Self {
            window: DEFAULT_WINDOW,
            view: ProfileView::default(),
            size: UiSize::ZERO,
        }
    }
}

impl Profiler {
    fn toolbar(&self, theme: &Theme) -> Element {
        let capture = check_box("Capture", profiler::capture_switched_on()).id(CAPTURE);
        let window = NumberField::new(WINDOW, self.window as f64)
            .range(1.0..=profiler::HISTORY_FRAMES as f64)
            .decimals(0)
            .trailing(quiet(theme, "frames"))
            .build();
        let window = field(theme, window).width(UiLength::Px(theme::SHORT_FIELD_WIDTH));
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

    /// The summary and the slowest frames beside the scopes where there is room, and else
    /// over them.
    fn profile(&self, ui: &UiContext, theme: &Theme, report: &ProfileReport) -> Element {
        let bound = match &report.gpu {
            Some(gpu) if gpu.avg_ms > report.cpu.avg_ms => "GPU-bound",
            Some(_) => "CPU-bound",
            None => "GPU time unknown",
        };
        let note = format!(
            "{} frames from frame {}, {} with GPU timings: {bound}",
            report.frames, report.first_frame, report.gpu_frames
        );
        let top = column()
            .width(UiLength::Fill)
            .flex_shrink(0.0)
            // The scroll bar lies here.
            .padding(EdgeInsets {
                right: theme.spacing.lg,
                ..EdgeInsets::ZERO
            })
            .child(self.view.summary(theme, report, note))
            .child(self.view.figures(theme, report, false));
        let parts = if self.size.width >= theme::WIDE_PROFILER {
            let top = ProfileView::scrolling(top)
                .width(UiLength::Px(theme::SUMMARY_WIDTH))
                .height(UiLength::Fill)
                .flex_shrink(0.0);
            let scopes = self.view.breakdown(ui, theme, report);
            row().gap(theme.spacing.xl).children([top, scopes])
        } else {
            // The toolbar and the space around the parts take the rest.
            let taken = CONTROL_HEIGHT + 4.0 * theme.spacing.md + theme.borders.thin;
            let room = self.size.height - taken;
            let top_height = self.view.top_height(theme, report, false);
            self.view.stacked(ui, theme, report, top, top_height, room)
        };
        parts
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .padding(EdgeInsets::symmetric(theme::PANEL_MARGIN, theme.spacing.md))
    }
}

impl Screen for Profiler {
    fn prepare(&mut self, _input: &mut UiInput, _held: Held, _state: &mut EditorAppState) {
        self.view.refresh(self.window);
    }

    fn build(&self, ui: &UiContext, theme: &Theme, _state: &EditorAppState) -> Element {
        let content = match self.view.report() {
            None => quiet(theme, "Turn capture on to record frames.")
                .padding(EdgeInsets::all(theme::PANEL_MARGIN)),
            Some(report) => self.profile(ui, theme, report),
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
            profiler::set_capture(!profiler::capture_switched_on());
            self.view.refresh_now();
        }
        if let Some(window) = frame.number(WINDOW) {
            self.window = window as usize;
            self.view.refresh_now();
        }
        self.view.update(frame);
    }
}

#[cfg(test)]
mod tests;
