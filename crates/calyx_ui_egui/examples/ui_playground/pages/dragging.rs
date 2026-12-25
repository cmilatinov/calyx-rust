//! Splits inside each other, whose lines the player drags, and a dock that takes a
//! panel at its edges and in its middle.

use calyx_ui::{
    column, container, stack, text, AlignItems, Anchor, Border, CornerRadius, DragPhase,
    EdgeInsets, Element, List, ListRow, Split, Theme, UiCursor, UiFrame, UiLength, UiPoint,
};

use super::{Page, PageView};
use crate::design::{
    caption, icon, row_look, tab, tab_strip, CANVAS, CONTROL_HEIGHT, PANEL_MARGIN, ROW_GAP,
};

const LIST: &str = "dragging-panels";
const DOCK: &str = "dragging-dock";
const MAIN: &str = "dragging-main";
const SIDE: &str = "dragging-side";
/// The kind of value a row carries, which is the name of its panel.
const PANEL: &str = "panel";
const PANELS: [(&str, &str); 6] = [
    ("Scene", "scene"),
    ("Game", "play"),
    ("Objects", "cube"),
    ("Assets", "folder"),
    ("Camera", "camera"),
    ("Lights", "sun"),
];
/// How far from an edge of the dock counts as at that edge.
const EDGE: f32 = 0.25;

pub struct Dragging {
    main: Vec<f32>,
    side: Vec<f32>,
    /// Where in the dock the pointer holds a panel.
    over: Option<UiPoint>,
    last_drop: String,
}

impl Default for Dragging {
    fn default() -> Self {
        Self {
            main: vec![0.3, 0.7],
            side: vec![0.75, 0.25],
            over: None,
            last_drop: "Nothing dropped yet".to_owned(),
        }
    }
}

/// Where in the dock a point is: the place and the size of the part it stands for, and
/// its name.
fn dock_part(at: UiPoint) -> (Anchor, f32, f32, &'static str) {
    let edges = [
        (at.x, (Anchor::TopLeft, 0.5, 1.0, "on the left")),
        (1.0 - at.x, (Anchor::TopRight, 0.5, 1.0, "on the right")),
        (at.y, (Anchor::TopLeft, 1.0, 0.5, "at the top")),
        (1.0 - at.y, (Anchor::BottomLeft, 1.0, 0.5, "at the bottom")),
    ];
    let nearest = edges.into_iter().min_by(|(a, _), (b, _)| a.total_cmp(b));
    let nearest = nearest.filter(|(distance, _)| *distance < EDGE);
    nearest.map_or((Anchor::TopLeft, 1.0, 1.0, "in the middle"), |(_, part)| {
        part
    })
}

/// A panel that fills a pane, with the look of a [`part`](crate::design::part).
fn pane(theme: &Theme, name: &str, note: &str, content: Element) -> Element {
    let content = column()
        .width(UiLength::Fill)
        .height(UiLength::Fill)
        .padding(EdgeInsets::symmetric(PANEL_MARGIN, theme.spacing.lg))
        .gap(theme.spacing.lg)
        .children([
            caption(theme, note).width(UiLength::Fill).text_wrap(true),
            content.width(UiLength::Fill).height(UiLength::Fill),
        ]);
    column().background(theme.colors.surface.color).children([
        tab_strip(theme).child(tab(theme, name, true, None)),
        content,
    ])
}

impl Dragging {
    fn dock(&self, theme: &Theme) -> Element {
        let part = self.over.map(|at| {
            let (anchor, width, height, _) = dock_part(at);
            let edge = Border::solid(theme.colors.primary.color, theme.borders.thin);
            container()
                .anchor(anchor)
                .width(UiLength::Percent(width))
                .height(UiLength::Percent(height))
                .background(theme.list_row.selected.background)
                .border(edge)
                .radius(CornerRadius::all(theme.corners.sm))
        });
        let hint = caption(theme, "Drop a panel here").anchor(Anchor::Center);
        stack()
            .id(DOCK)
            .tab_stop(false)
            .background(theme.colors.muted.color)
            .radius(CornerRadius::all(theme.corners.sm))
            .accept_drops([PANEL])
            .child(part.unwrap_or(hint))
    }
}

impl Page for Dragging {
    fn title(&self) -> &'static str {
        "Splits and dragging"
    }

    fn description(&self) -> &'static str {
        "Panels with lines between them that move, and rows to drop."
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        let list = List::new(LIST, CONTROL_HEIGHT, PANELS.len()).gap(ROW_GAP);
        let list = list.build(view.ui, |index| {
            let (name, mark) = PANELS[index];
            ListRow::new(text(name))
                .leading(icon(mark, 15.0, theme.colors.muted.on))
                .build()
                .look(row_look(theme))
                .id(format!("dragging-panel:{name}"))
                .cursor(UiCursor::Grab)
                .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
                .gap(theme.spacing.md)
                .align_items(AlignItems::Center)
                .draggable(PANEL, name)
        });
        let panels = pane(
            theme,
            "Panels",
            "Drag a row to the dock. Escape cancels.",
            list,
        );
        let dock = pane(
            theme,
            "Dock",
            "The part that takes the panel lights up, at an edge or in the middle.",
            self.dock(theme),
        );
        let log = pane(
            theme,
            "Last drop",
            "Drag the lines between the panels. Each panel keeps a least size.",
            text(&self.last_drop),
        );
        let side =
            Split::column(SIDE)
                .pane(self.side[0], 200.0, dock)
                .pane(self.side[1], 110.0, log);
        Split::row(MAIN)
            .pane(self.main[0], 180.0, panels)
            .pane(self.main[1], 240.0, side.build())
            .build()
            .background(CANVAS)
    }

    fn update(&mut self, frame: &UiFrame) {
        for (id, shares) in [(MAIN, &mut self.main), (SIDE, &mut self.side)] {
            if let Some(dragged) = frame.split(id) {
                *shares = dragged.to_vec();
            }
        }
        self.over = None;
        let Some(drag) = &frame.drag else {
            return;
        };
        let name = &drag.value.value;
        // The dock is the only target.
        let at = drag.target.as_ref().map(|target| target.at);
        match (drag.phase, at) {
            (DragPhase::Moving, at) => self.over = at,
            (DragPhase::Dropped, Some(at)) => {
                self.last_drop = format!("{name} {}", dock_part(at).3);
            }
            (DragPhase::Dropped, None) => self.last_drop = format!("{name} outside the dock"),
            (DragPhase::Cancelled, _) => self.last_drop = format!("{name} was cancelled"),
        }
    }
}
