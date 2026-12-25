//! The content browser: the folders and files of the project's assets.

mod listing;

use std::cell::RefCell;
use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use calyx_engine::assets::animation_graph::AnimationGraph;
use calyx_engine::ui::gamepad::GamepadButton;
use calyx_engine::ui::{
    button, column, container, fitted_text, icon_button, image, row, stack, text, AlignItems,
    Anchor, CornerRadius, EdgeInsets, Element, List, Menu, MenuItem, Slider, Split, Theme,
    UiContext, UiCursor, UiFrame, UiImage, UiInput, UiKey, UiKeyboardEvent, UiLength, UiPoint,
    UiRect,
};

use uuid::Uuid;

pub(crate) use self::listing::FolderListings;
use self::listing::{file_name_str, ListedEntry};
use crate::panel::Panel;
use crate::reflect_ui::asset_inspector::{AssetInspectorAction, AssetMenuItem};
use crate::reflect_ui::assets::post_process_profile_inspector::PostProcessProfileInspector;
use crate::reflect_ui::assets::prefab_inspector::PrefabInspector;
use crate::reflect_ui::assets::shader_inspector::ShaderInspector;
use crate::scene_edit::SceneEdit;
use crate::selection::{Selection, SelectionType};
use crate::thumbnail::{
    ThumbnailPriority, ThumbnailView, ThumbnailViewCache, THUMBNAIL_MAX_SIZE, THUMBNAIL_MIN_SIZE,
};
use crate::ui::theme::{
    self, caption, crumb_look, icon, quiet, quiet_look, row_look, search_field, searched, strong,
    tool, CONTROL_HEIGHT, POPUP_MOTION, ROW_ARROW, ROW_GAP, ROW_ICON, TREE_INDENT,
};
use crate::ui::{place_of, Held, Screen};
use crate::EditorAppState;

const SEARCH: &str = "assets/search";
const SIZE: &str = "assets/size";
const CREATE: &str = "assets/create";
const PARTS: &str = "assets/parts";
const FOLDERS: &str = "assets/folders";
const FOLDER: &str = "assets/folder/";
const ARROW: &str = "assets/arrow/";
const CRUMB: &str = "assets/path/";
const OPEN_FOLDER: &str = "assets/open_folder";
const GRID: &str = "assets/grid";
const PLACE: &str = "assets";
/// The space around the tiles.
const SPACE: &str = "assets/space";
const TILE: &str = "assets/tile/";
const MENU: &str = "assets/menu";
const OPEN: &str = "assets/menu/open";
/// An item of the menu that the inspector of the asset adds, by its place there.
const EXTRA: &str = "assets/menu/extra/";
const NEW_ANIMATION_GRAPH: &str = "assets/menu/new-animation-graph";
const NEW_POST_PROCESS_PROFILE: &str = "assets/menu/new-post-process-profile";
/// The key of the image of a thumbnail starts with this and ends with the asset's id.
const THUMBNAIL: &str = "thumbnail/";

/// What the files with an extension are, and the icon that stands for one without a
/// thumbnail.
const KINDS: [(&[&str], &str, &str); 10] = [
    (&["cxscene"], "Scene", "scene"),
    (&["cxprefab"], "Prefab", "cube"),
    (&["cxmat"], "Material", "file"),
    (&["cxanim"], "Animation graph", "file"),
    (&["cxpostfx"], "Post process profile", "file"),
    (&["fbx", "obj", "gltf", "glb"], "Model", "cube"),
    (
        &["png", "jpg", "jpeg", "tga", "bmp", "hdr", "exr"],
        "Texture",
        "file",
    ),
    (&["cxinput"], "Input actions", "file"),
    (&["wgsl"], "Shader", "file"),
    (&["wav", "ogg", "mp3", "flac"], "Sound", "file"),
];

/// The panel with the [`AssetBrowser`].
pub struct PanelContentBrowser {
    browser: AssetBrowser,
}

impl PanelContentBrowser {
    pub fn new(root_path: impl Into<PathBuf>) -> Self {
        Self {
            browser: AssetBrowser::new(root_path.into()),
        }
    }
}

impl Panel for PanelContentBrowser {
    fn screen(&self) -> Option<&dyn Screen> {
        Some(&self.browser)
    }

