//! Popovers at every edge of the window, a menu with submenus, and a menu that a
//! right click opens.

use calyx_ui::{
    button, column, panel, row, stack, text, Anchor, Dialog, EdgeInsets, Element, ListRow, Menu,
    MenuItem, Popover, PopoverSide, TextField, Theme, UiFrame, UiLength, UiPoint,
};

use super::{Page, PageView};
use crate::editor_theme::editor_theme;

const MENU: &str = "menus-scene-menu";
const GRID: &str = "menus-grid";
const OBJECT_MENU: &str = "menus-object-menu";
const DIALOG: &str = "menus-dialog";
const OBJECTS: [&str; 4] = ["Camera", "Sun", "Ground", "Tank"];
/// The buttons that open a popover: the id of each, its label, its place and the
/// side it asks for.
const POPOVERS: [(&str, &str, Anchor, PopoverSide); 6] = [
    ("menus-tl", "Below", Anchor::TopLeft, PopoverSide::Below),
    ("menus-tr", "Right", Anchor::TopRight, PopoverSide::Right),
    ("menus-bl", "Below", Anchor::BottomLeft, PopoverSide::Below),
    ("menus-br", "Right", Anchor::BottomRight, PopoverSide::Right),
    ("menus-r", "Below", Anchor::CenterRight, PopoverSide::Below),
    (
        "menus-in-dialog",
        "Rename",
        Anchor::TopLeft,
        PopoverSide::Below,
    ),
];

#[derive(Default)]
pub struct Menus {
    /// The menu, popover or dialog buttons that are open.
    open: Vec<&'static str>,
    /// The object right-clicked, and where.
    object: Option<(usize, UiPoint)>,
    grid: bool,
    name: String,
    picked: String,
}

fn scene_menu(grid: bool) -> Element {
    let recent = ["Arena", "Harbour", "Test range"]
        .map(|name| MenuItem::new(format!("menus-recent-{name}"), name));
    let older = MenuItem::new("menus-older", "Older").submenu([
        MenuItem::new("menus-older-one", "Island"),
        MenuItem::new("menus-older-two", "Prototype"),
    ]);
    Menu::new(MENU)
        .items([
            MenuItem::new("menus-new", "New scene").shortcut("Ctrl+N"),
            MenuItem::new("menus-recent", "Open recent").submenu(recent.into_iter().chain([older])),
            MenuItem::new("menus-save", "Save").shortcut("Ctrl+S"),
            MenuItem::separator(),
            MenuItem::new("menus-undo", "Undo")
                .shortcut("Ctrl+Z")
                .disabled("There is nothing to undo"),
            MenuItem::new(GRID, "Show grid").checked(grid),
        ])
        .build()
}

fn object_menu(at: UiPoint) -> Element {
    Menu::new(OBJECT_MENU)
        .items([
            MenuItem::new("menus-duplicate", "Duplicate").shortcut("Ctrl+D"),
            MenuItem::new("menus-delete", "Delete").shortcut("Del"),
        ])
        .at(at)
        .build()
}

fn popover_id(button: &str) -> String {
    format!("{button}-popover")
}

impl Menus {
    fn is_open(&self, id: &str) -> bool {
        self.open.contains(&id)
    }

    /// A button with its popover, which holds a field and a button of its own.
    fn opener(&self, theme: &Theme, index: usize) -> Element {
        let (id, label, anchor, side) = POPOVERS[index];
        let popover = self.is_open(id).then(|| {
            Popover::new(popover_id(id)).side(side).build().children([
                text("Name").text_style(theme.text.caption),
                TextField::new("menus-name", &self.name)
                    .placeholder("Untitled")
                    .build()
                    .width(UiLength::Px(180.0)),
                button("Apply")
                    .id("menus-apply")
                    .look(theme.buttons.primary)
                    .tooltip(text("Closes the popover")),
            ])
        });
        button(label).id(id).anchor(anchor).children(popover)
    }

    fn object(&self, index: usize) -> Element {
        let menu = self.object.filter(|(object, _)| *object == index);
        ListRow::new(text(OBJECTS[index]))
            .build()
            .id(object_id(index))
            .width(UiLength::Fill)
            .selected(menu.is_some())
            .children(menu.map(|(_, at)| object_menu(at)))
    }
}

fn object_id(index: usize) -> String {
    format!("menus-object-{index}")
}

impl Page for Menus {
    fn title(&self) -> &'static str {
        "Menus"
    }

    fn theme(&self) -> Theme {
        editor_theme()
    }

    fn build(&self, view: PageView) -> Element {
        let theme = &self.theme();
        let scene = button("Scene")
            .id("menus-scene")
            .children(self.is_open("menus-scene").then(|| scene_menu(self.grid)));
        let dialog = self.is_open(DIALOG).then(|| {
            Dialog::new(DIALOG).build().children([
                text("A dialog").text_style(theme.text.title),
                text("Its popover lies over it."),
                self.opener(theme, 5),
            ])
        });
        let picked = if self.picked.is_empty() {
            "Nothing picked yet".to_owned()
        } else {
            format!("Picked {}", self.picked)
        };
        let objects = (0..OBJECTS.len()).map(|index| self.object(index));
        let middle = panel()
            .anchor(Anchor::Center)
            .width(UiLength::Px(320.0))
            .children([
                text("Menus and popovers").text_style(theme.text.title),
                row()
                    .gap(theme.spacing.md)
                    .children([scene, button("Dialog").id("menus-dialog-open")]),
                text("Right-click an object").text_style(theme.text.caption),
                column().width(UiLength::Fill).children(objects),
                text(picked).text_style(theme.text.caption),
            ]);
        stack()
            .width(UiLength::Px(view.size.width))
            .height(UiLength::Px(view.size.height))
            .padding(EdgeInsets::all(theme.spacing.md))
            .children((0..5).map(|index| self.opener(theme, index)))
            .child(middle)
            .children(dialog)
    }

    fn update(&mut self, frame: &UiFrame) {
        if let Some(name) = frame.text("menus-name") {
            name.clone_into(&mut self.name);
        }
        if frame.close_requested(MENU) || frame.close_requested(OBJECT_MENU) {
            if let Some(item) = frame.clicked_ids().next() {
                self.picked = item.as_str().trim_start_matches("menus-").to_owned();
            }
        }
        if frame.clicked(GRID) {
            self.grid = !self.grid;
        }
        for (opener, popover) in [
            ("menus-scene", MENU.to_owned()),
            (DIALOG, DIALOG.to_owned()),
        ]
        .into_iter()
        .chain(POPOVERS.map(|(id, ..)| (id, popover_id(id))))
        {
            let applied = frame.clicked("menus-apply") && opener != DIALOG;
            if frame.close_requested(popover) || applied {
                self.open.retain(|open| *open != opener);
            }
            if frame.clicked(opener) {
                self.open.push(opener);
            }
        }
        if frame.clicked("menus-dialog-open") {
            self.open.push(DIALOG);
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
