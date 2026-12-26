//! The objects panel: the tree of the objects in the scene.

mod rows;

use std::collections::HashSet;
use std::io::BufWriter;
use std::path::Path;

use calyx_engine::component::{
    ComponentCamera, ComponentDirectionalLight, ComponentPointLight, ComponentSpotLight,
};
use calyx_engine::scene::{GameObject, Scene, SiblingDir};
use calyx_engine::ui::{
    column, container, icon_button, row, stack, text, AlignItems, Anchor, CornerRadius, DragPhase,
    EdgeInsets, Element, FocusRequest, List, Menu, MenuItem, ScrollRequest, Theme, UiContext,
    UiCursor, UiFrame, UiInput, UiKey, UiKeyboardEvent, UiLength, UiPoint,
};

use uuid::Uuid;

use self::rows::{collect_rows, Row};
use crate::commands;
use crate::file_dialog::FileDialog;
use crate::panel::Panel;
use crate::session::EditorSession;
use crate::ui::theme::{
    icon, option_look, quiet, quiet_look, search_field, searched, tool, CONTROL_HEIGHT,
    POPUP_MOTION, ROW_ARROW, ROW_BUTTON, ROW_BUTTON_MARGIN, ROW_GAP, ROW_ICON, TREE_INDENT,
};
use crate::ui::{Held, Screen, OBJECT};
use crate::{EditorAppState, Selection, SelectionType};

const SEARCH: &str = "objects/search";
const CREATE: &str = "objects/create";
const LIST: &str = "objects/list";
/// The space under the last row.
const REST: &str = "objects/rest";
const ROW: &str = "objects/row/";
const ARROW: &str = "objects/arrow/";
const EYE: &str = "objects/eye/";
const MENU: &str = "objects/menu";
const SAVE_AS_PREFAB: &str = "objects/menu/save-as-prefab";
const DELETE: &str = "objects/menu/delete";
const CREATE_CHILD: &str = "objects/menu/create";

/// The part of a row at its top and at its bottom that stands for the place before or
/// after it.
const EDGE: f32 = 0.25;

/// The panel with the [`ObjectTree`].
#[derive(Default)]
pub struct PanelSceneHierarchy {
    tree: ObjectTree,
}

impl Panel for PanelSceneHierarchy {
    fn screen(&self) -> &dyn Screen {
        &self.tree
    }

    fn screen_mut(&mut self) -> &mut dyn Screen {
        &mut self.tree
    }

    fn tools(&self, theme: &Theme, _state: &EditorAppState) -> Vec<Element> {
        let create = tool(theme, "plus")
            .id(CREATE)
            .tooltip(text("Add an object, inside the selected one"));
        vec![create]
    }
}

/// Where the dragged objects would go.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Before(Uuid),
    Into(Uuid),
    After(Uuid),
    /// After every object at the root of the scene.
    Last,
}

/// The objects of the scene as rows that open, close, hide their object and are selected
/// with the pointer, the keyboard or a gamepad.
///
/// A click selects one object. With Ctrl it adds or removes one, and with Shift it selects
/// all up to it. A second click opens or closes the row. The arrows go through the rows,
/// Space adds or removes one, and Ctrl+A selects all.
#[derive(Default)]
struct ObjectTree {
    query: String,
    open: HashSet<Uuid>,
    /// The rows of this frame.
    rows: Vec<Row>,
    /// Where a range starts.
    anchor: Option<Uuid>,
    /// The main selected object that the tree has already shown. Another one was selected
    /// elsewhere, such as in the scene view.
    revealed: Option<Uuid>,
    held: Held,
    /// The rows the pointer and focus are on, which show the button that hides.
    hovered: Option<Uuid>,
    focused: Option<Uuid>,
    /// The objects that are dragged, and where they would go.
    dragged: Vec<GameObject>,
    place: Option<Place>,
    /// The object the open menu is for, and where it opened.
    menu: Option<(Uuid, UiPoint)>,
    /// The object whose row comes into view next, and the one that also gets focus.
    scroll: Option<Uuid>,
    focus: Option<Uuid>,
}

fn row_id(object: Uuid) -> String {
    format!("{ROW}{object}")
}

