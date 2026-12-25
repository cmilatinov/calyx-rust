//! Splits inside each other, a tree whose rows can be dragged before, into and after
//! others, and a box that takes them at its edges and in its middle.

use calyx_ui::{
    column, container, panel, stack, text, Anchor, Border, CornerRadius, DragPhase, EdgeInsets,
    Element, List, ListRow, Split, Theme, UiFrame, UiLength, UiPoint,
};

use super::{Page, PageView};
use crate::editor_theme::editor_theme;

const TREE: &str = "dragging-tree";
const DOCK: &str = "dragging-dock";
const MAIN: &str = "dragging-main";
const SIDE: &str = "dragging-side";
/// The kind of value a row carries, which is the name of its object.
const OBJECT: &str = "object";
const ROW: f32 = 28.0;
/// The width of a step into the tree.
const INDENT: f32 = 16.0;
/// How far from an edge of a target counts as at that edge.
const EDGE: f32 = 0.25;

struct Object {
    name: String,
    depth: usize,
}

pub struct Dragging {
    /// Each object is followed by those in it, which are deeper.
    objects: Vec<Object>,
    main: Vec<f32>,
    side: Vec<f32>,
    /// The name of the object that is dragged.
    dragged: Option<String>,
    /// The element under it that takes it, and where the pointer is in there.
    over: Option<(String, UiPoint)>,
    last_drop: String,
}

impl Default for Dragging {
    fn default() -> Self {
        let named = [("Arena", 0), ("Camera", 1), ("Lights", 1), ("Sun", 2)];
        let named = named.map(|(name, depth)| (name.to_owned(), depth));
        let rocks = (1..=60).map(|rock| (format!("Rock {rock}"), 1));
        let objects = named.into_iter().chain(rocks);
        Self {
            objects: objects
                .map(|(name, depth)| Object { name, depth })
                .collect(),
            main: vec![0.35, 0.65],
            side: vec![0.7, 0.3],
            dragged: None,
            over: None,
            last_drop: "Nothing dropped yet".to_owned(),
        }
    }
}

fn object_id(name: &str) -> String {
    format!("dragging-object-{name}")
}

/// Where in a box of the dock a point is: the place and the size of the part it
/// stands for, and its name.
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

impl Dragging {
    /// The object `index` and those in it.
    fn branch(&self, index: usize) -> std::ops::Range<usize> {
        let depth = self.objects[index].depth;
        let inside = self.objects[index + 1..].iter();
        let count = inside.take_while(|object| object.depth > depth).count();
        index..index + 1 + count
    }

    fn position(&self, name: &str) -> Option<usize> {
        self.objects.iter().position(|object| object.name == name)
    }

    fn object(&self, theme: &Theme, index: usize) -> Element {
        let object = &self.objects[index];
        let id = object_id(&object.name);
        let dragged = self.dragged.as_ref().and_then(|name| self.position(name));
        let in_dragged = dragged.is_some_and(|dragged| self.branch(dragged).contains(&index));
        let over = self.over.as_ref().filter(|(over, _)| *over == id);
        let over = over.map(|(_, at)| at.y);
        let inside = over.is_some_and(|y| (EDGE..=1.0 - EDGE).contains(&y));
        let color = if in_dragged {
            theme.colors.muted.on
        } else {
            theme.colors.surface.on
        };
        let row = ListRow::new(text(&object.name).text_color(color))
            .build()
            .id(id)
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .padding(EdgeInsets {
                left: theme.spacing.md + object.depth as f32 * INDENT,
                right: theme.spacing.md,
                ..EdgeInsets::ZERO
            })
            .selected(inside)
            .draggable(OBJECT, &object.name);
        // Nothing goes into itself.
        let row = if in_dragged {
            row
        } else {
            row.accept_drops([OBJECT])
        };
        let anchor = over.filter(|_| !inside).map(|y| {
            if y < EDGE {
                Anchor::TopLeft
            } else {
                Anchor::BottomLeft
            }
        });
        let mark = anchor.map(|anchor| {
            container()
                .anchor(anchor)
                .width(UiLength::Fill)
                .height(UiLength::Px(theme.borders.thick))
                .background(theme.colors.primary.color)
        });
        stack().child(row).children(mark)
    }