    fn screen_mut(&mut self) -> Option<&mut dyn Screen> {
        Some(&mut self.browser)
    }

    fn tools(&self, theme: &Theme, _state: &EditorAppState) -> Vec<Element> {
        let create = tool(theme, "plus")
            .id(CREATE)
            .tooltip(text("Create an asset in this folder"));
        vec![create]
    }
}

/// The menu that is open.
enum OpenMenu {
    /// What to create in the open folder.
    Create(UiPoint),
    Asset {
        id: Uuid,
        at: UiPoint,
        extra: Vec<AssetMenuItem>,
    },
}

/// A folder in the tree of folders.
struct FolderRow {
    path: PathBuf,
    depth: usize,
    /// Whether the folders in it show. Without any there is none.
    is_open: Option<bool>,
}

/// The folder tree, and the files of the open folder as tiles. A click selects a tile. A
/// double-click, Enter, or A on a gamepad for the selected one opens it.
struct AssetBrowser {
    root: PathBuf,
    /// The open folder.
    folder: PathBuf,
    /// The selected file or folder of the grid.
    selected: Option<PathBuf>,
    query: String,
    /// How wide and high the thumbnails are.
    size: f32,
    /// Whether the search had room beside the path in the last frame.
    is_wide: bool,
    /// How the tree and the grid share the panel.
    shares: [f32; 2],
    listings: FolderListings,
    /// The folders of the tree that show the folders in them.
    open: HashSet<PathBuf>,
    folders: Vec<FolderRow>,
    /// What the grid shows.
    entries: Rc<[ListedEntry]>,
    /// The thumbnails drawn, asked for again only when something changed. A cell, as the
    /// tiles in view are known only while they are built.
    thumbnails: RefCell<ThumbnailViewCache>,
    menu: Option<OpenMenu>,
    /// Where the browser was in the last frame.
    place: UiRect,
    /// Whether the last press of the pointer was in it.
    is_active: bool,
    /// What the input held in this frame that opens what it is on.
    double_clicked: bool,
    pressed_enter: bool,
    pressed_gamepad: bool,
}

/// `path` under `root` in an element id, with the same separator on every system.
fn id_of(part: &str, root: &Path, path: &Path) -> String {
    let path = path.strip_prefix(root).unwrap_or(path);
    format!("{part}{}", path.to_string_lossy().replace('\\', "/"))
}

/// Whether `id` is that of `path`, whose ids start with `part`.
fn is_id_of(id: &str, part: &str, root: &Path, path: &Path) -> bool {
    id.starts_with(part) && id == id_of(part, root, path)
}

/// What a file is and its icon.
fn kind_of(entry: &ListedEntry) -> Option<(&'static str, &'static str)> {
    if entry.is_dir {
        return Some(("Folder", "folder"));
    }
    let extension = entry.path.extension()?.to_str()?.to_lowercase();
    let kind = KINDS
        .iter()
        .find(|(extensions, ..)| extensions.contains(&extension.as_str()))?;
    Some((kind.1, kind.2))
}

impl AssetBrowser {
    fn new(root: PathBuf) -> Self {
        Self {
            folder: root.clone(),
            root,
            selected: None,
            query: String::new(),
            size: theme::THUMBNAIL,
            is_wide: true,
            shares: [0.22, 0.78],
            listings: FolderListings::default(),
            open: HashSet::new(),
            folders: Vec::new(),
            entries: Rc::from([]),
            thumbnails: RefCell::default(),
            menu: None,
            place: UiRect::ZERO,
            is_active: false,
            double_clicked: false,
            pressed_enter: false,
            pressed_gamepad: false,
        }
    }

    fn collect_folders(&mut self, folder: &Path, depth: usize) {
        for path in self.listings.subfolders(folder).iter() {
            let has_folders = !self.listings.subfolders(path).is_empty();
            let is_open = self.open.contains(path);
            self.folders.push(FolderRow {
                path: path.clone(),
                depth,
                is_open: has_folders.then_some(is_open),
            });
            if has_folders && is_open {
                self.collect_folders(path, depth + 1);
            }
        }
    }

