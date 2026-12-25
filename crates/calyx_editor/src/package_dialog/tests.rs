use std::collections::HashMap;
use std::fs;

use calyx_engine::component::ComponentID;
use calyx_engine::context::GameContext;
use calyx_engine::test_support::{test_game_context, test_registries_with_assets};
use uuid::Uuid;

use super::*;
use crate::background::Background;
use crate::scene_document::SceneDocument;
use crate::scene_edit::SceneEdit;
use crate::scene_file::{write_prefab_file, write_scene_file};
use crate::ProjectManager;

/// The editor's storage, which holds text by key.
#[derive(Default)]
struct Storage(HashMap<String, String>);

impl eframe::Storage for Storage {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }

    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.into(), value);
    }

    fn flush(&mut self) {}
}

/// The editor on a scene of a project in a folder of its own, removed on
/// drop, with the dialog open.
struct Editor {
    root: PathBuf,
    session: EditorSession,
    dialog: PackageDialog,
}

impl Editor {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("calyx-package-dialog-{}", Uuid::new_v4()));
        fs::create_dir_all(root.join("assets")).unwrap();
        let root = dunce::canonicalize(root).unwrap();
        fs::write(
            root.join("project.toml"),
            "name = \"my-game\"\nstartup_scene = \"assets/main.cxscene\"\n",
        )
        .unwrap();
        let mut authoring = test_game_context();
        let scene = authoring.scenes.current_scene_mut();
        let object = scene.create(Some(named("Crate")), None);
        let prefab = scene.create_prefab(object);
        write_prefab_file(&root.join("assets/crate.cxprefab"), &prefab).unwrap();
        write_scene_file(&root.join("assets/main.cxscene"), scene).unwrap();

        let mut game = GameContext::new(test_registries_with_assets(vec![root.join("assets")]));
        let background = Background::new();
        let project = ProjectManager::loaded_for_tests(
            game.registries.clone(),
            Project::load(&root).unwrap(),
            background.clone(),
        );
        let mut document = SceneDocument::new(&root);
        assert!(document.open_file(&mut game, root.join("assets/main.cxscene")));
        let session = EditorSession::new(game, document, root.clone(), background, project);
        let mut dialog = PackageDialog::new(None, session.project.current_project());
        dialog.open(session.project.current_project()).unwrap();
        Self {
            root,
            session,
            dialog,
        }
    }

    fn form(&mut self) -> &mut Form {
        self.dialog.form.as_mut().unwrap()
    }

    /// Adds an object called `name` to what is open.
    fn edit(&mut self, name: &str) {
        let mut edit = SceneEdit::begin("Add object");
        edit.scene_mut(&mut self.session.game)
            .create(Some(named(name)), None);
        edit.commit(&mut self.session.document, &self.session.game);
        assert!(self.session.is_scene_dirty());
    }

    fn save(&mut self) -> Result<Option<Request>, String> {
        let no_pick = || panic!("asked for a file");
        self.dialog.save(&mut self.session, no_pick)
    }

    fn text(&self, path: &str) -> String {
        fs::read_to_string(self.root.join(path)).unwrap()
    }

    fn unavailable(&self) -> Option<&'static str> {
        self.dialog.package_unavailable_reason(&self.session)
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// A package in `folder` that holds every asset.
fn package(folder: &Path) -> Package {
    Package {
        folder: folder.into(),
        left_out: Vec::new(),
    }
}

fn named(name: &str) -> ComponentID {
    ComponentID {
        name: name.into(),
        ..Default::default()
    }
}

#[test]
fn packaging_needs_a_startup_scene() {
    let mut editor = Editor::new();
    assert_eq!(editor.unavailable(), None);

    *editor.form().project.startup_scene_mut() = None;

    assert_eq!(editor.unavailable(), Some(NO_STARTUP_SCENE));
}

#[test]
fn the_default_output_follows_the_name_and_build() {
    let mut editor = Editor::new();
    let project = &mut editor.form().project;
    let output =
        |project: &Project, build| default_output_in_project(project, build).replace('\\', "/");
    assert_eq!(output(project, BuildKind::Release), "dist/MyGame-release");

    project.window_mut().title = Some("Tank Game".into());

    assert_eq!(output(project, BuildKind::Debug), "dist/TankGame-debug");
}

