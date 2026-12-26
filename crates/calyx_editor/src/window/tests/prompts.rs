use super::shortcuts::COMMAND;
use super::*;
use crate::actions::{SettingsAnswer, SettingsPage};

fn answer(prompt: &str, answer: EditorAction) -> String {
    answer_id(prompt, &answer)
}

fn scene_answer(answer: SceneSwitchAnswer) -> String {
    answer_id("scene-prompt", &EditorAction::AnswerScenePrompt(answer))
}

fn prefab_answer(answer: PrefabPromptAnswer) -> String {
    answer_id("prefab-prompt", &EditorAction::AnswerPrefabPrompt(answer))
}

/// An editor with unsaved changes in its scene that is asked to open another.
fn opening_a_scene() -> Test {
    let mut test = Test::new();
    test.edit();
    PICKED.set(Some(test.root.file("second.cxscene")));
    test.state.request(EditorAction::OpenScene);
    test.pass(vec![]);
    test.pass(vec![]);
    assert!(test.shows("scene-prompt"));
    test
}

#[test]
fn the_scene_prompt_saves_or_leaves_or_keeps_the_open_scene() {
    let mut test = opening_a_scene();
    let (first, second) = (
        test.root.file("first.cxscene"),
        test.root.file("second.cxscene"),
    );
    test.click(&scene_answer(SceneSwitchAnswer::Cancel));
    assert_eq!(test.scene_file(), Some(first.clone()));
    assert!(test.state.session.is_scene_dirty());
    test.pass(vec![]);
    assert!(!test.window.host.is_covered());

    for (answer, objects) in [
        (SceneSwitchAnswer::Save, 2),
        (SceneSwitchAnswer::Discard, 1),
    ] {
        let mut test = opening_a_scene();
        test.click(&scene_answer(answer));
        assert_eq!(test.scene_file(), Some(test.root.file("second.cxscene")));
        let session = &mut test.state.session;
        assert!(session.open_scene_file(test.root.file("first.cxscene")));
        assert_eq!(test.objects(), objects, "{answer:?}");
    }
    assert_ne!(first, second);
}

#[test]
fn a_new_scene_asks_about_the_changes_of_the_open_one() {
    for (answer, saved) in [
        (SceneSwitchAnswer::Cancel, None),
        (SceneSwitchAnswer::Discard, Some(1)),
        (SceneSwitchAnswer::Save, Some(2)),
    ] {
        let mut test = Test::new();
        let first = test.root.file("first.cxscene");
        test.edit();
        test.press(COMMAND, Key::N);
        assert_eq!(test.scene_file(), Some(first.clone()));
        test.click(&scene_answer(answer));
        let Some(saved) = saved else {
            assert_eq!(test.scene_file(), Some(first));
            assert!(test.state.session.is_scene_dirty());
            continue;
        };
        assert_eq!(test.scene_file(), None);
        assert!(test.state.session.open_scene_file(first));
        assert_eq!(test.objects(), saved, "{answer:?}");
    }
}

#[test]
fn escape_and_tab_answer_a_prompt_like_its_buttons() {
    let mut test = opening_a_scene();
    test.press(Modifiers::NONE, Key::Escape);
    assert!(test.state.session.scene_switch.pending().is_none());
    assert_eq!(test.scene_file(), Some(test.root.file("first.cxscene")));

    // The second button is the one that does not save.
    let mut test = opening_a_scene();
    test.press(Modifiers::NONE, Key::Tab);
    test.press(Modifiers::NONE, Key::Tab);
    test.press(Modifiers::NONE, Key::Enter);
    assert_eq!(test.scene_file(), Some(test.root.file("second.cxscene")));
}

#[test]
fn the_prefab_prompt_saves_or_drops_or_keeps_the_open_prefab() {
    let closing = || {
        let mut test = Test::new();
        test.open_prefab();
        test.edit_prefab();
        test.pass(vec![]);
        test.click(top_bar::CLOSE_PREFAB);
        test.pass(vec![]);
        assert!(test.shows("prefab-prompt"));
        test
    };
    let mut test = closing();
    test.click(&prefab_answer(PrefabPromptAnswer::Cancel));
    assert!(test.state.session.prefab_mode.is_open());
    let mut test = closing();
    test.press(Modifiers::NONE, Key::Escape);
    assert!(test.state.session.prefab_mode.waits_on_answer().is_none());
    assert!(test.state.session.prefab_mode.is_open());

    for (answer, added) in [
        (PrefabPromptAnswer::Discard, 0),
        (PrefabPromptAnswer::Save, 1),
    ] {
        let mut test = closing();
        test.click(&prefab_answer(answer));
        assert!(!test.state.session.prefab_mode.is_open());
        test.open_prefab();
        assert_eq!(test.objects(), 1 + added, "{answer:?}");
    }
}