    /// Requests the thumbnail of the asset and returns what to draw.
    fn thumbnail(&self, state: &EditorAppState, asset_id: Uuid) -> ThumbnailView {
        self.thumbnails.borrow_mut().view(asset_id, || {
            let registry = state.session.game.registries.assets();
            let handle = state.thumbnails.handle();
            handle.view_for_asset(registry, asset_id, ThumbnailPriority::Normal)
        })
    }

    /// The path of the open folder, the search and what else acts on the files.
    fn toolbar(&self, theme: &Theme) -> Element {
        let size = Slider::new(
            SIZE,
            self.size,
            THUMBNAIL_MIN_SIZE as f32..=THUMBNAIL_MAX_SIZE as f32,
        )
        .build()
        .width(UiLength::Px(theme::SIZE_SLIDER_WIDTH))
        .height(UiLength::Px(CONTROL_HEIGHT))
        .flex_shrink(0.0)
        .tooltip(text("Thumbnail size"));
        let search = search_field(theme, SEARCH, &self.query, "Search in this folder");
        let line = || {
            row()
                .width(UiLength::Fill)
                .gap(theme.spacing.md)
                .align_items(AlignItems::Center)
        };
        let lines = if self.is_wide {
            let width = UiLength::Px(theme::ASSET_SEARCH_WIDTH);
            let search = search.width(width).flex_shrink(0.0);
            vec![line().children([self.path(theme), search, size])]
        } else {
            vec![
                line().children([self.path(theme), size]),
                line().child(search),
            ]
        };
        column()
            .width(UiLength::Fill)
            .padding(EdgeInsets {
                bottom: theme.spacing.xs,
                ..EdgeInsets::all(theme.spacing.md)
            })
            .gap(theme.spacing.xs)
            .flex_shrink(0.0)
            .children(lines)
    }

    /// The folders from the root to the open one.
    fn path(&self, theme: &Theme) -> Element {
        let spacing = theme.spacing;
        let mut folders: Vec<_> = self
            .folder
            .ancestors()
            .take_while(|folder| folder.starts_with(&self.root))
            .collect();
        folders.reverse();
        let name = |folder: &Path| file_name_str(folder).unwrap_or("Assets").to_owned();
        let last = folders.pop().map(name).unwrap_or_default();
        let gap_before_name = if folders.is_empty() { 0.0 } else { spacing.md };
        let around = folders.into_iter().flat_map(|folder| {
            let crumb = button(name(folder))
                .id(id_of(CRUMB, &self.root, folder))
                .look(crumb_look(theme))
                .padding(EdgeInsets::symmetric(spacing.xs, 0.0))
                .margin(EdgeInsets::symmetric(-spacing.xs, 0.0))
                .radius(CornerRadius::all(theme.corners.sm))
                .flex_shrink(0.0);
            let next = icon("right", ROW_ARROW, theme.colors.muted.on).flex_shrink(0.0);
            [crumb, next]
        });
        // In a narrow panel the folders around are cut off, and the name of the open one stays.
        // The space on the left is for the edge of the first button.
        let around = row()
            .height(UiLength::Fill)
            .clip(true)
            .padding(EdgeInsets {
                left: spacing.xs,
                right: gap_before_name,
                ..EdgeInsets::ZERO
            })
            .margin(EdgeInsets {
                left: -spacing.xs,
                ..EdgeInsets::ZERO
            })
            .gap(spacing.md)
            .align_items(AlignItems::Center)
            .children(around);
        let name = fitted_text(last, theme.text.body.size)
            .id(OPEN_FOLDER)
            .text_style(theme.text.body)
            .font(theme.text.title.font)
            .flex_shrink(0.0)
            .max_width(UiLength::Percent(1.0));
        row()
            .width(UiLength::Fill)
            .height(UiLength::Px(CONTROL_HEIGHT))
            .clip(true)
            .padding(EdgeInsets::symmetric(spacing.sm, 0.0))
            .align_items(AlignItems::Center)
            .child(around)
            .child(name)
    }

