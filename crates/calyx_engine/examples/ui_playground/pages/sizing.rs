//! Panels that fit their content, one that stops growing and scrolls, and one
//! that fills what the others leave.

use calyx_engine::ui::{
    column, custom_paint, row, spacer, Border, CornerRadius, EdgeInsets, Element, PaintCommand,
    PointerEvents, ScrollArea, UiColor, UiFrame, UiLength, UiPoint, UiRect,
};

use super::{Page, PageView};
use crate::look::{button, text, Palette};

const ADD: &str = "add-player";
const REMOVE: &str = "remove-player";
const NAMES: [&str; 5] = ["Ada", "Maximiliane", "Li", "Bartholomew the Third", "Grace"];

pub struct Sizing {
    players: usize,
}

impl Default for Sizing {
    fn default() -> Self {
        Self { players: 8 }
    }
}

impl Page for Sizing {
    fn title(&self) -> &'static str {
        "Sizing"
    }

    fn description(&self) -> &'static str {
        "Elements that fit their content, fill what is left or stop at a limit."
    }

    fn icon(&self) -> &'static str {
        "sizing"
    }

    fn build(&self, _view: PageView) -> Element {
        row()
            .id("sizing")
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .padding(EdgeInsets::all(28.0))
            .gap(20.0)
            .pointer_events(PointerEvents::None)
            .children([self.fitting_panel(), self.limited_panel(), filling_panel()])
    }

    fn update(&mut self, frame: &UiFrame) {
        if frame.clicked(ADD) {
            self.players += 1;
        }
        if frame.clicked(REMOVE) {
            self.players = self.players.saturating_sub(1);
        }
    }
}

impl Sizing {
    fn fitting_panel(&self) -> Element {
        let palette = Palette::default();
        let buttons = row().gap(8.0).children([
            fitting_button(ADD, "Add", palette.green),
            fitting_button(REMOVE, "Remove", palette.red),
        ]);
        panel("fitting", "Fits its content")
            .child(buttons)
            .children(self.lines("fitting"))
    }

    fn limited_panel(&self) -> Element {
        let beside_bar = EdgeInsets {
            right: 14.0,
            ..EdgeInsets::ZERO
        };
        let list = ScrollArea::new("limited-list")
            .build()
            .height(UiLength::Fill)
            .gap(12.0)
            .children(self.lines("limited").map(|line| line.margin(beside_bar)));
        panel("limited", "At most 220 points high")
            .max_height(UiLength::Px(220.0))
            .child(list)
    }

    /// A line for each player: the name at the left and the score at the right.
    fn lines<'a>(&'a self, panel: &'a str) -> impl Iterator<Item = Element> + 'a {
        let palette = Palette::default();
        (0..self.players).map(move |index| {
            let id = format!("{panel}-{index}");
            let name = NAMES[index % NAMES.len()];
            let score = format!("{}", index * 7 + 3);
            row().width(UiLength::Fill).gap(16.0).children([
                text(format!("{id}-name"), name, palette.body_text()),
                spacer().pointer_events(PointerEvents::None),
                text(format!("{id}-score"), score, palette.body_text()),
            ])
        })
    }
}

fn filling_panel() -> Element {
    let palette = Palette::default();
    let labels = ["OK", "Medium", "A much longer label"];
    let buttons = labels.map(|label| fitting_button(label, label, palette.blue));
    let sizes = [12.0, 18.0, 26.0]
        .map(|size| fitting_button(format!("size-{size}"), "Play", palette.amber).font_size(size));
    let drawing = custom_paint(crossed_rect)
        .id("drawing")
        .width(UiLength::Fill)
        .height(UiLength::Px(140.0))
        .padding(EdgeInsets::all(1.0))
        .pointer_events(PointerEvents::None);
    panel("filling", "Fills what is left")
        .width(UiLength::Fill)
        .child(row().gap(8.0).children(buttons))
        .child(row().gap(8.0).children(sizes))
        .child(text(
            "drawing-label",
            "Painted into the rectangle the layout gives it",
            palette.label_text(),
        ))
        .child(drawing)
}

/// An outline of `rect` with a line from each corner to the opposite one.
fn crossed_rect(rect: UiRect) -> Vec<PaintCommand> {
    let color = Palette::default().blue;
    let line = |start, end| PaintCommand::Line {
        start,
        end,
        color,
        width: 1.0,
    };
    vec![
        PaintCommand::StrokeRect {
            rect,
            border: Border::solid(color, 1.0),
            radius: CornerRadius::none(),
        },
        line(rect.min, rect.max),
        line(
            UiPoint::new(rect.max.x, rect.min.y),
            UiPoint::new(rect.min.x, rect.max.y),
        ),
    ]
}

fn panel(id: &str, title: &str) -> Element {
    let palette = Palette::default();
    let title = text(format!("{id}-title"), title, palette.label_text()).flex_shrink(0.0);
    column()
        .id(id)
        .tab_stop(false)
        .style(palette.panel_style())
        .child(title)
}

/// The shared button, as large as its label.
fn fitting_button(id: impl Into<String>, label: &str, accent: UiColor) -> Element {
    button(id, label, Palette::default(), accent)
        .width(UiLength::Auto)
        .height(UiLength::Auto)
}