/// The object of the element `id`, whose id starts with `part`.
fn object_of(id: &str, part: &str) -> Option<Uuid> {
    id.strip_prefix(part)?.parse().ok()
}

/// The object of the row that has the element `id`.
fn object_near(id: &str) -> Option<Uuid> {
    let mut parts = [ROW, ARROW, EYE].into_iter();
    parts.find_map(|part| object_of(id, part))
}

/// The scene the editor shows.
fn scene(state: &EditorAppState) -> &Scene {
    state.session.game.scenes.simulation_scene()
}

/// The selected objects that are in the scene, the main one first.
fn selected_objects(state: &EditorAppState) -> Vec<GameObject> {
    let selection = &state.session.selection;
    if !selection.is(SelectionType::GameObject) {
        return Vec::new();
    }
    let scene = scene(state);
    selection.iter().filter_map(|id| scene.find(id)).collect()
}

fn icon_of(scene: &Scene, object: GameObject) -> &'static str {
    if scene.has::<ComponentCamera>(object) {
        "camera"
    } else if scene.has::<ComponentDirectionalLight>(object)
        || scene.has::<ComponentPointLight>(object)
        || scene.has::<ComponentSpotLight>(object)
    {
        "sun"
    } else {
        "cube"
    }
}

impl ObjectTree {
    fn select(&mut self, state: &mut EditorAppState, objects: impl IntoIterator<Item = Uuid>) {
        let selection = Selection::from_iter(SelectionType::GameObject, objects.into_iter());
        self.revealed = selection.first(SelectionType::GameObject);
        state.session.selection = selection;
    }

    fn select_only(&mut self, state: &mut EditorAppState, object: Uuid) {
        self.select(state, [object]);
        self.anchor = Some(object);
    }

    /// Adds the object to the selection as its main one, or takes it out.
    fn select_too(&mut self, state: &mut EditorAppState, object: Uuid) {
        let selection = &state.session.selection;
        let is_selected = selection.contains(SelectionType::GameObject, object);
        let others = selection
            .iter()
            .filter(|it| *it != object && selection.is(SelectionType::GameObject));
        let main = (!is_selected).then_some(object);
        let objects: Vec<_> = main.into_iter().chain(others).collect();
        self.select(state, objects);
        self.anchor = Some(object);
    }

    /// Selects the rows between where the range starts and the object, which is the main
    /// one.
    fn select_up_to(&mut self, state: &mut EditorAppState, object: Uuid) {
        let place = |object: Uuid| self.rows.iter().position(|row| row.id == object);
        let Some(end) = place(object) else {
            return;
        };
        let start = self.anchor.and_then(place).unwrap_or(end);
        let between = &self.rows[start.min(end)..=start.max(end)];
        let between = between.iter().map(|row| row.id);
        let objects: Vec<_> = std::iter::once(object).chain(between).collect();
        self.select(state, objects);
    }

    /// Opens the rows around the main selected object and brings it into view, unless the
    /// tree has shown it already.
    fn reveal_selected(&mut self, state: &EditorAppState) {
        let main = state.session.selection.first(SelectionType::GameObject);
        if main == self.revealed {
            return;
        }
        self.revealed = main;
        self.anchor = main;
        if let Some(object) = main {
            self.show(scene(state), object);
        }
    }

    /// Opens the rows around the object and brings it into view.
    fn show(&mut self, scene: &Scene, object: Uuid) {
        let Some(game_object) = scene.find(object) else {
            return;
        };
        let around = scene
            .ancestors(game_object)
            .map(|object| scene.uuid(object));
        self.open.extend(around);
        self.scroll = Some(object);
    }

    /// The objects that a drag, a menu item or the eye of the row of `object` acts on:
    /// the selected ones when it is one of them, in the order of the tree, or else it
    /// alone.
    fn objects_with(&self, state: &EditorAppState, object: Uuid) -> Vec<GameObject> {
        let scene = scene(state);
        let selection = &state.session.selection;
        if !selection.contains(SelectionType::GameObject, object) {
            return scene.find(object).into_iter().collect();
        }
        let mut objects = selected_objects(state);
        // Those in closed rows come last, in no special order.
        let place = |object: &GameObject| self.rows.iter().position(|row| row.object == *object);
        objects.sort_by_cached_key(|object| place(object).unwrap_or(usize::MAX));
        objects
    }