    fn folder_row(&self, theme: &Theme, folder: &FolderRow) -> Element {
        let is_chosen = folder.path == self.folder;
        let muted = theme.colors.muted.on;
        let color = if is_chosen {
            theme.colors.primary.color
        } else {
            muted
        };
        let arrow = folder.is_open.map_or_else(container, |is_open| {
            icon_button(if is_open { "down" } else { "right" })
                .id(id_of(ARROW, &self.root, &folder.path))
                .look(quiet_look(theme))
                .padding(EdgeInsets::ZERO)
                .tab_stop(false)
        });
        let side = UiLength::Px(ROW_ARROW);
        row()
            .id(id_of(FOLDER, &self.root, &folder.path))
            .cursor(UiCursor::Hand)
            .look(row_look(theme))
            .selected(is_chosen)
            .padding(EdgeInsets {
                left: theme.spacing.sm + TREE_INDENT * folder.depth as f32,
                right: theme.spacing.xs,
                ..EdgeInsets::ZERO
            })
            .gap(theme.spacing.sm)
            .align_items(AlignItems::Center)
            .radius(CornerRadius::all(theme.corners.sm))
            .children([
                arrow.width(side).height(side).flex_shrink(0.0),
                icon("folder", ROW_ICON, color).flex_shrink(0.0),
                text(file_name_str(&folder.path).unwrap_or_default()).width(UiLength::Fill),
            ])
    }

    fn tile(&self, theme: &Theme, state: &EditorAppState, entry: &ListedEntry) -> Element {
        let thumbnail = match entry.asset_id {
            Some(asset_id) => self.thumbnail(state, asset_id),
            None => ThumbnailView::Unsupported,
        };
        let kind = kind_of(entry);
        let picture = match (&thumbnail, entry.asset_id) {
            (ThumbnailView::Ready(_), Some(asset_id)) => {
                let side = UiLength::Px(self.size);
                image(format!("{THUMBNAIL}{asset_id}"))
                    .width(side)
                    .height(side)
            }
            _ => {
                let color = if thumbnail == ThumbnailView::Loading {
                    theme.list_row.disabled.text
                } else {
                    theme.colors.muted.on
                };
                let side = (0.4 * self.size).min(theme::LARGEST_ICON);
                icon(kind.map_or("file", |(_, icon)| icon), side, color)
            }
        };
        let failed = matches!(thumbnail, ThumbnailView::Failed(_)).then(|| {
            strong(theme, "!")
                .text_color(theme::ERROR)
                .margin(EdgeInsets::symmetric(theme.spacing.md, theme.spacing.xs))
                .anchor(Anchor::BottomRight)
        });
        let preview = stack()
            .width(UiLength::Fill)
            .height(UiLength::Px(self.size))
            .background(theme.colors.muted.color)
            .radius(CornerRadius::all(theme.corners.sm))
            .child(picture.anchor(Anchor::Center))
            .children(failed);
        // Under the name is what the file is, so its extension is not needed.
        let name = match kind {
            Some(_) if !entry.is_dir => entry.path.file_stem().and_then(|name| name.to_str()),
            _ => None,
        };
        let name = name.unwrap_or(entry.name());
        let kind = kind.map_or("File", |(name, _)| name);
        let mut hint = match self.query.is_empty() {
            true => entry.name().to_owned(),
            // Where it is, as the search goes through every folder in the open one.
            false => id_of("", &self.folder, &entry.path),
        };
        if let Some(more) = thumbnail.hover_text() {
            hint = format!("{hint}\n{more}");
        }
        let line = EdgeInsets::symmetric(theme.spacing.xs, 0.0);
        column()
            .id(id_of(TILE, &self.root, &entry.path))
            .cursor(UiCursor::Hand)
            .look(row_look(theme))
            .selected(self.is_selected(state, entry))
            .padding(EdgeInsets::all(theme.spacing.sm))
            .gap(theme.spacing.xs)
            .radius(CornerRadius::all(theme.corners.md))
            .tooltip(text(hint))
            .children([
                preview,
                text(name).width(UiLength::Fill).padding(line),
                caption(theme, kind).width(UiLength::Fill).padding(line),
            ])
    }

