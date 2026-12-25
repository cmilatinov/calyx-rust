//! Popovers at the edges of a page and in a dialog, a menu with submenus, and a
//! menu that a right click opens.

use calyx_ui::{
    column, row, stack, text, Anchor, Dialog, EdgeInsets, Element, ListRow, Menu, MenuItem,
    Popover, PopoverSide, TextField, Theme, UiFrame, UiLength, UiPoint,
};

use super::{Page, PageView};
use crate::design::{
    action, caption, part, quiet, row_look, title, CONTROL_HEIGHT, DIALOG_MOTION, POPUP_MOTION,
    ROW_GAP,
};

const SCENE: &str = "menus-scene";
const SCENE_MENU: &str = "menus-scene-menu";
const GRID: &str = "menus-grid";
const OBJECT_MENU: &str = "menus-object-menu";
const DIALOG: &str = "menus-dialog";
const DIALOG_OPEN: &str = "menus-dialog-open";
const DIALOG_CLOSE: &str = "menus-dialog-close";
const NAME: &str = "menus-name";
const APPLY: &str = "menus-apply";
const OBJECTS: [&str; 4] = ["Main Camera", "Sun", "Ground", "Tank"];

/// A button that opens a popover.
struct Opener {
    id: &'static str,
    label: &'static str,
    anchor: Anchor,
    /// The side the popover asks for.
    side: PopoverSide,
}

const EDGES: [Opener; 5] = [
    opener("menus-tl", "Below", Anchor::TopLeft, PopoverSide::Below),
    opener("menus-tr", "Right", Anchor::TopRight, PopoverSide::Right),
    opener("menus-r", "Left", Anchor::CenterRight, PopoverSide::Left),
    opener("menus-bl", "Below", Anchor::BottomLeft, PopoverSide::Below),
    opener("menus-br", "Above", Anchor::BottomRight, PopoverSide::Above),
];
const IN_DIALOG: Opener = opener(
    "menus-in-dialog",
    "Rename",
    Anchor::TopLeft,
    PopoverSide::Below,
);

const fn opener(
    id: &'static str,
    label: &'static str,
    anchor: Anchor,
    side: PopoverSide,
) -> Opener {
    Opener {
        id,
        label,
        anchor,
        side,
    }
}

impl Opener {
    fn popover_id(&self) -> String {
        format!("{}-popover", self.id)
    }
}

/// How wide the panels at the left are.
const SIDE_WIDTH: f32 = 400.0;
/// What the panel at the right has above and below its buttons.
const EDGES_HEAD: f32 = 92.0;

#[derive(Default)]
pub struct Menus {
    /// The button whose popover or menu is open.
    open: Option<&'static str>,
    shows_dialog: bool,
    /// The object that was right-clicked, and where.
    object: Option<(usize, UiPoint)>,
    grid: bool,
    name: String,
    picked: Option<String>,
}

fn object_id(index: usize) -> String {
    format!("menus-object-{index}")
}

fn animated(popup: Element) -> Element {
    popup.enter(POPUP_MOTION).leave(POPUP_MOTION)
}

fn scene_menu(grid: bool) -> Element {
    let recent = ["Arena", "Harbour", "Test range"]
        .map(|name| MenuItem::new(format!("menus-recent-{name}"), name));
    let older = MenuItem::new("menus-older", "Older").submenu([
        MenuItem::new("menus-older-one", "Island"),
        MenuItem::new("menus-older-two", "Prototype"),
    ]);
    let menu = Menu::new(SCENE_MENU).items([
        MenuItem::new("menus-new", "New scene").shortcut("Ctrl+N"),
        MenuItem::new("menus-recent", "Open recent").submenu(recent.into_iter().chain([older])),
        MenuItem::new("menus-save", "Save").shortcut("Ctrl+S"),
        MenuItem::separator(),
        MenuItem::new("menus-undo", "Undo")
            .shortcut("Ctrl+Z")
            .disabled("There is nothing to undo"),
        MenuItem::new(GRID, "Show grid").checked(grid),
    ]);
    animated(menu.build())
}

fn object_menu(at: UiPoint) -> Element {
    let menu = Menu::new(OBJECT_MENU).at(at).items([
        MenuItem::new("menus-duplicate", "Duplicate").shortcut("Ctrl+D"),
        MenuItem::new("menus-delete", "Delete").shortcut("Del"),
    ]);
    animated(menu.build())
}