    fn toolbar(&self, theme: &Theme) -> Element {
        let search = search_field(theme, SEARCH, &self.query, "Search objects");
        row()
            .width(UiLength::Fill)
            .padding(EdgeInsets {
                bottom: theme.spacing.xs,
                ..EdgeInsets::all(theme.spacing.md)
            })
            .flex_shrink(0.0)
            .child(search)
    }

    /// The row with a line where the dragged objects would go, before or after it.
    fn marked_row(&self, theme: &Theme, state: &EditorAppState, row: &Row) -> Element {
        let anchor = match self.place {
            Some(Place::Before(object)) if object == row.id => Some(Anchor::TopLeft),
            Some(Place::After(object)) if object == row.id => Some(Anchor::BottomLeft),
            _ => None,
        };
        let line = anchor.map(|anchor| drop_line(theme).anchor(anchor));
        stack().child(self.row(theme, state, row)).children(line)
    }

    fn row(&self, theme: &Theme, state: &EditorAppState, row: &Row) -> Element {
        let scene = scene(state);
        let is_selected = state
            .session
            .selection
            .contains(SelectionType::GameObject, row.id);
        let is_near = self.hovered == Some(row.id);
        let takes_dragged = self.place == Some(Place::Into(row.id));
        let is_dragged = self
            .dragged
            .iter()
            .any(|it| *it == row.object || scene.ancestors(row.object).any(|around| around == *it));
        let is_visible = scene.is_visible(row.object);
        let hidden_by_parent = scene
            .ancestors(row.object)
            .any(|around| !scene.is_visible(around));
        let is_hidden = !is_visible || hidden_by_parent;
        let muted = theme.colors.muted.on;
        let mark = if is_selected {
            theme.colors.primary.color
        } else {
            muted
        };
        let color = if is_hidden || is_dragged {
            theme.list_row.disabled.text
        } else if row.is_match {
            theme.colors.surface.on
        } else {
            muted
        };
        let shows_eye = is_hidden || is_near || self.focused == Some(row.id);
        let eye = shows_eye.then(|| {
            let hint = match (hidden_by_parent, is_visible) {
                (true, _) => "A parent is hidden",
                (false, true) => "Hide",
                (false, false) => "Show",
            };
            icon_button(if is_hidden { "hidden" } else { "eye" })
                .id(format!("{EYE}{}", row.id))
                .look(quiet_look(theme))
                .width(UiLength::Px(ROW_BUTTON))
                .height(UiLength::Px(ROW_BUTTON))
                .padding(EdgeInsets::all(ROW_BUTTON_MARGIN))
                .flex_shrink(0.0)
                .disabled(hidden_by_parent)
                .tooltip(text(hint))
        });
        let build = |eye: Option<Element>| {
            let arrow = row.is_open.map_or_else(container, |is_open| {
                icon_button(if is_open { "down" } else { "right" })
                    .id(format!("{ARROW}{}", row.id))
                    .look(quiet_look(theme))
                    .padding(EdgeInsets::ZERO)
                    .tab_stop(false)
            });
            calyx_engine::ui::row()
                .id(row_id(row.id))
                .cursor(UiCursor::Hand)
                .look(option_look(
                    theme,
                    is_selected || takes_dragged,
                    is_near || takes_dragged,
                ))
                .width(UiLength::Fill)
                .height(UiLength::Fill)
                .padding(EdgeInsets {
                    left: theme.spacing.md + TREE_INDENT * row.depth as f32,
                    right: theme.spacing.xs,
                    ..EdgeInsets::ZERO
                })
                .gap(theme.spacing.sm)
                .align_items(AlignItems::Center)
                .radius(CornerRadius::all(theme.corners.sm))
                .children([
                    arrow
                        .width(UiLength::Px(ROW_ARROW))
                        .height(UiLength::Px(ROW_ARROW))
                        .flex_shrink(0.0),
                    icon(icon_of(scene, row.object), ROW_ICON, mark).flex_shrink(0.0),
                    text(scene.name(row.object))
                        .text_color(color)
                        .width(UiLength::Fill),
                ])
                .children(eye)
        };
        if !self.query.is_empty() {
            // A place among the objects found says nothing about the place in the scene.
            return build(eye);
        }
        let mut element = build(eye).draggable(OBJECT, row.id.to_string());
        if shows_eye {
            element = element.drag_picture(build(None));
        }
        // Nothing goes into itself.
        if is_dragged {
            element
        } else {
            element.accept_drops([OBJECT])
        }
    }