#[test]
fn one_package_is_made_at_a_time() {
    let editor = Editor::new();
    let (release, wait) = mpsc::channel::<()>();
    let task = editor
        .session
        .background
        .write()
        .execute(TaskId::Package, move || {
            let _ = wait.recv();
        });
    assert_eq!(editor.unavailable(), Some(ALREADY_PACKAGING));

    release.send(()).unwrap();
    task.await_complete();
    assert_eq!(editor.unavailable(), None);
}

#[test]
fn packaging_saves_the_settings_and_the_open_scene() {
    let mut editor = Editor::new();
    editor.edit("Tower");
    editor.form().project.window_mut().title = Some("Tank Game".into());

    let request = editor.save().unwrap().unwrap();

    assert_eq!(request.project_directory, editor.root);
    assert_eq!(request.output, None);
    assert_eq!(request.build, BuildKind::Release);
    let settings = editor.text("project.toml");
    assert!(settings.contains("title = \"Tank Game\""), "{settings}");
    assert!(editor.text("assets/main.cxscene").contains("\"Tower\""));
    assert!(!editor.session.is_scene_dirty());
}

#[test]
fn packaging_during_play_saves_the_edited_scene_not_the_playing_copy() {
    let mut editor = Editor::new();
    editor.edit("Tower");
    editor.session.game.scenes.start_simulation();
    let playing = editor.session.game.scenes.simulation_scene_mut();
    playing.create(Some(named("Shell")), None);

    editor.save().unwrap().unwrap();

    let saved = editor.text("assets/main.cxscene");
    assert!(saved.contains("\"Tower\""));
    assert!(!saved.contains("\"Shell\""));
}

#[test]
fn packaging_saves_the_open_prefab() {
    let mut editor = Editor::new();
    let prefab = editor
        .session
        .game
        .registries
        .assets()
        .asset_id_from_path(&editor.root.join("assets/crate.cxprefab"))
        .unwrap();
    editor.session.open_prefab(prefab).unwrap();
    let mut edit = SceneEdit::begin("Add object");
    let scene = edit.scene_mut(&mut editor.session.game);
    let root = scene.root_objects().next().unwrap();
    scene.create(Some(named("Lid")), Some(root));
    edit.commit(&mut editor.session.document, &editor.session.game);

    editor.save().unwrap().unwrap();

    assert!(editor.text("assets/crate.cxprefab").contains("\"Lid\""));
    assert!(!editor.text("assets/main.cxscene").contains("\"Lid\""));
}

#[test]
fn a_scene_without_a_file_is_saved_where_the_user_picks() {
    let mut editor = Editor::new();
    editor.session.new_scene_from_default();
    let picked = editor.root.join("assets/picked.cxscene");

    let request = editor
        .dialog
        .save(&mut editor.session, || Some(picked.clone()));

    assert!(request.unwrap().is_some());
    assert!(picked.is_file());
}

#[test]
fn cancelling_save_as_cancels_the_package() {
    let mut editor = Editor::new();
    editor.session.new_scene_from_default();

    editor.dialog.package(&mut editor.session, || None);

    assert!(matches!(editor.dialog.run, Run::None));
    assert!(!editor.session.background.read().is_running(TaskId::Package));
    assert!(editor.dialog.form.is_some(), "the dialog stays open");
}

#[test]
fn a_failed_save_is_shown_and_packages_nothing() {
    let mut editor = Editor::new();
    editor.session.new_scene_from_default();
    let outside = std::env::temp_dir().join("calyx-outside.cxscene");

    editor
        .dialog
        .package(&mut editor.session, || Some(outside.clone()));

    let Run::Failed(error) = &editor.dialog.run else {
        panic!("the save should fail");
    };
    assert!(error.contains("outside every asset root"), "{error}");
    assert!(!editor.session.background.read().is_running(TaskId::Package));
}

