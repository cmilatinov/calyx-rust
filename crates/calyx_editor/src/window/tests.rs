use std::cell::{Cell, RefCell};
use std::future::{poll_fn, ready};
use std::path::{Path, PathBuf};
use std::task::Poll;

use calyx_engine::component::ComponentID;
use calyx_engine::ui::{PaintCommand, UiFrame};
use egui::{pos2, vec2, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect};
use transform_gizmo_egui::GizmoMode;

use super::prompts::answer_id;
use super::top_bar::{self, item_id};
use super::EditorWindow;
use crate::actions::{EditorAction, RecoveryAnswer, COMMANDS};
use crate::app_state::tests::test_state;
use crate::asset_open::tests::AssetRoot;
use crate::asset_open::{SceneSwitchAnswer, OPEN_DURING_PLAY};
use crate::commands::create_object;
use crate::file_dialog::{FileAnswer, FileDialog, FILE_DIALOG_OPEN};
use crate::options::OptionsFile;
use crate::panel::PanelId;
use crate::panel::Panels;
use crate::prefab_mode::{PrefabPromptAnswer, CLOSE_PREFAB_FIRST, PLAY_IN_PREFAB_MODE};
use crate::scene_edit::SceneEdit;
use crate::scene_file::SceneAutosave;
use crate::selection::{Selection, SelectionType};
use crate::session::EditorSession;
use crate::ui::element_rect;
use crate::EditorAppState;

mod inspector;
mod layouts;
mod prompts;
mod shortcuts;

thread_local! {
    /// What the next file dialog of a test returns.
    pub(super) static PICKED: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    /// The folder a test opened last.
    pub(super) static OPENED: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    /// How many builds of the project's assembly a test started.
    static BUILDS: Cell<usize> = const { Cell::new(0) };
}

fn key_event(modifiers: Modifiers, key: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

fn pick(_dialog: &FileDialog, _session: &EditorSession) -> FileAnswer {
    Box::pin(ready(PICKED.with_borrow_mut(Option::take)))
}

/// A file dialog that stays open until [`PICKED`] has a file.
pub(super) fn pick_later(_dialog: &FileDialog, _session: &EditorSession) -> FileAnswer {
    Box::pin(poll_fn(|_| {
        let file = PICKED.with_borrow_mut(Option::take);
        file.map_or(Poll::Pending, |file| Poll::Ready(Some(file)))
    }))
}

/// The editor's window without a real one, on `first.cxscene` of a project of its own.
pub(super) struct Test {
    pub(super) root: AssetRoot,
    ctx: egui::Context,
    pub(super) window: EditorWindow,
    pub(super) state: Box<EditorAppState>,
    pub(super) frame: Option<UiFrame>,
    pub(super) output: egui::FullOutput,
}

impl Test {
    pub(super) fn new() -> Self {
        let root = AssetRoot::new();
        let mut state = test_state(&root.0, false);
        state.pick_file = pick;
        state.build_assemblies = |_| BUILDS.set(BUILDS.get() + 1);
        state.open_folder = |folder| {
            OPENED.set(Some(folder.to_path_buf()));
            Ok(())
        };
        assert!(state.session.open_scene_file(root.file("first.cxscene")));
        let mut test = Self {
            window: EditorWindow::new(
                &mut OptionsFile::open(None),
                None,
                &state.session,
                Panels::new("."),
            ),
            root,
            ctx: egui::Context::default(),
            state,
            frame: None,
            output: Default::default(),
        };
        test.pass(vec![]);
        test
    }

    /// One frame of the window with `events`, without panels.
    pub(super) fn pass(&mut self, events: Vec<Event>) {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 800.0))),
            events,
            ..Default::default()
        };
        let ctx = self.ctx.clone();
        self.output = ctx.run(raw, |ctx| {
            let Self { window, state, .. } = &mut *self;
            state.view.typing_in_ui = false;
            let frame = window.host.show(ctx, &mut window.screens, state);
            window.run_actions(ctx, state);
            window.end_frame(ctx);
            self.frame = Some(frame);
        });
    }

    pub(super) fn shows(&self, id: &str) -> bool {
        element_rect(self.frame.as_ref().unwrap(), id).is_some()
    }

    /// Clicks the element `id`.
    pub(super) fn click(&mut self, id: &str) {
        // What the last action opened is there in the next frame.
        self.pass(vec![]);
        let frame = self.frame.as_ref().unwrap();
        let place = element_rect(frame, id).unwrap_or_else(|| panic!("no element {id}"));
        self.click_at(place.center());
    }

    fn click_at(&mut self, position: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.pass(vec![Event::PointerMoved(position)]);
        self.pass(vec![button(true)]);
        self.pass(vec![button(false)]);
    }

    pub(super) fn press(&mut self, modifiers: Modifiers, key: Key) {
        self.pass(vec![key_event(modifiers, key, true)]);
        // What the key opened or closed shows in the next frame.
        self.pass(vec![key_event(modifiers, key, false)]);
    }

    /// Whether the last frame painted `text`.
    pub(super) fn reads(&self, text: &str) -> bool {
        let commands = &self.frame.as_ref().unwrap().paint_commands;
        commands.iter().any(
            |command| matches!(command, PaintCommand::Text(painted) if painted.text.contains(text)),
        )
    }

    /// Adds an object to the open scene or prefab, as an edit that undo knows.
    fn edit(&mut self) {
        let session = &mut self.state.session;
        let id = ComponentID {
            name: "Added".into(),
            ..Default::default()
        };
        let mut edit = SceneEdit::begin("Add an object");
        edit.scene_mut(&mut session.game).create(Some(id), None);
        session.commit_scene_edit(edit);
        assert!(self.state.session.is_scene_dirty());
    }

    /// Adds an object under the root of the open prefab.
    fn edit_prefab(&mut self) {
        let session = &mut self.state.session;
        let mut edit = SceneEdit::begin("Add an object");
        let scene = edit.scene_mut(&mut session.game);
        let root = scene.root_objects().next();
        scene.create(None, root);
        session.commit_scene_edit(edit);
        assert!(self.state.session.is_scene_dirty());
    }

    fn open_prefab(&mut self) {
        let file = self.root.file("crate.cxprefab");
        let id = self.asset(&file);
        self.state.session.request_prefab_open(id).unwrap();
        assert!(self.state.session.prefab_mode.is_open());
    }

    fn asset(&self, file: &Path) -> uuid::Uuid {
        let assets = self.state.session.game.registries.assets();
        assets.asset_id_from_path(file).unwrap()
    }

    fn scene_file(&self) -> Option<PathBuf> {
        let meta = self.state.session.game.scenes.current_scene_meta();
        meta.file.clone()
    }

    fn objects(&self) -> usize {
        let scenes = &self.state.session.game.scenes;
        scenes.current_scene().objects().count()
    }

    fn reason(&self, action: EditorAction) -> Option<&'static str> {
        action.unavailable_reason(&self.state)
    }
}

