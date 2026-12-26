use std::fs;
use std::path::Path;
use std::sync::mpsc;

use egui::{Event, Key, Modifiers};

use super::*;
use crate::packager::Package;
use crate::packaging::{Packaged, Progress};
use crate::window::tests::{pick_later, Test, OPENED, PICKED};

/// The editor on a project file with settings that the dialog does not show, with
/// the settings open at `page`.
fn opened(page: SettingsPage) -> Test {
    let mut test = Test::new();
    fs::write(
        test.root.file("project.toml"),
        "name = \"my-game\"\nstartup_scene = \"first.cxscene\"\nsteam_app_id = 480\n",
    )
    .unwrap();
    open(&mut test, page);
    test
}

fn open(test: &mut Test, page: SettingsPage) {
    test.state.request(EditorAction::OpenSettings(page));
    test.pass(vec![]);
    test.pass(vec![]);
    assert!(test.shows(ID));
}

fn file(test: &Test) -> String {
    fs::read_to_string(test.root.file("project.toml")).unwrap()
}

fn type_into(test: &mut Test, id: &str, text: &str) {
    test.click(id);
    test.press(Modifiers::COMMAND | Modifiers::CTRL, Key::A);
    test.pass(vec![Event::Text(text.into())]);
}

fn pick(test: &mut Test, id: &'static str, option: &str) {
    test.click(id);
    test.pass(vec![]);
    test.pass(vec![]);

    let frame = test.frame.as_ref().unwrap();
    let node = frame.layout.find(&list_id(id).into()).unwrap();
    assert!(node.rect.height() > 0.0);
    test.click(&format!("{}-option-{option}", list_id(id)));
}

fn settings(test: &mut Test) -> &mut Settings {
    &mut test.window.screens.settings
}

#[test]
fn a_file_in_the_project_is_stored_relative_to_it() {
    let root = Path::new("projects").join("tank");
    let scene = root.join("assets").join("scenes").join("main.cxscene");
    let stored = project_relative(&root, &scene);
    assert_eq!(stored.to_str(), Some("assets/scenes/main.cxscene"));
}

#[test]
fn a_file_outside_the_project_keeps_its_path() {
    let icon = Path::new("pictures").join("icon.png");
    assert_eq!(project_relative(Path::new("projects/tank"), &icon), icon);
}

#[test]
fn save_writes_the_edits_of_every_page_and_keeps_the_other_settings() {
    let mut test = opened(SettingsPage::Project);
    type_into(&mut test, TITLE, "Tank Game");
    pick(&mut test, SCENE, "second.cxscene");
    PICKED.set(Some(test.root.file("art/icon.png")));
    test.click(BROWSE_ICON);
    test.click(VOLUMES[1].0);

    test.click("settings/page-window");
    type_into(&mut test, WIDTH, "1024");
    test.press(Modifiers::NONE, Key::Enter);

    test.click("settings/page-package");
    type_into(&mut test, EXECUTABLE, "tanks");
    pick(&mut test, SKY, "4096 x 2048");
    test.click(ADD_EXTRA);
    test.pass(vec![]);
    // The new field has focus.
    test.pass(vec![Event::Text("models/die".into())]);
    test.click(ADD_EXTRA);
    test.pass(vec![]);
    test.pass(vec![Event::Text("cards/".into())]);
    test.click(&remove_extra_id(0));
    test.click(UNUSED);
    test.click(SAVE);
    test.pass(vec![]);
    test.pass(vec![]);
    assert!(!test.window.host.is_covered());

    let saved = Project::load(&test.root.0).unwrap();
    let file = file(&test);
    assert_eq!(saved.window().title.as_deref(), Some("Tank Game"), "{file}");
    assert_eq!(saved.window().width, 1024);
    let icon = saved.window().icon.as_deref();
    assert_eq!(icon, Some(Path::new("art/icon.png")));
    let scene = saved.startup_scene_path();
    assert_eq!(scene, Some(test.root.file("second.cxscene")));
    // A press in the middle of a slider brings it there.
    assert_eq!(saved.runtime().volume.music, 50);
    assert_eq!(saved.runtime().volume.master, 100);
    assert_eq!(saved.executable_name(), "tanks");
    assert_eq!(saved.max_sky_width(), Some(4096));
    assert_eq!(saved.extra_assets(), ["cards/"]);
    let unused = Project::from_manifest(&test.root.0, "name = \"a\"").unwrap();
    let default = unused.leave_out_unused_assets();
    assert_eq!(saved.leave_out_unused_assets(), !default);
    assert!(file.contains("steam_app_id = 480"), "{file}");
}

#[test]
fn cancel_and_escape_change_nothing() {
    for by_key in [false, true] {
        let mut test = opened(SettingsPage::Project);
        let before = file(&test);
        type_into(&mut test, TITLE, "Tank Game");
        if by_key {
            test.press(Modifiers::NONE, Key::Escape);
            test.press(Modifiers::NONE, Key::Escape);
        } else {
            test.click(CANCEL);
        }
        test.pass(vec![]);
        test.pass(vec![]);
        assert!(!test.window.host.is_covered());
        assert_eq!(file(&test), before);
        open(&mut test, SettingsPage::Project);
        assert!(!test.reads("Tank Game"));
    }
}