#[test]
fn the_output_and_build_are_remembered_for_the_project_only() {
    let mut editor = Editor::new();
    editor.form().options = PackageOptions {
        output: Some("out/tank".into()),
        build: BuildKind::Debug,
    };
    let request = editor.save().unwrap().unwrap();
    assert_eq!(request.output, Some(editor.root.join("out/tank")));
    assert_eq!(request.build, BuildKind::Debug);
    let mut storage = Storage::default();
    editor.dialog.store_options(&mut storage);

    let project = editor.session.project.current_project();
    let restarted = PackageDialog::new(Some(&storage), project);
    let other = Project::from_manifest("other-project", "name = \"other\"").unwrap();
    let other = PackageDialog::new(Some(&storage), &Shared::new(other));

    assert_eq!(restarted.options, editor.dialog.options);
    assert_eq!(other.options, PackageOptions::default());
    let settings = editor.text("project.toml");
    assert!(!settings.contains("out/tank"), "{settings}");
}

#[test]
fn cancelling_forgets_the_edits() {
    let mut editor = Editor::new();
    let before = editor.text("project.toml");
    editor.form().options.build = BuildKind::Debug;
    editor.form().project.window_mut().title = Some("Edited".into());

    editor.dialog.close();
    let project = editor.session.project.current_project().clone();
    editor.dialog.open(&project).unwrap();

    assert_eq!(editor.form().options, PackageOptions::default());
    assert_eq!(editor.form().project.title(), "my-game");
    assert_eq!(editor.text("project.toml"), before);
}

#[test]
fn a_package_goes_on_and_keeps_its_result_while_the_dialog_is_closed() {
    let mut editor = Editor::new();
    let (sender, progress) = mpsc::channel();
    editor.dialog.run = Run::Running {
        step: "Building",
        progress,
    };
    editor.dialog.close();
    sender.send(Progress::Step("Writing the zip")).unwrap();
    editor.dialog.poll();
    assert!(matches!(
        editor.dialog.run,
        Run::Running {
            step: "Writing the zip",
            ..
        }
    ));

    sender
        .send(Progress::Done(Err("error[E0425]".into())))
        .unwrap();
    editor.dialog.poll();
    let project = editor.session.project.current_project().clone();
    editor.dialog.open(&project).unwrap();

    assert!(matches!(&editor.dialog.run, Run::Failed(error) if error == "error[E0425]"));
}

#[test]
fn a_task_that_dies_is_reported() {
    let mut editor = Editor::new();
    let (sender, progress) = mpsc::channel();
    editor.dialog.run = Run::Running {
        step: "Building",
        progress,
    };
    drop(sender);

    editor.dialog.poll();

    assert!(matches!(editor.dialog.run, Run::Failed(_)));
}

#[test]
fn the_zip_is_made_from_the_finished_package_when_asked_for() {
    let editor = Editor::new();
    let folder = editor.root.join("dist/MyGame-debug");
    let packaged = |create_zip| {
        let request = Request {
            project_directory: editor.root.clone(),
            output: None,
            build: BuildKind::Debug,
            create_zip,
        };
        let (sender, _progress) = mpsc::channel();
        let make = |project: &Path, output: Option<&Path>, build| {
            assert_eq!((project, output), (editor.root.as_path(), None));
            assert_eq!(build, BuildKind::Debug);
            fs::create_dir_all(&folder).unwrap();
            Ok(package(&folder))
        };
        request.run(make, &sender).unwrap()
    };

    assert!(packaged(false).zip.is_none());
    let zip = packaged(true).zip.unwrap().unwrap();

    assert_eq!(zip, editor.root.join("dist/MyGame-debug.zip"));
    assert!(zip.is_file());
}

#[test]
fn a_failed_zip_still_reports_the_package() {
    let editor = Editor::new();
    let folder = editor.root.join("dist/MyGame-release");
    fs::create_dir_all(folder.with_extension("zip").join("taken")).unwrap();
    let request = Request {
        project_directory: editor.root.clone(),
        output: None,
        build: BuildKind::Release,
        create_zip: true,
    };
    let (sender, _progress) = mpsc::channel();
    let make = |_: &Path, _: Option<&Path>, _| {
        fs::create_dir_all(&folder).unwrap();
        Ok(package(&folder))
    };

    let packaged = request.run(make, &sender).unwrap();

    assert_eq!(packaged.package.folder, folder);
    assert!(packaged.zip.unwrap().is_err());
}
