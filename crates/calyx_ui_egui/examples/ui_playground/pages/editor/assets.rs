//! The files of the project as tiles, under the path of their folder.

use calyx_ui::{
    auto_grid, button, column, container, row, text, AlignItems, Anchor, CornerRadius, EdgeInsets,
    Element, ScrollArea, Theme, UiColor, UiCursor, UiFrame, UiLength,
};

use crate::arena;
use crate::combobox::Choice;
use crate::design::{caption, crumb_look, icon, quiet, row_look, CONTROL_HEIGHT};

const TILE_WIDTH: f32 = 122.0;
const PREVIEW_HEIGHT: f32 = 84.0;
const FEWEST_PLACES: usize = 8;
const ROOT: &str = "sandbox";

#[derive(Clone, Copy)]
enum Preview {
    Tank,
    Ball(UiColor),
    Icon(&'static str),
}

/// A file or a folder, by its name, the folder it is in and what it is.
#[derive(Clone, Copy)]
struct Asset {
    name: &'static str,
    folder: &'static str,
    kind: &'static str,
    preview: Preview,
}

const fn asset(
    folder: &'static str,
    name: &'static str,
    kind: &'static str,
    preview: Preview,
) -> Asset {
    Asset {
        name,
        folder,
        kind,
        preview,
    }
}

const fn folder(folder: &'static str, name: &'static str) -> Asset {
    asset(folder, name, FOLDER, Preview::Icon("folder"))
}

const fn material(folder: &'static str, name: &'static str, [red, green, blue]: [u8; 3]) -> Asset {
    let preview = Preview::Ball(UiColor::rgba(red, green, blue, 255));
    asset(folder, name, "Material", preview)
}

const ASSETS: [Asset; 24] = [
    folder(ROOT, "assets"),
    folder(ROOT, "src"),
    folder("assets", "game"),
    folder("assets", "tanks"),
    material("tanks", "player_1", [91, 157, 214]),
    material("tanks", "player_2", [217, 105, 79]),
    material("tanks", "player_3", [227, 184, 76]),
    asset(START, "tank", "Prefab", Preview::Tank),
    asset(START, "arena", "Scene", Preview::Icon("scene")),
    material(START, "tank_green", [110, 154, 85]),
    material(START, "tank_dark", [90, 94, 88]),
    material(START, "tank_light", [217, 210, 188]),
    asset(START, "Tank_002", "Model", Preview::Icon("cube")),
    folder(START, "materials"),
    folder(START, "models"),
    folder(START, "prefabs"),
    folder(START, "scenes"),
    folder("materials", "water"),
    material("water", "river", [84, 148, 168]),
    material("materials", "grass", [127, 175, 98]),
    material("materials", "sand", [214, 190, 140]),
    asset("models", "crate", "Model", Preview::Icon("cube")),
    asset("prefabs", "sentry", "Prefab", Preview::Tank),
    asset("scenes", "main_menu", "Scene", Preview::Icon("scene")),
];
/// The folder that is open at first.
const START: &str = "game";
const FOLDER: &str = "Folder";

/// What the player can create.
pub const NEW: [Choice; 3] = [
    Choice::new("New Material"),
    Choice::new("New Prefab"),
    Choice::new("New Scene"),
];

pub struct Assets {
    files: Vec<Asset>,
    selected: Option<&'static str>,
    /// The open folder.
    folder: &'static str,
    /// What gets focus next.
    focus: Option<String>,
}

impl Default for Assets {
    fn default() -> Self {
        Self {
            files: ASSETS.to_vec(),
            selected: None,
            folder: START,
            focus: None,
        }
    }
}

fn tile_id(name: &str) -> String {
    format!("asset:{name}")
}

fn crumb_id(name: &str) -> String {
    format!("asset-path:{name}")
}

impl Assets {
    /// The folders around the open one, the outermost first.
    fn around(&self) -> Vec<&'static str> {
        let above = |name: &&'static str| {
            let file = self.files.iter().find(|file| file.name == *name);
            file.map(|file| file.folder)
        };
        let mut folders: Vec<_> = std::iter::successors(Some(self.folder), above).collect();
        folders.reverse();
        folders.pop();
        folders
    }

    pub fn take_focus(&mut self) -> Option<String> {
        self.focus.take()
    }

    /// Adds a file to the open folder and selects it. A second one of its kind only
    /// gets selected, in its folder.
    pub fn create(&mut self, name: &'static str) {
        self.selected = Some(name);
        if let Some(file) = self.files.iter().find(|file| file.name == name) {
            self.folder = file.folder;
            return;
        }
        let folder = self.folder;
        self.files.push(match name {
            "New Scene" => asset(folder, name, "Scene", Preview::Icon("scene")),
            "New Prefab" => asset(folder, name, "Prefab", Preview::Icon("cube")),
            _ => material(folder, name, [91, 157, 214]),
        });
    }

    pub fn build(&self, theme: &Theme, query: &str) -> Element {
        let spacing = theme.spacing;
        let next = || icon("right", 12.0, theme.colors.muted.on);
        let path = self.around().into_iter().flat_map(|name| {
            let crumb = button(name)
                .id(crumb_id(name))
                .look(crumb_look(theme))
                .padding(EdgeInsets::symmetric(spacing.xs, 0.0))
                .margin(EdgeInsets::symmetric(-spacing.xs, 0.0))
                .radius(CornerRadius::all(theme.corners.sm));
            [crumb, next()]
        });
        let path = row()
            .height(UiLength::Px(CONTROL_HEIGHT))
            .gap(spacing.md)
            .align_items(AlignItems::Center)
            .children(path)
            .child(text(self.folder));
        let query = query.to_lowercase();
        let is_here = |file: &&Asset| file.folder == self.folder;
        let here: Vec<_> = self.files.iter().filter(is_here).collect();
        let matches = |file: &&&Asset| file.name.to_lowercase().contains(&query);
        let tiles = here.iter().filter(matches);
        let tiles: Vec<_> = tiles.map(|file| self.tile(theme, **file)).collect();
        let nothing = tiles.is_empty().then(|| {
            let note = if here.is_empty() {
                "This folder is empty."
            } else {
                "No asset matches."
            };
            quiet(theme, note)
        });
        let grid = auto_grid(TILE_WIDTH)
            .width(UiLength::Fill)
            .gap(spacing.xs)
            .line_gap(spacing.xs)
            .children(tiles)
            // Empty places keep a few tiles from growing over the whole width.
            .children((0..FEWEST_PLACES).map(|_| calyx_ui::sized_box()));
        ScrollArea::new("assets")
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .child(
                column()
                    .width(UiLength::Fill)
                    .padding(EdgeInsets::symmetric(spacing.lg, spacing.md))
                    .gap(spacing.xs)
                    .child(path)
                    .child(grid)
                    .children(nothing),
            )
    }

    fn tile(&self, theme: &Theme, file: Asset) -> Element {
        let Asset {
            name,
            kind,
            preview,
            ..
        } = file;
        let muted = theme.colors.muted.on;
        let (width, picture) = match preview {
            Preview::Tank => (84.0, arena::tank()),
            Preview::Ball(color) => (56.0, arena::ball(color)),
            Preview::Icon(name) => (30.0, icon(name, 30.0, muted)),
        };
        let height = if width == 30.0 { 30.0 } else { 56.0 };
        let preview = container()
            .width(UiLength::Fill)
            .height(UiLength::Px(PREVIEW_HEIGHT))
            .background(theme.colors.muted.color)
            .radius(CornerRadius::all(theme.corners.sm))
            .child(
                calyx_ui::stack()
                    .width(UiLength::Fill)
                    .height(UiLength::Fill)
                    .child(
                        picture
                            .width(UiLength::Px(width))
                            .height(UiLength::Px(height))
                            .anchor(Anchor::Center),
                    ),
            );
        let line = EdgeInsets::symmetric(2.0, 0.0);
        column()
            .id(tile_id(name))
            .cursor(UiCursor::Hand)
            .look(row_look(theme))
            .selected(self.selected == Some(name))
            .width(UiLength::Fill)
            .padding(EdgeInsets::all(theme.spacing.sm))
            .gap(theme.spacing.sm)
            .radius(CornerRadius::all(theme.corners.md))
            .children([
                preview,
                text(name).width(UiLength::Fill).padding(line),
                caption(theme, kind).padding(line),
            ])
    }

    pub fn update(&mut self, frame: &UiFrame) {
        let mut opened = None;
        for file in &self.files {
            let id = tile_id(file.name);
            if frame.clicked(&*id) {
                self.selected = Some(file.name);
                if file.kind == FOLDER {
                    opened = Some((file.name, id));
                }
            }
        }
        for name in self.around() {
            let id = crumb_id(name);
            if frame.clicked(&*id) {
                opened = Some((name, id));
            }
        }
        let Some((name, clicked)) = opened else {
            return;
        };
        self.folder = name;
        // What was clicked is gone, so focus that shows goes to the folder above, or
        // to the first tile.
        if frame.response(clicked).focus_visible {
            let first = self.files.iter().find(|file| file.folder == name);
            let above = self.around().last().map(|name| crumb_id(name));
            self.focus = above.or(first.map(|file| tile_id(file.name)));
        }
    }
}