    fn menu(&self, state: &EditorAppState, object: Uuid, at: UiPoint) -> Element {
        let count = self.objects_with(state, object).len();
        let mut save = MenuItem::new(SAVE_AS_PREFAB, "Save as prefab");
        let mut delete = "Delete".to_owned();
        if count > 1 {
            save = save.disabled("Only one object can be saved as a prefab");
            delete = format!("Delete {count} objects");
        }
        Menu::new(MENU)
            .at(at)
            .items([
                save,
                MenuItem::new(DELETE, delete),
                MenuItem::new(CREATE_CHILD, "New Game Object"),
            ])
            .build()
            .enter(POPUP_MOTION)
            .leave(POPUP_MOTION)
    }

    fn update_menu(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        let mut right_clicks = frame.responses.iter().filter_map(|(id, response)| {
            Some((object_near(id.as_str())?, response.right_clicked?))
        });
        let opened = right_clicks.next();
        drop(right_clicks);
        if let Some((object, at)) = opened {
            if !(state.session.selection).contains(SelectionType::GameObject, object) {
                self.select_only(state, object);
            }
            self.menu = Some((object, at));
            return;
        }
        let Some((object, _)) = self.menu else {
            return;
        };
        if frame.close_requested(MENU) {
            self.menu = None;
        }
        let Some(game_object) = scene(state).find(object) else {
            self.menu = None;
            return;
        };
        if frame.clicked(SAVE_AS_PREFAB) {
            state.ask_for_file(FileDialog::SavePrefab(object));
        }
        if frame.clicked(DELETE) {
            let objects = self.objects_with(state, object);
            for object in commands::outermost(scene(state), &objects) {
                commands::delete_object(&mut state.session, object);
            }
        }
        if frame.clicked(CREATE_CHILD) {
            let created = self.create(state, Some(game_object));
            self.select_only(state, created);
        }
    }

    /// Adds an object under `parent` and brings its row into view.
    fn create(&mut self, state: &mut EditorAppState, parent: Option<GameObject>) -> Uuid {
        let created = commands::create_object(&mut state.session, None, parent);
        let scene = scene(state);
        let id = scene.uuid(created);
        self.show(scene, id);
        id
    }

    /// Follows the objects the pointer drags, and moves them where they are dropped.
    fn update_drag(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        self.dragged.clear();
        self.place = None;
        let Some(drag) = frame.drag.as_ref().filter(|it| it.value.kind == OBJECT) else {
            return;
        };
        let Ok(object) = drag.value.value.parse() else {
            return;
        };
        let objects = self.objects_with(state, object);
        let objects = commands::outermost(scene(state), &objects);
        let place = drag.target.as_ref().and_then(|target| {
            if target.id.as_str() == REST {
                return Some(Place::Last);
            }
            let object = object_of(target.id.as_str(), ROW)?;
            Some(match target.at.y {
                down if down < EDGE => Place::Before(object),
                down if down > 1.0 - EDGE => Place::After(object),
                _ => Place::Into(object),
            })
        });
        match (drag.phase, place) {
            (DragPhase::Moving, place) => (self.dragged, self.place) = (objects, place),
            (DragPhase::Dropped, Some(place)) => self.move_to(state, &objects, place),
            _ => {}
        }
    }