#[test]
fn a_failed_save_stays_open_and_says_why() {
    let mut test = opened(SettingsPage::Project);
    fs::write(test.root.file("project.toml"), "name = ").unwrap();
    test.click(SAVE);
    test.pass(vec![]);
    assert!(test.shows(ID));
    assert!(settings(&mut test).form.as_ref().unwrap().error.is_some());
}

#[test]
fn a_package_needs_a_startup_scene() {
    let mut test = opened(SettingsPage::Project);
    pick(&mut test, SCENE, "");
    test.click("settings/page-package");
    test.pass(vec![]);
    assert!(test.reads("Set a startup scene first."));
    test.click(PACKAGE);
    assert!(!settings(&mut test).packaging.is_running());
}

#[test]
fn a_package_goes_on_while_the_dialog_is_closed_and_shows_its_result() {
    let mut test = opened(SettingsPage::Package);
    let (sender, progress) = mpsc::channel();
    settings(&mut test).packaging.run = Run::Running {
        step: "Building",
        progress,
    };
    test.pass(vec![]);
    assert!(test.reads("Building..."));
    test.click(CANCEL);
    let folder = test.root.file("dist");
    let package = Package {
        folder: folder.clone(),
        left_out: vec!["models/unused".into()],
    };
    let packaged = Packaged { package, zip: None };
    sender.send(Progress::Done(Ok(packaged))).unwrap();
    test.pass(vec![]);
    open(&mut test, SettingsPage::Package);
    assert!(test.reads("models/unused"));
    let run = &settings(&mut test).packaging.run;
    assert!(matches!(run, Run::Finished(done) if done.package.folder == folder));
    test.click("settings/open-folder");
    assert_eq!(OPENED.take(), Some(folder));
}

#[test]
fn an_error_can_be_copied() {
    let mut test = opened(SettingsPage::Package);
    settings(&mut test).packaging.run = Run::Failed("error[E0425]".into());
    test.click("settings/copy-output");
    let copied = test.output.platform_output.commands.iter();
    let mut copied = copied.filter_map(|command| match command {
        egui::OutputCommand::CopyText(text) => Some(text.as_str()),
        _ => None,
    });
    assert_eq!(copied.next(), Some("error[E0425]"));
}

#[test]
fn packaging_a_scene_without_a_file_asks_for_one_and_the_editor_goes_on() {
    let mut test = opened(SettingsPage::Package);
    test.state.request(EditorAction::NewScene);
    test.pass(vec![]);
    assert!(test.state.session.needs_file());
    test.state.pick_file = pick_later;
    let request = EditorAction::AnswerSettings(SettingsAnswer::Package);
    test.state.request(request);
    test.pass(vec![]);
    test.pass(vec![]);
    let run = |test: &mut Test| std::mem::replace(&mut settings(test).packaging.run, Run::None);
    assert!(matches!(run(&mut test), Run::None));

    // Nothing is packaged from a scene that fails to save.
    PICKED.set(Some(std::env::temp_dir().join("calyx-outside.cxscene")));
    test.pass(vec![]);
    assert!(matches!(run(&mut test), Run::Failed(_)));
}

#[test]
fn the_output_is_kept_from_one_save_to_the_next() {
    let mut test = opened(SettingsPage::Package);
    test.click(DEBUG);
    PICKED.set(Some(test.root.file("out")));
    test.click(BROWSE_OUTPUT);
    test.click(SAVE);
    let options = settings(&mut test).packaging.options.clone();
    assert_eq!(options.build, BuildKind::Debug);
    assert_eq!(options.output, Some(test.root.file("out")));
}

#[test]
fn the_editor_page_rebuilds_the_thumbnails() {
    let mut test = opened(SettingsPage::Editor);
    let revision = |test: &Test| test.state.thumbnails.handle().revision();
    let before = revision(&test);
    test.click(REBUILD);
    assert_eq!(revision(&test), before + 1, "the cache was cleared once");
    assert!(test.shows(ID), "the dialog stays open");
}

#[test]
fn vertical_sync_is_on_until_the_user_saves_it_off() {
    let mut test = opened(SettingsPage::Editor);
    let folder = test.root.file("options");
    let mut file = OptionsFile::open(Some(folder.clone()));
    let stored = |test: &mut Test, file: &mut OptionsFile| {
        settings(test).store_options(file);
        OptionsFile::open(Some(folder.clone())).read::<bool>(VSYNC_OFF_OPTION, None)
    };
    test.click(VSYNC);
    test.click(CANCEL);
    test.pass(vec![]);
    assert!(!stored(&mut test, &mut file));

    open(&mut test, SettingsPage::Editor);
    test.click(VSYNC);
    test.click(SAVE);
    test.pass(vec![]);
    assert!(stored(&mut test, &mut file));

    open(&mut test, SettingsPage::Editor);
    test.click(VSYNC);
    test.click(SAVE);
    test.pass(vec![]);
    assert!(!stored(&mut test, &mut file));
}