#[test]
fn closing_the_window_waits_on_the_prefab_prompt() {
    let mut test = Test::new();
    test.open_prefab();
    test.edit();
    let ctx = test.ctx.clone();
    let mut raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 800.0))),
        ..Default::default()
    };
    let viewport = raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
    viewport.events.push(egui::ViewportEvent::Close);
    let commands = |output: &egui::FullOutput| {
        output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .clone()
    };
    let output = ctx.run(raw, |ctx| {
        test.window.show(ctx, &mut test.state, 0);
        test.window.end_frame(ctx);
    });
    assert!(commands(&output).contains(&egui::ViewportCommand::CancelClose));
    test.pass(vec![]);
    test.click(&prefab_answer(PrefabPromptAnswer::Discard));
    assert!(commands(&test.output).contains(&egui::ViewportCommand::Close));
}

#[test]
fn the_recovery_prompt_opens_or_deletes_the_newer_save() {
    let recovering = || {
        let mut test = Test::new();
        test.edit();
        let file = test.root.file("first.cxscene");
        let storage = SceneAutosave::new(&test.root.0);
        let scene = test.state.session.game.scenes.current_scene().snapshot();
        // The open scene has no changes, so opening it again asks nothing first.
        test.state.session.undo_scene_edit();
        let save = storage.write(&file, &scene).unwrap();
        // A recovery save shows only when it is newer than the scene's file.
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        let recovery = std::fs::File::options().write(true).open(&save).unwrap();
        recovery.set_modified(later).unwrap();
        drop(recovery);
        let scene_file = test.root.file("first.cxscene");
        assert!(test.state.session.open_scene_file(scene_file));
        test.pass(vec![]);
        test.pass(vec![]);
        assert!(test.shows("recovery-prompt"));
        (test, save)
    };
    let button = |kind| answer("recovery-prompt", EditorAction::AnswerRecoveryPrompt(kind));

    let (mut test, _) = recovering();
    test.press(Modifiers::NONE, Key::Escape);
    test.pass(vec![]);
    assert!(test.shows("recovery-prompt"), "the user has to choose");
    test.click(&button(RecoveryAnswer::Recover));
    assert_eq!(test.objects(), 2);
    assert!(test.state.session.is_scene_dirty());

    let (mut test, save) = recovering();
    test.click(&button(RecoveryAnswer::Discard));
    assert_eq!(test.objects(), 1);
    assert!(!save.exists());
    test.pass(vec![]);
    test.pass(vec![]);
    assert!(!test.window.host.is_covered());
}

#[test]
fn a_scene_is_saved_to_the_chosen_file_also_after_its_prompt_or_the_settings_closed() {
    let cancel_scene = EditorAction::AnswerScenePrompt(SceneSwitchAnswer::Cancel);
    let cancel_settings = EditorAction::AnswerSettings(SettingsAnswer::Cancel);
    for (open, save, cancel) in [
        (
            EditorAction::NewScene,
            EditorAction::AnswerScenePrompt(SceneSwitchAnswer::Save),
            cancel_scene,
        ),
        (
            EditorAction::OpenSettings(SettingsPage::Package),
            EditorAction::AnswerSettings(SettingsAnswer::Package),
            cancel_settings,
        ),
    ] {
        let mut test = Test::new();
        test.state.pick_file = pick_later;
        test.press(COMMAND, Key::N);
        test.edit();
        for action in [open, save, cancel] {
            test.state.request(action);
            test.pass(vec![]);
        }
        let file = test.root.file("chosen.cxscene");
        PICKED.set(Some(file.clone()));
        test.pass(vec![]);
        assert!(file.exists());
        assert_eq!(test.scene_file(), Some(file));
        assert!(!test.state.session.is_scene_dirty());
    }
}