    fn move_to(&mut self, state: &mut EditorAppState, objects: &[GameObject], place: Place) {
        let scene = scene(state);
        let beside = |object: Uuid, dir: SiblingDir| {
            let object = scene.find(object)?;
            let parent = scene.parent(object)?;
            let index = scene.index_in_parent(parent, object, dir)?;
            Some((parent, scene.child_at(parent, index)))
        };
        let place = match place {
            Place::Before(object) => beside(object, SiblingDir::Before),
            Place::After(object) => beside(object, SiblingDir::After),
            Place::Into(object) => scene.find(object).map(|parent| (parent, None)),
            Place::Last => Some((scene.root(), None)),
        };
        let Some((parent, sibling)) = place else {
            return;
        };
        // A drag that begins and ends in one frame can end on a row in what it moves.
        if objects.iter().any(|it| scene.is_descendant(*it, parent)) {
            return;
        }
        self.open.insert(scene.uuid(parent));
        let session = &mut state.session;
        if let Err(error) = commands::reparent_all(session, objects, Some(parent), sibling) {
            log::warn!("Failed to reparent game object: {error}");
        }
    }

    fn click(&mut self, state: &mut EditorAppState, object: Uuid, by_space: bool) {
        if self.held.extends {
            self.select_up_to(state, object);
        } else if self.held.adds || by_space {
            self.select_too(state, object);
        } else {
            let selection = &state.session.selection;
            let was_the_only_one = selection.contains(SelectionType::GameObject, object)
                && selection.iter().count() == 1;
            self.select_only(state, object);
            // So that A on a gamepad both selects and opens.
            if was_the_only_one {
                self.toggle_open(object);
            }
        }
    }

    fn toggle_open(&mut self, object: Uuid) {
        let row = self.rows.iter().find(|row| row.id == object);
        let can_open = self.query.is_empty() && row.is_some_and(|row| row.is_open.is_some());
        if can_open && !self.open.remove(&object) {
            self.open.insert(object);
        }
    }

    /// Carries out the keys that the row with focus got.
    fn act_on_keys(&mut self, frame: &UiFrame, state: &mut EditorAppState, object: Uuid) {
        let Some(index) = self.rows.iter().position(|row| row.id == object) else {
            return;
        };
        for event in frame.response(row_id(object)).keyboard {
            let key = match event {
                UiKeyboardEvent::Key(key) => key,
                UiKeyboardEvent::SelectAll => {
                    let rows = self.rows.iter().map(|row| row.id);
                    let all: Vec<_> = std::iter::once(object).chain(rows).collect();
                    self.select(state, all);
                    continue;
                }
                _ => continue,
            };
            let is_open = self.rows[index].is_open.filter(|_| self.query.is_empty());
            let below = self.rows.get(index + 1).map(|row| row.id);
            let above = index.checked_sub(1).map(|above| self.rows[above].id);
            let next = match (key, is_open) {
                (UiKey::ArrowDown, _) | (UiKey::ArrowRight, Some(true)) => below,
                (UiKey::ArrowUp, _) => above,
                (UiKey::ArrowRight, Some(false)) | (UiKey::ArrowLeft, Some(true)) => {
                    self.toggle_open(object);
                    None
                }
                (UiKey::ArrowLeft, _) => {
                    let depth = self.rows[index].depth;
                    let mut above = self.rows[..index].iter().rev();
                    above.find(|row| row.depth < depth).map(|row| row.id)
                }
                _ => None,
            };
            let Some(next) = next else {
                continue;
            };
            let goes_on = matches!(key, UiKey::ArrowDown | UiKey::ArrowUp);
            if goes_on && self.held.extends {
                self.select_up_to(state, next);
            }
            self.focus = Some(next);
        }
    }

    /// Hides the objects, or shows them when none of them shows.
    fn toggle_visible(state: &mut EditorAppState, objects: &[GameObject]) {
        let scene = scene(state);
        let any_shows = objects.iter().any(|object| scene.is_visible(*object));
        commands::set_visible(&mut state.session, objects, !any_shows);
    }
}

/// Marks where the dragged objects would go.
fn drop_line(theme: &Theme) -> Element {
    container()
        .width(UiLength::Fill)
        .height(UiLength::Px(theme.borders.thick))
        .background(theme.colors.primary.color)
}