impl Menus {
    /// The button of `opener` with its popover, which holds a field and a button.
    fn opener(&self, theme: &Theme, opener: &Opener) -> Element {
        let popover = (self.open == Some(opener.id)).then(|| {
            let popover = Popover::new(opener.popover_id()).side(opener.side).build();
            animated(popover)
                .padding(EdgeInsets::all(theme.spacing.lg))
                .children([
                    caption(theme, "Name"),
                    TextField::new(NAME, &self.name)
                        .placeholder("Untitled")
                        .build()
                        .width(UiLength::Px(180.0))
                        .height(UiLength::Px(CONTROL_HEIGHT)),
                    action(theme, "Apply")
                        .id(APPLY)
                        .look(theme.buttons.primary)
                        .tooltip(text("Closes the popover")),
                ])
        });
        action(theme, opener.label)
            .id(opener.id)
            .anchor(opener.anchor)
            .children(popover)
    }

    fn object(&self, theme: &Theme, index: usize) -> Element {
        let menu = self.object.filter(|(object, _)| *object == index);
        ListRow::new(text(OBJECTS[index]))
            .build()
            .look(row_look(theme))
            .id(object_id(index))
            .width(UiLength::Fill)
            .height(UiLength::Px(CONTROL_HEIGHT))
            .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
            .selected(menu.is_some())
            .children(menu.map(|(_, at)| object_menu(at)))
    }

    fn dialog(&self, theme: &Theme) -> Element {
        let buttons = row().gap(theme.spacing.md).children([
            self.opener(theme, &IN_DIALOG),
            action(theme, "Done")
                .id(DIALOG_CLOSE)
                .look(theme.buttons.primary),
        ]);
        Dialog::new(DIALOG)
            .build()
            .enter(DIALOG_MOTION)
            .leave(DIALOG_MOTION)
            .padding(EdgeInsets::all(20.0))
            .gap(theme.spacing.lg)
            .children([
                title(theme, "A dialog"),
                quiet(theme, "Its popover lies over it."),
                buttons,
            ])
    }
}

impl Page for Menus {
    fn title(&self) -> &'static str {
        "Menus and popovers"
    }

    fn description(&self) -> &'static str {
        "Panels beside an element, and menus with submenus."
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        let scene = action(theme, "Scene")
            .id(SCENE)
            .children((self.open == Some(SCENE)).then(|| scene_menu(self.grid)));
        let picked = match &self.picked {
            Some(item) => format!("Picked {item}"),
            None => "Nothing picked yet.".to_owned(),
        };
        let objects = (0..OBJECTS.len()).map(|index| self.object(theme, index));
        let side = vec![
            part(
                theme,
                "A menu",
                "It has shortcuts, submenus, a check mark and an item that is off.",
                column()
                    .gap(theme.spacing.md)
                    .children([scene, quiet(theme, picked)]),
            ),
            part(
                theme,
                "A menu at the pointer",
                "Click an object with the right button.",
                column()
                    .width(UiLength::Fill)
                    .gap(ROW_GAP)
                    .children(objects),
            ),
            part(
                theme,
                "In a dialog",
                "A popover lies over the dialog that holds its button.",
                action(theme, "Open a dialog").id(DIALOG_OPEN),
            ),
        ];
        let height = (view.size.height - EDGES_HEAD).max(200.0);
        let main = vec![part(
            theme,
            "At the edges",
            "Each button names the side its popover asks for. It opens on the other side when that one has no room.",
            stack()
                .width(UiLength::Fill)
                .height(UiLength::Px(height))
                .children(EDGES.iter().map(|opener| self.opener(theme, opener))),
        )];
        stack()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .child(view.beside(side, main, view.size.width - SIDE_WIDTH, 0.0))
            .children(self.shows_dialog.then(|| self.dialog(theme)))
    }

    fn update(&mut self, frame: &UiFrame) {
        if let Some(name) = frame.text(NAME) {
            name.clone_into(&mut self.name);
        }
        if frame.close_requested(SCENE_MENU) || frame.close_requested(OBJECT_MENU) {
            if let Some(item) = frame.clicked_ids().next() {
                let name = item.as_str().trim_start_matches("menus-");
                self.picked = Some(name.to_owned());
            }
        }
        self.grid ^= frame.clicked(GRID);
        if frame.close_requested(SCENE_MENU) || frame.clicked(APPLY) {
            self.open = None;
        }
        for opener in EDGES.iter().chain([&IN_DIALOG]) {
            if frame.close_requested(opener.popover_id()) {
                self.open = None;
            }
            if frame.clicked(opener.id) {
                self.open = Some(opener.id);
            }
        }
        if frame.clicked(SCENE) {
            self.open = Some(SCENE);
        }
        self.shows_dialog |= frame.clicked(DIALOG_OPEN);
        if frame.close_requested(DIALOG) || frame.clicked(DIALOG_CLOSE) {
            self.shows_dialog = false;
        }
        if frame.close_requested(OBJECT_MENU) {
            self.object = None;
        }
        for index in 0..OBJECTS.len() {
            if let Some(point) = frame.right_clicked(object_id(index)) {
                self.object = Some((index, point));
            }
        }
    }
}
