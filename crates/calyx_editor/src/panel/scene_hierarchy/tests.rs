use std::path::PathBuf;

use calyx_engine::component::ComponentID;
use calyx_engine::test_support::TestAssets;
use calyx_engine::ui::gamepad::GamepadButton;
use calyx_engine::ui::{PaintCommand, UiRect, UiSize};

use super::*;
use crate::ui::test_screen::{empty_project, rect, texts_in, TestScreen, WithTools};

/// The tree over a scene with a "House", which has a "Roof" with a "Chimney" on it and a
/// "Door", and a "Tree" beside it.
struct Fixture {
    /// Keeps the folder of the project until the test ends.
    _project: TestAssets,
    state: Box<EditorAppState>,
    screen: TestScreen,
    tree: ObjectTree,
}

const ADDS: Held = Held {
    adds: true,
    extends: false,
    zoom: 1.0,
    scroll_x: 0.0,
    middle_down: false,
};
const EXTENDS: Held = Held {
    adds: false,
    extends: true,
    zoom: 1.0,
    scroll_x: 0.0,
    middle_down: false,
};

impl Fixture {
    fn new() -> Self {
        let (project, mut state) = empty_project();
        let scene = state.session.game.scenes.simulation_scene_mut();
        let house = add(scene, "House", None);
        let roof = add(scene, "Roof", Some(house));
        add(scene, "Chimney", Some(roof));
        add(scene, "Door", Some(house));
        add(scene, "Tree", None);
        Self {
            _project: project,
            state,
            screen: TestScreen::new(300.0, 400.0),
            tree: ObjectTree::default(),
        }
    }

    fn id(&self, name: &str) -> Uuid {
        let scene = scene(&self.state);
        let object = scene.objects().find(|object| scene.name(*object) == name);
        scene.uuid(object.unwrap_or_else(|| panic!("there is no {name}")))
    }

    fn row(&self, name: &str) -> String {
        row_id(self.id(name))
    }

    fn click(&mut self, name: &str) {
        self.click_with(name, Held::default());
    }

    fn click_with(&mut self, name: &str, held: Held) {
        let id = self.row(name);
        self.click_id(&id, held);
    }

    fn click_id(&mut self, id: &str, held: Held) {
        let Self {
            state,
            screen,
            tree,
            ..
        } = self;
        screen.click_with(tree, state, id, held);
    }

    fn open(&mut self, name: &str) {
        let id = format!("{ARROW}{}", self.id(name));
        self.click_id(&id, Held::default());
    }

    fn open_all(&mut self) {
        self.open("House");
        self.open("Roof");
    }

    fn pick(&mut self, name: &str, item: &str) {
        let id = self.row(name);
        self.screen
            .right_click(&mut self.tree, &mut self.state, &id);
        self.click_id(item, Held::default());
    }

    fn drag(&mut self, from: &str, onto: &str, down: f32) {
        let [from, onto] = [from, onto].map(|name| self.row(name));
        let Self {
            state,
            screen,
            tree,
            ..
        } = self;
        screen.drag(tree, state, &from, &onto, down);
    }

    fn key(&mut self, key: UiKey, held: Held) {
        let event = UiKeyboardEvent::Key(key);
        let Self {
            state,
            screen,
            tree,
            ..
        } = self;
        screen.keyboard(tree, state, event, held);
    }

    fn search(&mut self, text: &str) {
        let Self {
            state,
            screen,
            tree,
            ..
        } = self;
        screen.type_into(tree, state, SEARCH, text);
    }