    /// Whether the object moved.
    fn move_object(&mut self, name: &str, target: &str, y: f32) -> bool {
        let (Some(from), Some(to)) = (self.position(name), self.position(target)) else {
            return false;
        };
        let moved = self.branch(from);
        // A drag that begins and ends in one frame can end on a row in the dragged branch.
        if moved.contains(&to) {
            return false;
        }
        let to = if to < from { to } else { to - moved.len() };
        let mut branch: Vec<_> = self.objects.drain(moved).collect();
        let target_depth = self.objects[to].depth;
        let (at, depth) = if y < EDGE {
            (to, target_depth)
        } else if y > 1.0 - EDGE {
            (self.branch(to).end, target_depth)
        } else {
            (to + 1, target_depth + 1)
        };
        let old_depth = branch[0].depth;
        for object in &mut branch {
            object.depth = object.depth - old_depth + depth;
        }
        self.objects.splice(at..at, branch);
        true
    }
}

impl Page for Dragging {
    fn title(&self) -> &'static str {
        "Dragging"
    }

    fn theme(&self) -> Theme {
        editor_theme()
    }

    fn build(&self, view: PageView) -> Element {
        let theme = &self.theme();
        let caption = |value: &str| text(value).text_style(theme.text.caption);
        let pane = |children: [Element; 3]| {
            // The lines of the split set the panes apart.
            panel()
                .border(Border::none())
                .padding(EdgeInsets::all(theme.spacing.lg))
                .gap(theme.spacing.md)
                .children(children)
        };
        let filled = |element: Element| element.width(UiLength::Fill).height(UiLength::Fill);
        let tree = List::new(TREE, ROW, self.objects.len())
            .build(view.ui, |index| self.object(theme, index));
        let objects = pane([
            text("Objects").text_style(theme.text.title),
            caption("Drag a row before, into or after another. Escape cancels."),
            filled(tree),
        ]);

        let over = self.over.as_ref().filter(|(over, _)| over == DOCK);
        let part = over.map(|(_, at)| {
            let (anchor, width, height, _) = dock_part(*at);
            container()
                .anchor(anchor)
                .width(UiLength::Percent(width))
                .height(UiLength::Percent(height))
                .background(theme.list_row.selected.background)
                .border(Border::solid(
                    theme.colors.primary.color,
                    theme.borders.thin,
                ))
                .radius(CornerRadius::all(theme.corners.sm))
        });
        let hint = caption("Drop a row at an edge or in the middle.").anchor(Anchor::Center);
        let dock = stack()
            .id(DOCK)
            .tab_stop(false)
            .background(theme.colors.field.color)
            .radius(CornerRadius::all(theme.corners.sm))
            .accept_drops([OBJECT])
            .children(part)
            .children(over.is_none().then_some(hint));
        let scene = pane([
            text("Dock").text_style(theme.text.title),
            caption("The part that takes the row lights up."),
            filled(dock),
        ]);
        let log = pane([
            text("Last drop").text_style(theme.text.title),
            text(&self.last_drop),
            caption("Drag the lines between the panels."),
        ]);
        let side =
            Split::column(SIDE)
                .pane(self.side[0], 160.0, scene)
                .pane(self.side[1], 100.0, log);
        let main = Split::row(MAIN).pane(self.main[0], 180.0, objects).pane(
            self.main[1],
            240.0,
            side.build(),
        );
        column()
            .width(UiLength::Px(view.size.width))
            .height(UiLength::Px(view.size.height))
            .padding(EdgeInsets::all(theme.spacing.lg))
            .child(main.build())
    }

    fn update(&mut self, frame: &UiFrame) {
        for (id, shares) in [(MAIN, &mut self.main), (SIDE, &mut self.side)] {
            if let Some(dragged) = frame.split(id) {
                *shares = dragged.to_vec();
            }
        }
        self.dragged = None;
        self.over = None;
        let Some(drag) = &frame.drag else {
            return;
        };
        let name = &drag.value.value;
        let target = drag.target.as_ref();
        let target = target.map(|target| (target.id.as_str(), target.at));
        match drag.phase {
            DragPhase::Moving => {
                self.dragged = Some(name.clone());
                self.over = target.map(|(id, at)| (id.to_owned(), at));
            }
            DragPhase::Dropped => match target {
                Some((DOCK, at)) => {
                    self.last_drop = format!("{name} {}", dock_part(at).3);
                }
                Some((id, at)) => {
                    let object = id.trim_start_matches("dragging-object-");
                    self.last_drop = if self.move_object(name, object, at.y) {
                        format!("{name} at {object}")
                    } else {
                        format!("{name} does not fit into {object}")
                    };
                }
                None => self.last_drop = format!("{name} outside every target"),
            },
            DragPhase::Cancelled => self.last_drop = format!("{name} was cancelled"),
        }
    }
}