#[test]
fn a_right_click_beside_an_open_menu_opens_the_next_one() {
    for held_for in [0, 3] {
        let mut test = Test::new();
        let rows = ["One", "Two"].map(|name| {
            let object = create_object(&mut test.state.session, Some(name.into()), None);
            let scene = test.state.session.game.scenes.current_scene();
            scene.uuid(object)
        });
        // The lower one first, as its menu opens downwards and is open the second time.
        for object in rows.into_iter().rev() {
            test.pass(vec![]);
            let row = format!("objects/row/{object}");
            let row = element_rect(test.frame.as_ref().unwrap(), &row).unwrap();
            let at = pos2(row.max.x - 40.0, row.center().y);
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            test.pass(vec![Event::PointerMoved(at)]);
            test.pass(vec![button(true)]);
            for _ in 0..held_for {
                test.pass(vec![]);
            }
            test.pass(vec![button(false)]);
            for _ in 0..3 {
                test.pass(vec![]);
            }
            assert!(test.shows("objects/menu"));
            let selection = &test.state.session.selection;
            assert!(selection.contains(SelectionType::GameObject, object));
        }
    }
}

/// The window's own elements lie under the scene view and must not take what is its.
#[test]
fn a_click_on_the_scene_view_gives_it_the_keys_until_a_click_beside_it() {
    let mut test = Test::new();
    // Its fields and its gizmo are there too.
    let scene = test.state.session.game.scenes.current_scene_mut();
    let object = scene.create(None, None);
    let object = scene.uuid(object);
    test.state.session.selection = Selection::from_id(SelectionType::GameObject, object);
    let mut pass = |events| {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 800.0))),
            events,
            ..Default::default()
        };
        let ctx = test.ctx.clone();
        let _ = ctx.run(raw, |ctx| {
            test.state.view.typing_in_ui = false;
            test.window.show(ctx, &mut test.state, 0);
            test.window.run_actions(ctx, &mut test.state);
            test.window.end_frame(ctx);
        });
        let view = test.state.view.viewport_response.as_ref().unwrap();
        (view.rect, test.state.view.gizmo_modes)
    };
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    pass(vec![]);
    let (view, _) = pass(vec![]);
    let beside = pos2(view.center().x, view.min.y - 10.0);
    let (rotate, scale) = (GizmoMode::all_rotate(), GizmoMode::all_scale());
    for (at, key, modes) in [
        (view.center(), Key::E, rotate),
        (beside, Key::R, rotate),
        (view.center(), Key::R, scale),
    ] {
        pass(vec![Event::PointerMoved(at)]);
        pass(vec![button(at, true)]);
        pass(vec![button(at, false)]);
        for _ in 0..3 {
            pass(vec![]);
        }
        pass(vec![key_event(Modifiers::NONE, key, true)]);
        let (_, chosen) = pass(vec![key_event(Modifiers::NONE, key, false)]);
        assert_eq!(chosen, modes, "after a click at {at:?}");
    }
}