    /// The names of the rows in view.
    fn rows(&mut self) -> Vec<String> {
        let frame = self.screen.show(&mut self.tree, &mut self.state);
        texts_in(&frame, LIST)
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    /// The names of the selected objects, the main one first.
    fn selected(&self) -> Vec<String> {
        let scene = scene(&self.state);
        let objects = selected_objects(&self.state).into_iter();
        objects.map(|object| scene.name(object)).collect()
    }

    /// Every object with its depth, in the order of the scene.
    fn scene(&self) -> String {
        fn write(scene: &Scene, object: GameObject, out: &mut String) {
            out.push_str(&scene.name(object));
            let children: Vec<_> = scene.children_ordered(object).collect();
            if !children.is_empty() {
                out.push('(');
                for (index, child) in children.into_iter().enumerate() {
                    if index > 0 {
                        out.push(' ');
                    }
                    write(scene, child, out);
                }
                out.push(')');
            }
        }
        let scene = scene(&self.state);
        let mut out = String::new();
        for (index, object) in scene.root_objects().enumerate() {
            if index > 0 {
                out.push(' ');
            }
            write(scene, object, &mut out);
        }
        out
    }

    fn undo_is_one_step(&mut self, back_to: &str) {
        self.state.session.undo_scene_edit();
        assert_eq!(self.scene(), back_to);
        assert!(!self.state.session.can_undo_scene_edit());
    }
}

fn add(scene: &mut Scene, name: &str, parent: Option<GameObject>) -> GameObject {
    let id = ComponentID {
        name: name.into(),
        ..Default::default()
    };
    scene.create(Some(id), parent)
}

const START: &str = "House(Roof(Chimney) Door) Tree";

#[test]
fn rows_open_and_close_and_a_click_selects() {
    let mut it = Fixture::new();
    assert_eq!(it.rows(), ["House", "Tree"]);
    it.open("House");
    assert_eq!(it.rows(), ["House", "Roof", "Door", "Tree"]);
    assert!(it.selected().is_empty(), "the arrow does not select");
    it.click("Door");
    assert_eq!(it.selected(), ["Door"]);
    // The first click selects, and the next one opens and closes.
    it.click("House");
    assert_eq!(it.rows().len(), 4);
    it.click("House");
    assert_eq!(it.rows(), ["House", "Tree"]);
    it.click_id(REST, Held::default());
    assert!(it.selected().is_empty());
}

#[test]
fn ctrl_and_shift_select_several() {
    let mut it = Fixture::new();
    it.open_all();
    it.click("Roof");
    it.click_with("Tree", ADDS);
    assert_eq!(it.selected(), ["Tree", "Roof"], "the last one is the main");
    it.click_with("Roof", ADDS);
    assert_eq!(it.selected(), ["Tree"]);
    it.click_with("Tree", ADDS);
    assert!(it.selected().is_empty(), "the last one can be taken out");
    it.click("Chimney");
    it.click_with("Tree", EXTENDS);
    assert_eq!(it.selected(), ["Tree", "Chimney", "Door"]);
    it.click_with("House", EXTENDS);
    assert_eq!(it.selected(), ["House", "Roof", "Chimney"]);
}

#[test]
fn the_keyboard_goes_through_the_rows_and_selects() {
    let mut it = Fixture::new();
    it.click("House");
    it.key(UiKey::ArrowRight, Held::default());
    assert_eq!(it.rows(), ["House", "Roof", "Door", "Tree"]);
    it.key(UiKey::ArrowDown, Held::default());
    assert_eq!(it.selected(), ["House"], "focus alone does not select");
    it.key(UiKey::Space, Held::default());
    assert_eq!(it.selected(), ["Roof", "House"]);
    it.key(UiKey::ArrowDown, EXTENDS);
    assert_eq!(it.selected(), ["Door", "Roof"]);
    it.key(UiKey::Enter, Held::default());
    assert_eq!(it.selected(), ["Door"]);
    it.key(UiKey::ArrowLeft, Held::default());
    it.key(UiKey::ArrowLeft, Held::default());
    assert_eq!(it.rows(), ["House", "Tree"]);
    let Fixture {
        state,
        screen,
        tree,
        ..
    } = &mut it;
    screen.keyboard(tree, state, UiKeyboardEvent::SelectAll, Held::default());
    assert_eq!(it.selected(), ["House", "Tree"]);
}

#[test]
fn a_gamepad_goes_through_the_rows_and_selects() {
    let mut it = Fixture::new();
    it.click("House");
    let mut press = |button, held| {
        let Fixture {
            state,
            screen,
            tree,
            ..
        } = &mut it;
        screen.press(tree, state, button, held);
        it.selected()
    };
    press(GamepadButton::DPadDown, Held::default());
    assert_eq!(press(GamepadButton::South, ADDS), ["Tree", "House"]);
    press(GamepadButton::DPadUp, Held::default());
    assert_eq!(press(GamepadButton::South, Held::default()), ["House"]);
    press(GamepadButton::South, Held::default());
    assert_eq!(it.rows().len(), 4, "a second press opens the row");
}

#[test]
fn a_new_object_goes_inside_the_selected_one() {
    let mut it = Fixture::new();
    it.click("Tree");
    let mut panel = PanelSceneHierarchy {
        tree: std::mem::take(&mut it.tree),
    };
    it.screen
        .click(&mut WithTools(&mut panel), &mut it.state, CREATE);
    it.tree = panel.tree;
    assert_eq!(it.scene(), "House(Roof(Chimney) Door) Tree(Game Object)");
    assert_eq!(it.selected(), ["Tree"], "the button does not select");
    assert_eq!(it.rows(), ["House", "Tree", "Game Object"]);
    it.undo_is_one_step(START);

    it.pick("House", CREATE_CHILD);
    assert_eq!(it.selected(), ["Game Object"]);
    assert_eq!(it.scene(), "House(Roof(Chimney) Door Game Object) Tree");
    it.undo_is_one_step(START);
}

#[test]
fn deleting_takes_every_selected_object_in_one_step() {
    let mut it = Fixture::new();
    it.open_all();
    it.click("Tree");
    it.pick("Chimney", DELETE);
    commands::flush_deletes(&mut it.state.session);
    assert_eq!(
        it.scene(),
        "House(Roof Door) Tree",
        "the menu is for its row"
    );
    it.undo_is_one_step(START);

    it.click("Roof");
    it.click_with("Chimney", ADDS);
    it.click_with("Tree", ADDS);
    it.pick("Roof", DELETE);
    commands::flush_deletes(&mut it.state.session);
    assert_eq!(it.scene(), "House(Door)");
    assert!(it.selected().is_empty());
    it.undo_is_one_step(START);
}

#[test]
fn a_dragged_object_goes_before_into_or_after_a_row() {
    for (from, onto, down, expected) in [
        ("Tree", "House", 0.1, "Tree House(Roof(Chimney) Door)"),
        ("Tree", "Roof", 0.9, "House(Roof(Chimney) Tree Door)"),
        ("Tree", "Roof", 0.5, "House(Roof(Chimney Tree) Door)"),
        ("Chimney", "House", 0.9, "House(Roof Door) Chimney Tree"),
        ("House", "Chimney", 0.5, START),
    ] {
        let mut it = Fixture::new();
        it.open_all();
        it.drag(from, onto, down);
        assert_eq!(it.scene(), expected, "{from} onto {onto} at {down}");
        if expected != START {
            it.undo_is_one_step(START);
        }
    }
    let mut it = Fixture::new();
    it.open_all();
    let roof = it.row("Roof");
    let Fixture {
        state,
        screen,
        tree,
        ..
    } = &mut it;
    screen.drag(tree, state, &roof, REST, 0.5);
    assert_eq!(it.scene(), "House(Door) Tree Roof(Chimney)");
}

#[test]
fn a_drag_of_a_selected_row_takes_all_selected() {
    let mut it = Fixture::new();
    it.open_all();
    it.click("Chimney");
    it.click_with("Door", ADDS);
    it.drag("Door", "Tree", 0.1);
    assert_eq!(it.scene(), "House(Roof) Chimney Door Tree");
    it.undo_is_one_step(START);

    // Before one that moves too means before the first that stays.
    let mut it = Fixture::new();
    it.open_all();
    it.click("Tree");
    it.click_with("Roof", ADDS);
    it.drag("Tree", "Door", 0.1);
    assert_eq!(it.scene(), "House(Roof(Chimney) Tree Door)");
}

#[test]
fn the_eye_hides_and_shows_as_one_step() {
    let mut it = Fixture::new();
    it.open("House");
    it.click("Door");
    it.click_with("Tree", ADDS);
    let eye = |it: &Fixture, name: &str| format!("{EYE}{}", it.id(name));
    let shows = |it: &Fixture, name: &str| {
        let scene = scene(&it.state);
        scene.is_visible(scene.find(it.id(name)).unwrap())
    };
    let tree = eye(&it, "Tree");
    hover(&mut it, "Tree");
    it.click_id(&tree, Held::default());
    assert!(!shows(&it, "Tree") && !shows(&it, "Door") && shows(&it, "House"));
    it.click_id(&tree, Held::default());
    assert!(shows(&it, "Tree") && shows(&it, "Door"));
    it.state.session.undo_scene_edit();
    assert!(!shows(&it, "Tree") && !shows(&it, "Door"));
    it.undo_is_one_step(START);

    // One inside a hidden object cannot be shown by itself.
    let house = eye(&it, "House");
    hover(&mut it, "House");
    it.click_id(&house, Held::default());
    assert!(!shows(&it, "House"));
    let roof = eye(&it, "Roof");
    it.click_id(&roof, Held::default());
    assert!(shows(&it, "Roof"), "its own state stays");
}

/// The eye of a row shows while the pointer is on the row.
fn hover(it: &mut Fixture, name: &str) {
    let id = it.row(name);
    it.screen.hover(&mut it.tree, &mut it.state, &id);
}

#[test]
fn a_dragged_row_goes_without_its_eye() {
    let mut it = Fixture::new();
    hover(&mut it, "Tree");
    let frame = it.screen.show(&mut it.tree, &mut it.state);
    let eye = rect(&frame, &format!("{EYE}{}", it.id("Tree"))).unwrap();
    let shown = |frame: &UiFrame, area: UiRect| -> Vec<String> {
        let texts = frame.paint_commands.iter().filter_map(|it| match it {
            PaintCommand::Text(text) if area.contains(text.position) => Some(text.text.clone()),
            PaintCommand::Image { rect, texture, .. } if area.contains(rect.center()) => {
                Some(texture.clone())
            }
            _ => None,
        });
        texts.collect()
    };
    let eye = shown(&frame, eye);
    assert_eq!(eye.len(), 1);

    let start = rect(&frame, &it.row("Tree")).unwrap().center();
    // Below all rows, where only the picture is.
    let end = UiPoint::new(20.0, 300.0);
    let mut dragged = None;
    for (at, pointer_down) in [(start, true), (end, true)] {
        let input = UiInput {
            pointer_position: Some(at),
            pointer_down,
            ..Default::default()
        };
        let Fixture {
            screen,
            tree,
            state,
            ..
        } = &mut it;
        dragged = Some(screen.frame(tree, state, input, Held::default()));
    }
    let below = UiRect::from_min_size(end, UiSize::new(280.0, 100.0));
    let picture = shown(&dragged.unwrap(), below);
    assert!(picture.contains(&"Tree".to_owned()), "{picture:?}");
    assert!(!picture.contains(&eye[0]), "{picture:?}");
}

#[test]
fn a_search_shows_the_matches_with_their_parents() {
    let mut it = Fixture::new();
    it.search("OO");
    assert_eq!(it.rows(), ["House", "Roof", "Door"]);
    let matches: Vec<_> = it.tree.rows.iter().map(|row| row.is_match).collect();
    assert_eq!(matches, [false, true, true]);
    it.click("Door");
    // What was found stays in view without the search.
    it.click_id(&format!("{SEARCH}/clear"), Held::default());
    assert_eq!(it.rows(), ["House", "Roof", "Door", "Tree"]);
    it.search("nothing");
    assert!(it.rows().is_empty());
}

#[test]
fn an_object_selected_elsewhere_comes_into_view() {
    let mut it = Fixture::new();
    let scene = it.state.session.game.scenes.simulation_scene_mut();
    let field = add(scene, "Field", None);
    for index in 0..100 {
        add(scene, &format!("Stone {index}"), Some(field));
    }
    assert!(!it.rows().contains(&"Stone 90".to_owned()));
    let stone = it.id("Stone 90");
    it.state.session.selection = Selection::from_id(SelectionType::GameObject, stone);
    assert!(it.rows().contains(&"Stone 90".to_owned()));
    let frame = it.screen.show(&mut it.tree, &mut it.state);
    let row = rect(&frame, &row_id(stone)).unwrap();
    let list = rect(&frame, LIST).unwrap();
    assert!(row.min.y >= list.min.y && row.max.y <= list.max.y + 0.5);
    let bottom = frame.layout.rect.max.y;
    assert!(list.max.y <= bottom, "{list:?} ends under {bottom}");

    // The same after a search that found it is cleared.
    it.search("Stone 5");
    it.click("Stone 51");
    it.click_id(&format!("{SEARCH}/clear"), Held::default());
    let row = row_id(it.id("Stone 51"));
    let frame = it.screen.show(&mut it.tree, &mut it.state);
    let row = rect(&frame, &row).unwrap();
    let list = rect(&frame, LIST).unwrap();
    assert!(row.max.y <= list.max.y + 0.5, "{row:?} is not in {list:?}");
    assert!(list.max.y <= bottom, "{list:?} ends under {bottom}");
}

#[test]
fn an_object_is_saved_as_a_prefab() {
    fn file() -> PathBuf {
        std::env::temp_dir().join(format!("calyx-house-{}.cxprefab", std::process::id()))
    }
    let mut it = Fixture::new();
    it.state.pick_file = |_, _| Box::pin(std::future::ready(Some(file())));
    it.pick("House", SAVE_AS_PREFAB);
    let house = it.id("House");
    assert_eq!(
        it.state.picked_file(),
        Some((FileDialog::SavePrefab(house), file()))
    );
    save_as_prefab(&it.state.session, house, &file());
    let saved = std::fs::read_to_string(file()).unwrap();
    std::fs::remove_file(file()).unwrap();
    for name in ["House", "Roof", "Chimney", "Door"] {
        assert!(saved.contains(name), "no {name} in the prefab");
    }
    assert!(!saved.contains("Tree"));
}