    fn grid(&self, ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element {
        let around = 2.0 * theme.spacing.sm;
        let height = self.size + around + 2.0 * theme.spacing.xs + theme::TILE_TEXT;
        let tiles = List::grid(GRID, self.size + around, height, self.entries.len())
            .gap(theme.spacing.xs)
            .build(ui, |index| self.tile(theme, state, &self.entries[index]))
            .width(UiLength::Fill);
        let nothing = self.entries.is_empty().then(|| {
            let note = if self.query.is_empty() {
                "This folder is empty."
            } else {
                "No asset matches."
            };
            quiet(theme, note).padding(EdgeInsets::all(theme.spacing.sm))
        });
        column()
            .id(SPACE)
            .tab_stop(false)
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .padding(EdgeInsets {
                left: theme.spacing.md,
                right: theme.spacing.md,
                bottom: theme.spacing.xs,
                ..EdgeInsets::ZERO
            })
            .children(nothing)
            .child(tiles)
    }

    fn menu(&self, state: &EditorAppState, menu: &OpenMenu) -> Element {
        let (at, items) = match menu {
            OpenMenu::Create(at) => (
                *at,
                vec![
                    MenuItem::new(NEW_ANIMATION_GRAPH, "New Animation Graph"),
                    MenuItem::new(NEW_POST_PROCESS_PROFILE, "New Post Process Profile"),
                ],
            ),
            OpenMenu::Asset { id, at, extra } => {
                let mut open = MenuItem::new(OPEN, "Open");
                if let Some(reason) = state.asset_open_unavailable_reason(*id) {
                    open = open.disabled(reason);
                }
                let mut items = vec![open];
                if !extra.is_empty() {
                    items.push(MenuItem::separator());
                }
                items.extend(extra.iter().enumerate().map(|(index, extra)| {
                    let item = MenuItem::new(format!("{EXTRA}{index}"), extra.label);
                    match extra.unavailable {
                        Some(reason) => item.disabled(reason),
                        None => item,
                    }
                }));
                (*at, items)
            }
        };
        Menu::new(MENU)
            .at(at)
            .items(items)
            .build()
            .enter(POPUP_MOTION)
            .leave(POPUP_MOTION)
    }

    fn update_menu(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        for (id, response) in &frame.responses {
            let Some(at) = response.right_clicked else {
                continue;
            };
            if id.as_str() == SPACE {
                self.menu = Some(OpenMenu::Create(at));
                return;
            }
            if let Some(entry) = self.entry_of(id.as_str()).cloned() {
                self.select(state, &entry);
                self.menu = entry.asset_id.map(|id| OpenMenu::Asset {
                    id,
                    at,
                    extra: extra_items(state, id, &entry.path),
                });
                return;
            }
        }
        if frame.clicked(CREATE) {
            let create = frame.layout.find(&CREATE.into());
            self.menu = create.map(|it| {
                let below = UiPoint::new(it.rect.min.x, it.rect.max.y);
                OpenMenu::Create(below)
            });
            return;
        }
        if frame.clicked(NEW_ANIMATION_GRAPH) {
            create_animation_graph(&self.folder);
        }
        if frame.clicked(NEW_POST_PROCESS_PROFILE) {
            if let Err(error) = PostProcessProfileInspector::create_in_folder(&self.folder) {
                log::error!("Failed to create a post-process profile: {error}");
            }
        }
        if let Some(OpenMenu::Asset { id, extra, .. }) = &self.menu {
            let mut extra = extra.iter().enumerate();
            let picked = extra.find(|(index, _)| frame.clicked(format!("{EXTRA}{index}")));
            if frame.clicked(OPEN) {
                state.open_asset(*id);
            } else if let Some((_, item)) = picked {
                run(state, item.action);
            }
        }
        if frame.close_requested(MENU) {
            self.menu = None;
        }
    }

    /// The file or folder of the tile with the element `id`.
    fn entry_of(&self, id: &str) -> Option<&ListedEntry> {
        let path = id.strip_prefix(TILE)?;
        let path = self.root.join(path);
        self.entries.iter().find(|entry| entry.path == path)
    }

    fn is_selected(&self, state: &EditorAppState, entry: &ListedEntry) -> bool {
        let is_last = self.selected.as_ref() == Some(&entry.path);
        let selection = &state.session.selection;
        match entry.asset_id {
            _ if entry.is_dir => is_last,
            Some(id) => selection.contains(SelectionType::Asset, id),
            // A file that is not an asset has no selection of its own; it stays
            // highlighted until something else is selected.
            None => is_last && selection.is(SelectionType::None),
        }
    }

    fn select(&mut self, state: &mut EditorAppState, entry: &ListedEntry) {
        let selection = entry
            .asset_id
            .map(|id| Selection::from_id(SelectionType::Asset, id));
        state.session.selection = selection.unwrap_or_else(Selection::none);
        self.selected = Some(entry.path.clone());
    }

    /// Opens a folder here, and an asset where assets of its type open. A file that is no
    /// asset has nothing to open.
    fn open(&mut self, state: &mut EditorAppState, entry: &ListedEntry) {
        if entry.is_dir {
            self.go_to(state, entry.path.clone());
        } else if let Some(id) = entry.asset_id {
            state.open_asset(id);
        }
    }

    fn go_to(&mut self, state: &mut EditorAppState, folder: PathBuf) {
        // The tree shows the open folder.
        let around = folder.ancestors().skip(1);
        let around = around.take_while(|it| it.starts_with(&self.root));
        self.open.extend(around.map(Path::to_path_buf));
        if folder != self.folder {
            self.folder = folder;
            self.selected = None;
            self.query.clear();
            state.session.selection = Selection::none();
        }
    }

    /// Acts on the clicks on tiles, and on Enter.
    fn update_tiles(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        let mut clicked = frame.clicked_ids();
        if let Some(entry) = clicked.find_map(|id| self.entry_of(id.as_str())).cloned() {
            let was_selected = self.is_selected(state, &entry);
            self.select(state, &entry);
            let opens =
                self.double_clicked || self.pressed_enter || self.pressed_gamepad && was_selected;
            if opens {
                self.open(state, &entry);
            }
            return;
        }
        // Enter clicks a tile only while its focus shows, which it does not after a click
        // with the pointer. The selected tile can also be out of view, without focus.
        let is_meant = match frame.focused() {
            Some(id) => id.as_str().starts_with(TILE),
            None => self.is_active,
        };
        if self.pressed_enter && is_meant && frame.dialog.is_none() {
            let selected = self.entries.iter().find(|it| self.is_selected(state, it));
            if let Some(entry) = selected.cloned() {
                self.open(state, &entry);
            }
        }
    }

    fn update_folders(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        for id in frame.clicked_ids().map(|id| id.as_str()) {
            let is_at = |part, path: &Path| is_id_of(id, part, &self.root, path);
            let row = self.folders.iter().map(|row| &row.path);
            if let Some(path) = row.clone().find(|path| is_at(FOLDER, path)).cloned() {
                // A click on the open folder goes back to the root.
                let folder = if path == self.folder {
                    self.root.clone()
                } else {
                    path
                };
                self.go_to(state, folder);
                return;
            }
            if let Some(path) = row.clone().find(|path| is_at(ARROW, path)).cloned() {
                if !self.open.remove(&path) {
                    self.open.insert(path);
                }
                return;
            }
            let crumb = self.folder.ancestors().find(|path| is_at(CRUMB, path));
            if let Some(path) = crumb.map(Path::to_path_buf) {
                self.go_to(state, path);
                return;
            }
        }
    }
}

/// The folder whose assets the panel shows: the project's own.
fn root_of(state: &EditorAppState) -> PathBuf {
    let registry = state.session.game.registries.assets();
    registry
        .asset_paths()
        .first()
        .cloned()
        .unwrap_or_else(|| registry.root_path().clone())
}

fn create_animation_graph(folder: &Path) {
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(folder.join("untitled.cxanim"));
    if let Ok(file) = file {
        let writer = BufWriter::new(file);
        let _ = serde_json::to_writer_pretty(writer, &AnimationGraph::default());
    }
}

/// What the inspector of the asset adds to its menu.
fn extra_items(state: &EditorAppState, asset_id: Uuid, path: &Path) -> Vec<AssetMenuItem> {
    let registry = state.session.game.registries.assets();
    let extension = path.extension().and_then(|extension| extension.to_str());
    let ty = extension.and_then(|extension| registry.asset_type_uuid_from_ext(extension));
    let inspector = ty.and_then(|ty| state.inspector_registry.asset_inspector_lookup(ty));
    inspector.map_or_else(Vec::new, |it| it.menu_items(&state.session, asset_id))
}

fn run(state: &mut EditorAppState, action: AssetInspectorAction) {
    match action {
        AssetInspectorAction::ImportPrefab(asset_id) => {
            let mut edit = SceneEdit::begin("Import prefab");
            PrefabInspector::import(&mut edit, &mut state.session.game, asset_id);
            state.session.commit_scene_edit(edit);
        }
        AssetInspectorAction::UpdatePrefabInstances(asset_id) => {
            if let Err(error) = state.session.update_prefab_instances(Some(asset_id)) {
                log::error!("{error}");
            }
        }
        AssetInspectorAction::CreateMaterial(asset_id) => {
            ShaderInspector::create_material(&mut state.session, asset_id, state.pick_file);
        }
    }
}

impl Screen for AssetBrowser {
    fn prepare(&mut self, input: &mut UiInput, held: Held, state: &mut EditorAppState) {
        self.double_clicked = input.double_clicked;
        self.pressed_enter = input.keyboard.contains(&UiKeyboardEvent::Key(UiKey::Enter));
        self.pressed_gamepad = input.gamepad.button(GamepadButton::South).just_pressed();
        let is_here = |point| self.place.contains(point);
        let is_pointed = input.pointer_position.is_some_and(is_here);
        if input.pointer_down {
            self.is_active = is_pointed;
        }
        if is_pointed {
            let size = self.size * held.zoom;
            self.size = size.clamp(THUMBNAIL_MIN_SIZE as f32, THUMBNAIL_MAX_SIZE as f32);
        }

        self.root = root_of(state);
        if !self.folder.starts_with(&self.root) {
            self.folder = self.root.clone();
            self.selected = None;
            self.open.clear();
            state.session.selection = Selection::none();
        }
        let registry = state.session.game.registries.assets();
        self.listings.refresh(registry);
        let thumbnails = self.thumbnails.get_mut();
        thumbnails.begin_frame(registry, &state.thumbnails.handle(), Instant::now());
        self.entries = if self.query.is_empty() {
            self.listings.entries(&self.folder, registry)
        } else {
            self.listings.search(&self.folder, &self.query, registry)
        };
        self.folders.clear();
        self.collect_folders(&self.root.clone(), 0);
    }

