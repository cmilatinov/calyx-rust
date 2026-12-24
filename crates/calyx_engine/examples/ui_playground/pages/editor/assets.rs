//! The files of the project as tiles, under the path of their folder.

use calyx_engine::ui::{
    auto_grid, button, column, container, row, text, AlignItems, Anchor, CornerRadius, EdgeInsets,
    Element, ScrollArea, Theme, UiColor, UiFrame, UiLength,
};

use super::scene;
use crate::combobox::Choice;
use crate::design::{caption, icon, quiet, quiet_look, CONTROL_HEIGHT};

const TILE_WIDTH: f32 = 122.0;
const PREVIEW_HEIGHT: f32 = 84.0;
const FEWEST_PLACES: usize = 8;
const UP: &str = "assets-up";

#[derive(Clone, Copy)]
enum Preview {
    Tank,
    Ball(UiColor),
    Icon(&'static str),
}

const ASSETS: [(&str, &str, Preview); 11] = [
    ("tank", "Prefab", Preview::Tank),
    ("arena", "Scene", Preview::Icon("scene")),
    (
        "tank_green",
        "Material",
        Preview::Ball(UiColor::rgba(110, 154, 85, 255)),
    ),
    (
        "tank_dark",
        "Material",
        Preview::Ball(UiColor::rgba(90, 94, 88, 255)),
    ),
    (
        "tank_light",
        "Material",
        Preview::Ball(UiColor::rgba(217, 210, 188, 255)),
    ),
    ("Tank_002", "Model", Preview::Icon("cube")),
    ("materials", FOLDER, Preview::Icon("folder")),
    ("meshes", FOLDER, Preview::Icon("folder")),
    ("models", FOLDER, Preview::Icon("folder")),
    ("prefabs", FOLDER, Preview::Icon("folder")),
    ("scenes", FOLDER, Preview::Icon("folder")),
];
const FOLDER: &str = "Folder";

/// What the player can create.
pub const NEW: [Choice; 3] = [
    Choice::new("New Material"),
    Choice::new("New Prefab"),
    Choice::new("New Scene"),
];

pub struct Assets {
    files: Vec<(&'static str, &'static str, Preview)>,
    selected: Option<&'static str>,
    /// The open folder inside `game`.
    folder: Option<&'static str>,
}

impl Default for Assets {
    fn default() -> Self {
        Self {
            files: ASSETS.to_vec(),
            selected: None,
            folder: None,
        }
    }
}

fn tile_id(name: &str) -> String {
    format!("asset:{name}")
}

impl Assets {
    /// Adds a file and selects it. A second one of its kind only gets selected.
    pub fn create(&mut self, name: &'static str) {
        self.selected = Some(name);
        if self.files.iter().any(|(file, ..)| *file == name) {
            return;
        }
        self.files.push(match name {
            "New Scene" => (name, "Scene", Preview::Icon("scene")),
            "New Prefab" => (name, "Prefab", Preview::Icon("cube")),
            _ => (
                name,
                "Material",
                Preview::Ball(UiColor::rgba(91, 157, 214, 255)),
            ),
        });
    }

    pub fn build(&self, theme: &Theme, query: &str) -> Element {
        let spacing = theme.spacing;
        let crumb = |name: &str, is_last: bool| {
            if is_last {
                text(name)
            } else {
                quiet(theme, name)
            }
        };
        let next = || icon("right", 12.0, theme.colors.muted.on);
        let mut path = vec![
            crumb("sandbox", false),
            next(),
            crumb("assets", false),
            next(),
        ];
        match self.folder {
            None => path.push(crumb("game", true)),
            Some(folder) => path.extend([
                button("game")
                    .id(UP)
                    .look(quiet_look(theme))
                    .padding(EdgeInsets::symmetric(spacing.xs, 0.0))
                    .margin(EdgeInsets::symmetric(-spacing.xs, 0.0)),
                next(),
                crumb(folder, true),
            ]),
        }
        let path = row()
            .height(UiLength::Px(CONTROL_HEIGHT))
            .gap(spacing.sm)
            .align_items(AlignItems::Center)
            .children(path);
        let query = query.to_lowercase();
        let assets = self
            .files
            .iter()
            .filter(|(name, ..)| self.folder.is_none() && name.to_lowercase().contains(&query));
        let tiles: Vec<_> = assets.map(|asset| self.tile(theme, *asset)).collect();
        let nothing = tiles.is_empty().then(|| {
            let note = if self.folder.is_some() {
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
            .children((0..FEWEST_PLACES).map(|_| calyx_engine::ui::sized_box()));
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

    fn tile(&self, theme: &Theme, (name, kind, preview): (&str, &str, Preview)) -> Element {
        let muted = theme.colors.muted.on;
        let (width, picture) = match preview {
            Preview::Tank => (84.0, scene::tank()),
            Preview::Ball(color) => (56.0, scene::ball(color)),
            Preview::Icon(name) => (30.0, icon(name, 30.0, muted)),
        };
        let height = if width == 30.0 { 30.0 } else { 56.0 };
        let preview = container()
            .width(UiLength::Fill)
            .height(UiLength::Px(PREVIEW_HEIGHT))
            .background(theme.colors.muted.color)
            .radius(CornerRadius::all(theme.corners.sm))
            .child(
                calyx_engine::ui::stack()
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
            .look(theme.list_row)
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
        for &(name, kind, _) in &self.files {
            if frame.clicked(tile_id(name)) {
                self.selected = Some(name);
                if kind == FOLDER {
                    self.folder = Some(name);
                }
            }
        }
        if frame.clicked(UP) {
            self.folder = None;
        }
    }
}
