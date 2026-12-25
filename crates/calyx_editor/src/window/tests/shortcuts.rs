use super::*;
use crate::prefab_instances::instantiate_prefab;

const COMMAND: Modifiers = Modifiers {
    alt: false,
    ctrl: true,
    shift: false,
    mac_cmd: false,
    command: true,
};
const SHIFT: Modifiers = Modifiers {
    shift: true,
    ..Modifiers::NONE
};

/// Opens the search, types `text` and presses Enter.
fn search(test: &mut Test, text: &str) {
    test.press(COMMAND, Key::K);
    test.pass(vec![]);
    test.pass(vec![]);
    test.pass(vec![Event::Text(text.into())]);
    test.press(Modifiers::NONE, Key::Enter);
    test.pass(vec![]);
}

#[test]
fn the_menu_runs_the_scene_commands() {
    let mut test = Test::new();
    test.edit();
    test.click(top_bar::DOCUMENT);
    test.click(&item_id(&EditorAction::Undo));
    assert_eq!(test.objects(), 1);
    test.pass(vec![]);
    assert!(!test.window.host.is_covered(), "a click closes the menu");

    test.click(top_bar::DOCUMENT);
    test.click(&item_id(&EditorAction::Redo));
    assert_eq!(test.objects(), 2);

    let copy = test.root.file("copy.cxscene");
    PICKED.set(Some(copy.clone()));
    test.click(top_bar::DOCUMENT);
    test.click(&item_id(&EditorAction::SaveSceneAs));
    assert_eq!(test.scene_file(), Some(copy.clone()));
    assert!(copy.exists() && !test.state.session.is_scene_dirty());

    test.click(top_bar::DOCUMENT);
    test.click(&item_id(&EditorAction::NewScene));
    assert_eq!(test.scene_file(), None);
}

#[test]
fn shortcuts_run_their_commands() {
    let mut test = Test::new();
    test.edit();
    test.press(COMMAND, Key::Z);
    assert_eq!(test.objects(), 1);
    test.press(COMMAND, Key::Y);
    assert_eq!(test.objects(), 2);
    test.press(COMMAND, Key::Z);
    test.press(COMMAND | SHIFT, Key::Z);
    assert_eq!(test.objects(), 2);
    test.press(COMMAND, Key::S);
    assert!(!test.state.session.is_scene_dirty());

    let scenes = |test: &Test| {
        let scenes = &test.state.session.game.scenes;
        (scenes.has_simulation_scene(), scenes.is_simulating())
    };
    test.press(Modifiers::NONE, Key::F5);
    assert_eq!(scenes(&test), (true, true));
    test.press(Modifiers::NONE, Key::F6);
    assert_eq!(scenes(&test), (true, false));
    test.press(SHIFT, Key::F5);
    assert_eq!(scenes(&test), (false, false));

    PICKED.set(Some(test.root.file("second.cxscene")));
    test.press(COMMAND, Key::O);
    assert_eq!(test.scene_file(), Some(test.root.file("second.cxscene")));
    test.press(COMMAND, Key::N);
    assert_eq!(test.scene_file(), None);
}

#[test]
fn a_shortcut_builds_the_assemblies() {
    let mut test = Test::new();
    test.press(COMMAND, Key::B);
    assert_eq!(BUILDS.get(), 1);
}

#[test]
fn the_menu_updates_the_instances_of_a_changed_prefab() {
    let mut test = Test::new();
    let prefab = test.asset(&test.root.file("crate.cxprefab"));
    let session = &mut test.state.session;
    let mut edit = SceneEdit::begin("Add a crate");
    instantiate_prefab(&mut edit, &mut session.game, prefab).unwrap();
    session.commit_scene_edit(edit);
    let objects = test.objects();

    test.open_prefab();
    test.edit_prefab();
    test.press(COMMAND, Key::S);
    test.click(top_bar::CLOSE_PREFAB);
    assert!(!test.state.session.prefab_mode.is_open());
    assert_eq!(test.objects(), objects, "a save alone changes no instance");

    test.click(top_bar::DOCUMENT);
    test.click(&item_id(&EditorAction::UpdatePrefabInstances));
    assert_eq!(test.objects(), objects + 1);
}