/// Writes the object `id` with its children as a prefab to `file`.
pub(crate) fn save_as_prefab(session: &EditorSession, id: Uuid, file: &Path) {
    let scene = session.game.scenes.simulation_scene();
    let Some(object) = scene.find(id) else {
        log::warn!("Saved no prefab: the object was removed meanwhile");
        return;
    };
    let label = format!("{} ({id})", scene.name(object));
    let prefab = scene.create_prefab(object);
    let written = std::fs::File::create(file)
        .map_err(|error| error.to_string())
        .and_then(|file| {
            let writer = BufWriter::new(file);
            serde_json::to_writer_pretty(writer, &prefab).map_err(|error| error.to_string())
        });
    let path = file.display();
    match written {
        Ok(()) => log::info!("Saved prefab from game object: object={label} path={path}"),
        Err(error) => {
            log::error!("Failed to write prefab: object={label} path={path} error={error}");
        }
    }
}

impl Screen for ObjectTree {
    fn prepare(&mut self, input: &mut UiInput, held: Held, state: &mut EditorAppState) {
        self.held = held;
        self.reveal_selected(state);
        self.rows = collect_rows(scene(state), &self.open, &self.query);
        if let Some(object) = self.focus.take() {
            input.focus_request = Some(FocusRequest::Focus(row_id(object).into()));
            self.scroll = Some(object);
        }
        // A row that the search leaves out comes into view after it.
        let row = |object| self.rows.iter().position(|row| row.id == object);
        if let Some(row) = self.scroll.and_then(row) {
            self.scroll = None;
            input.scroll_requests.push(ScrollRequest {
                list: LIST.into(),
                row,
            });
        }
    }

    fn build(&self, ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element {
        let list = List::new(LIST, CONTROL_HEIGHT, self.rows.len())
            .gap(ROW_GAP)
            .build(ui, |index| self.marked_row(theme, state, &self.rows[index]))
            .width(UiLength::Fill);
        let note = self.rows.is_empty().then(|| {
            let note = if self.query.is_empty() {
                "The scene is empty."
            } else {
                "No object matches."
            };
            quiet(theme, note).padding(EdgeInsets::all(theme.spacing.md))
        });
        let line = (self.place == Some(Place::Last)).then(|| drop_line(theme));
        let mut rest = container()
            .id(REST)
            .tab_stop(false)
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .children(line);
        if self.query.is_empty() {
            rest = rest.accept_drops([OBJECT]);
        }
        let menu = self.menu.map(|(object, at)| self.menu(state, object, at));
        column()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .child(self.toolbar(theme))
            .child(
                column()
                    .width(UiLength::Fill)
                    .height(UiLength::Fill)
                    .padding(EdgeInsets::symmetric(theme.spacing.md, theme.spacing.xs))
                    .children(note)
                    .children([list, rest]),
            )
            .children(menu)
    }

    fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        if let Some(query) = searched(frame, SEARCH, &self.query) {
            if query.is_empty() {
                // What the user found stays in view in the whole tree.
                self.revealed = None;
            }
            self.query = query;
        }
        let near = |has: fn(&calyx_engine::ui::ElementResponse) -> bool| {
            let mut responses = frame.responses.iter().filter(|(_, response)| has(response));
            responses.find_map(|(id, _)| object_near(id.as_str()))
        };
        self.hovered = near(|response| response.hovered);
        self.focused = near(|response| response.focus_visible);
        self.update_drag(frame, state);
        self.update_menu(frame, state);
        if let Some(object) = frame.focused().and_then(|id| object_of(id.as_str(), ROW)) {
            self.act_on_keys(frame, state, object);
        }
        for id in frame.clicked_ids().map(|id| id.as_str()) {
            if let Some(object) = object_of(id, ROW) {
                let space = UiKeyboardEvent::Key(UiKey::Space);
                let by_space = frame.response(id).keyboard.contains(&space);
                self.click(state, object, by_space);
            } else if let Some(object) = object_of(id, ARROW) {
                self.toggle_open(object);
            } else if let Some(object) = object_of(id, EYE) {
                Self::toggle_visible(state, &self.objects_with(state, object));
            } else if id == CREATE {
                let selected = state.session.selection.first(SelectionType::GameObject);
                let parent = selected.and_then(|id| scene(state).find(id));
                self.create(state, parent);
            } else if id == REST {
                self.select(state, []);
            }
        }
    }
}

#[cfg(test)]
mod tests;