    fn build(&self, ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element {
        let folders = List::new(FOLDERS, CONTROL_HEIGHT, self.folders.len())
            .gap(ROW_GAP)
            .build(ui, |index| self.folder_row(theme, &self.folders[index]))
            .width(UiLength::Fill)
            .height(UiLength::Fill);
        let folders = column()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .padding(EdgeInsets::all(theme.spacing.md))
            .child(folders);
        let files = column()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .children([self.toolbar(theme), self.grid(ui, theme, state)]);
        let parts = Split::row(PARTS)
            .pane(self.shares[0], theme::LEAST_FOLDERS, folders)
            .pane(self.shares[1], theme::LEAST_FILES, files)
            .build();
        let menu = self.menu.as_ref().map(|menu| self.menu(state, menu));
        column()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .id(PLACE)
            .tab_stop(false)
            .child(parts)
            .children(menu)
    }

    fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        self.place = place_of(frame, PLACE).unwrap_or(self.place);
        self.is_wide = place_of(frame, SPACE).is_none_or(|it| it.width() >= theme::WIDE_ASSETS);
        if let Some(query) = searched(frame, SEARCH, &self.query) {
            self.query = query;
        }
        if let Some(size) = frame.slider(SIZE) {
            self.size = size.round();
        }
        if let Some(shares) = frame.split(PARTS) {
            self.shares.copy_from_slice(shares);
        }
        self.update_tiles(frame, state);
        self.update_folders(frame, state);
        self.update_menu(frame, state);
    }

    fn image(&mut self, key: &str, state: &mut EditorAppState) -> Option<UiImage> {
        let asset_id = key.strip_prefix(THUMBNAIL)?.parse().ok()?;
        let texture = self.thumbnail(state, asset_id).texture_id();
        Some(texture.map_or(UiImage::Loading, UiImage::Texture))
    }
}

#[cfg(test)]
mod tests;