#[test]
fn the_bar_plays_pauses_and_stops() {
    let mut test = Test::new();
    test.click(top_bar::PLAY);
    assert!(test.state.session.game.scenes.is_simulating());
    test.click(top_bar::PLAY);
    assert!(!test.state.session.game.scenes.is_simulating());
    test.click(top_bar::STOP);
    assert!(!test.state.session.in_play_mode());
}

#[test]
fn the_search_finds_and_runs_a_command() {
    let mut test = Test::new();
    search(&mut test, "console");
    let focused = test.state.session.focus_request();
    assert_eq!(focused, Some(PanelId::Terminal));
    assert!(!test.window.host.is_covered(), "a pick closes the search");

    test.click(top_bar::SEARCH);
    test.pass(vec![]);
    assert!(test.shows(top_bar::COMMAND_LIST));
    assert!(test.reads("Ctrl+O"), "commands show their shortcuts");
}

#[test]
fn every_command_has_a_name_of_its_own() {
    for (index, action) in COMMANDS.iter().enumerate() {
        let others = &COMMANDS[index + 1..];
        assert!(others.iter().all(|other| other.label() != action.label()));
    }
}

#[test]
fn commands_that_cannot_run_say_why() {
    use EditorAction::*;
    let mut test = Test::new();
    assert_eq!(test.reason(Undo), Some("There is nothing to undo"));
    assert_eq!(test.reason(Redo), Some("There is nothing to redo"));
    assert_eq!(test.reason(Stop), Some("The scene is not playing"));
    assert_eq!(test.reason(Pause), Some("The scene is not playing"));
    assert_eq!(test.reason(ClosePrefab), Some("No prefab is open"));
    for action in [NewScene, OpenScene, Save, SaveSceneAs, Play] {
        assert_eq!(test.reason(action), None);
    }

    test.edit();
    test.press(Modifiers::NONE, Key::F5);
    assert_eq!(test.reason(OpenScene), Some(OPEN_DURING_PLAY));
    assert!(test.reason(Undo).is_some());
    assert_eq!(test.reason(Play), Some("The scene is playing already"));
    test.press(SHIFT, Key::F5);
    test.press(COMMAND, Key::S);

    test.open_prefab();
    test.pass(vec![]);
    for action in [NewScene, OpenScene, UpdatePrefabInstances] {
        assert_eq!(test.reason(action), Some(CLOSE_PREFAB_FIRST));
    }
    assert_eq!(test.reason(Play), Some(PLAY_IN_PREFAB_MODE));
    assert!(test.reason(Save).is_some() && test.reason(SaveSceneAs).is_some());
    assert_eq!(test.reason(ClosePrefab), None);

    // The menu shows the reason and does nothing, and so do the search and the shortcut.
    test.click(top_bar::DOCUMENT);
    test.click(&item_id(&NewScene));
    assert!(test.state.session.prefab_mode.is_open());
    test.press(Modifiers::NONE, Key::Escape);
    test.pass(vec![]);
    test.press(COMMAND, Key::N);
    test.pass(vec![]);
    assert!(test.reads(CLOSE_PREFAB_FIRST));
    assert!(test.state.session.prefab_mode.is_open());
}

#[test]
fn shortcuts_leave_text_fields_alone() {
    let mut test = Test::new();
    test.edit();
    let undo = Event::Key {
        key: Key::Z,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: COMMAND,
    };
    let ctx = test.ctx.clone();
    let mut text = String::new();
    for events in [vec![], vec![], vec![undo.clone()]] {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 800.0))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            test.window.show(ctx, &mut test.state, 0);
            egui::Area::new("field".into())
                .fixed_pos(pos2(100.0, 200.0))
                .show(ctx, |ui| ui.text_edit_singleline(&mut text).request_focus());
            test.window.run_actions(ctx, &mut test.state);
            test.window.end_frame(ctx);
        });
    }
    assert_eq!(test.objects(), 2);

    // The game that holds the cursor has the keys too.
    let mut test = Test::new();
    test.edit();
    test.state.session.cursor_grabbed = true;
    test.pass(vec![undo.clone()]);
    assert_eq!(test.objects(), 2);
    test.state.session.cursor_grabbed = false;
    test.pass(vec![undo]);
    assert_eq!(test.objects(), 1);
}
